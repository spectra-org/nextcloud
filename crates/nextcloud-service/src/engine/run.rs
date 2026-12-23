//! A run of one pair: start it (its confdir, selective sync and exclude
//! lists), follow its log, and take its end: a good run clears what it
//! synced; a failed one keeps it pending, backs off and asks the server
//! whether the login still works.

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use spectra_rt::time::Instant;

use super::cmd::{Job, Outcome};
use super::log::Counts;
use super::log::fail::{self, Failure};
use super::{Actor, Msg, scan, skip};
use crate::nc::{CallError, Nc, ocs};

/// Progress goes out at most this often.
const PROGRESS_EVERY: Duration = Duration::from_millis(250);
/// After a run, notify_push's echo of our own uploads is ignored this long.
const QUIET: Duration = Duration::from_secs(5);
/// The first retry after a failed run; doubled each time, up to `poll`.
const RETRY: Duration = Duration::from_secs(30);

/// Where a pair's last run log is kept (`<state>/logs/<slug>.log`).
pub fn log_path(dir: &Path, id: &str) -> PathBuf {
    dir.join("logs").join(format!("{}.log", slug(id)))
}

fn write_log(dir: &Path, id: &str, lines: &[String]) {
    let path = log_path(dir, id);
    if let Some(p) = path.parent() {
        let _ = std::fs::create_dir_all(p);
    }
    let text: String = lines.iter().map(|l| format!("{l}\n")).collect();
    let _ = std::fs::write(path, text);
}

/// A file name from a pair id.
pub(super) fn slug(id: &str) -> String {
    let s: String = id
        .chars()
        .map(|c| if c.is_ascii_alphanumeric() { c } else { '_' })
        .collect();
    s.trim_matches('_').to_string()
}

fn write_list(path: &Path, lines: &[String]) -> std::io::Result<Option<PathBuf>> {
    if lines.is_empty() {
        return Ok(None);
    }
    std::fs::write(path, lines.join("\n") + "\n")?;
    Ok(Some(path.to_path_buf()))
}

/// A selective-sync entry no server folder can match (Nextcloud refuses
/// a backslash in a name).
const NOTHING_SKIPPED: &str = "\\spectra-nothing-skipped/";

/// The list nextcloudcmd gets: the skipped folders, and the files skipped
/// here as `<path>/` (its selective sync matches a path and what is under
/// it, an exact path with no pattern syntax to escape). Never empty, as it keeps the journal's old
/// list when it gets none or an empty one (its `selectiveSyncFixup`), and
/// an un-skipped folder would never come back.
pub(super) fn unsynced_list(cfg: &super::pair::PairCfg) -> Vec<String> {
    let mut l = cfg.unsynced();
    l.extend(
        cfg.skipped
            .iter()
            .map(|f| format!("{}/", f.trim_matches('/'))),
    );
    if l.is_empty() {
        vec![NOTHING_SKIPPED.into()]
    } else {
        l
    }
}

/// `[sync] exclude` as nextcloudcmd matches it: a name or glob anywhere
/// (`*.tmp`); one with a `/` is a path from the pair's root, written without
/// the leading `/` (its full patterns match the path relative to the root).
pub(super) fn exclude_list(patterns: &[String]) -> Vec<String> {
    patterns
        .iter()
        .map(|p| p.trim())
        .map(|p| p.strip_prefix('/').unwrap_or(p).to_string())
        .filter(|p| !p.is_empty() && p != "/")
        .collect()
}

fn unix_now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

/// The paths of `remote` (a pair's server folder) among the server's
/// shared paths, relative to it.
pub fn shared_in(remote: &str, paths: &[String]) -> BTreeSet<String> {
    let base = remote.trim_end_matches('/');
    paths
        .iter()
        .filter_map(|p| p.strip_prefix(&format!("{base}/")))
        .map(|r| r.trim_end_matches('/').to_string())
        .filter(|r| !r.is_empty())
        .collect()
}

impl Actor {
    fn nc(&self) -> Option<Nc> {
        let c = self.setup.creds.as_ref()?;
        Some(Nc::new(
            &c.base,
            &c.user,
            &c.password,
            self.ctx.http.clone(),
        ))
    }

    pub(super) fn start(&mut self, id: &str) {
        let Some(creds) = self.setup.creds.clone() else {
            return;
        };
        let dir = self.ctx.dir.clone();
        let sync = self.setup.sync.clone();
        let tx = self.tx.clone();
        let engine = self.ctx.engine.clone();
        let Some(p) = self.pairs.get_mut(id) else {
            return;
        };
        p.due = None;
        p.next_poll = Instant::now() + sync.poll;
        let confdir = dir.join("runs").join(slug(id));
        let prepared = (|| -> std::io::Result<Job> {
            std::fs::create_dir_all(&p.cfg.root)?;
            std::fs::create_dir_all(&confdir)?;
            Ok(Job {
                local: p.cfg.root.clone(),
                remote: p.cfg.remote.clone(),
                server: creds.base.clone(),
                user: creds.user.clone(),
                password: creds.password.clone(),
                unsynced: write_list(&confdir.join("unsynced.lst"), &unsynced_list(&p.cfg))?,
                exclude: write_list(&dir.join("exclude.lst"), &exclude_list(&sync.exclude))?,
                confdir: confdir.clone(),
                hidden: sync.hidden,
            })
        })();
        let job = match prepared {
            Ok(j) => j,
            Err(e) => {
                eprintln!("nextcloud: {}: {e}", p.cfg.id);
                let kind = if e.kind() == std::io::ErrorKind::PermissionDenied {
                    "local_access"
                } else {
                    "local_missing"
                };
                p.fail(Failure::new(kind, fail::reason_of(kind, &p.cfg.local)));
                p.failures += 1;
                write_log(
                    &dir,
                    id,
                    &[format!("spectra-nextcloud: {}: {e}", p.cfg.root.display())],
                );
                return;
            }
        };
        p.generation += 1;
        let generation = p.generation;
        let mut pending = std::mem::take(&mut p.files.pending);
        p.files.syncing.append(&mut pending);
        p.during.clear();
        p.run_started = SystemTime::now();
        p.progress = Some(Default::default());
        // The desktop client (by its process name) may hold this folder's
        // journal: say so while the run waits on it.
        p.warning = fail::desktop_client_running().then(fail::other_client_warning);
        let id = id.to_string();
        // Skipped here and not yet in the trash: linked into it first.
        let to_trash: Vec<String> = (p.cfg.trash.iter())
            .filter(|r| p.cfg.skipped_folders.contains(r))
            .cloned()
            .collect();
        let (trash, root) = (self.ctx.trash.clone(), p.cfg.root.clone());
        p.running = Some(spectra_rt::spawn(async move {
            let (t, r, rels) = (trash, root.clone(), to_trash.clone());
            let staged = if to_trash.is_empty() {
                Ok(Vec::new())
            } else {
                spectra_rt::spawn_blocking(move || skip::stage(&t, &r, &rels))
                    .await
                    .unwrap_or_else(|e| Err(std::io::Error::other(e.to_string())))
            };
            let staged = match staged {
                Ok(s) => s,
                Err(e) => {
                    let _ = tx.send(Msg::Finished {
                        id,
                        generation,
                        result: Err(e),
                        failed: Vec::new(),
                        trashed: Vec::new(),
                        held: false,
                    });
                    return;
                }
            };
            let counts = Arc::new(Mutex::new((Counts::default(), Instant::now())));
            let c = counts.clone();
            let ptx = tx.clone();
            let pid = id.clone();
            let held = Arc::new(std::sync::atomic::AtomicBool::new(false));
            let seen = held.clone();
            let line = Box::new(move |l: &str| {
                if fail::journal_held(l) && !held.swap(true, std::sync::atomic::Ordering::Relaxed) {
                    let _ = ptx.send(Msg::Held {
                        id: pid.clone(),
                        generation,
                    });
                }
                let mut g = c.lock().unwrap();
                if g.0.take(l) && g.1.elapsed() >= PROGRESS_EVERY {
                    g.1 = Instant::now();
                    let _ = ptx.send(Msg::Progress {
                        id: pid.clone(),
                        generation,
                        done: g.0.done,
                    });
                }
            });
            let result = engine.run(job, line).await;
            let held = seen.load(std::sync::atomic::Ordering::Relaxed);
            let failed = std::mem::take(&mut counts.lock().unwrap().0.failed);
            if !staged.is_empty() {
                let _ = spectra_rt::spawn_blocking(move || skip::unstage(&root, &staged)).await;
            }
            let _ = tx.send(Msg::Finished {
                id,
                generation,
                result,
                failed,
                trashed: to_trash,
                held,
            });
        }));
    }

    pub(super) fn finished(
        &mut self,
        id: &str,
        generation: u64,
        result: std::io::Result<Outcome>,
        failed: Vec<String>,
        trashed: Vec<String>,
        held: bool,
    ) {
        let now = Instant::now();
        let sync = self.setup.sync.clone();
        let user = self.setup.creds.as_ref().map(|c| c.user.clone());
        let nc = self.nc();
        let tx = self.tx.clone();
        let Some(p) = self.pairs.get_mut(id) else {
            return;
        };
        if p.generation != generation || p.running.is_none() {
            return;
        }
        p.running = None;
        p.progress = None;
        p.warning = None;
        self.quiet_until = now + QUIET;
        p.files.errors = failed.into_iter().collect();
        match &result {
            Ok(o) => write_log(&self.ctx.dir, id, &o.tail),
            Err(e) => write_log(
                &self.ctx.dir,
                id,
                &[format!(
                    "spectra-nextcloud: nextcloudcmd did not start: {e}"
                )],
            ),
        }
        // One file the server can't deliver aborts the run even when it
        // exits 0 (the other downloads were cancelled).
        let broken = match &result {
            Ok(o) => super::log::broken::broken_file(&o.tail, &p.cfg.remote),
            Err(_) => None,
        };
        let good = broken.is_none() && matches!(&result, Ok(o) if o.code == Some(0));
        if good {
            p.broken = None;
            p.hint = None;
            p.last_sync = Some(unix_now());
            p.error = None;
            p.reason = None;
            p.file = None;
            p.failures = 0;
            p.remote_changed = false;
            if !trashed.is_empty() {
                (self.ctx.trashed)(id, trashed);
            }
            p.files.syncing.clear();
            // Changes during the run: the user's are newer than its start;
            // what the run itself wrote keeps the server's times.
            let started = p.run_started;
            let root = p.cfg.root.clone();
            let during = std::mem::take(&mut p.during);
            p.files.pending = during
                .into_iter()
                .filter(|r| {
                    std::fs::metadata(root.join(r))
                        .and_then(|m| m.modified())
                        .is_ok_and(|t| t >= started)
                })
                .collect();
            if !p.files.pending.is_empty() {
                p.due = Some(now + sync.debounce);
            }
            p.next_poll = now + sync.poll;
        } else {
            let mut back = std::mem::take(&mut p.files.syncing);
            p.files.pending.append(&mut back);
            p.files.pending.append(&mut p.during);
            p.failures += 1;
            let (local, remote) = (p.cfg.local.clone(), p.cfg.remote.clone());
            let f = match (&result, broken) {
                (_, Some(file)) => super::log::broken::failure(file),
                (Err(e), None) if e.kind() == std::io::ErrorKind::NotFound => {
                    Failure::new("no_client", fail::reason_of("no_client", &local))
                }
                (Err(e), None) if skip::trash_failed(e).is_some() => {
                    Failure::new("trash", skip::trash_failed(e).unwrap_or_default())
                }
                // nextcloudcmd logs on while it waits: the held line may
                // have left the tail by now.
                (Ok(_), None) if held => {
                    Failure::new("other_client", fail::reason_of("other_client", &local))
                }
                (Ok(o), None) => {
                    fail::classify(&o.tail, &local, &remote, fail::desktop_client_running())
                }
                (Err(e), None) => {
                    Failure::new("failed", format!("nextcloudcmd did not start: {e}"))
                }
            };
            p.hint = f
                .file
                .as_ref()
                .zip(user.as_deref())
                .map(|(file, user)| super::log::broken::repair_hint(user, &remote, file));
            // The same file twice in a row: skipped here, so one broken
            // file never blocks the folder for good (un-skip in the window).
            p.broken = match (p.broken.take(), &f.file) {
                (Some((last, n)), Some(file)) if last == *file => Some((last, n + 1)),
                (_, Some(file)) => Some((file.clone(), 1)),
                _ => None,
            };
            if let Some((file, n)) = &p.broken
                && *n >= 2
                && !p.cfg.skipped.contains(file)
            {
                (self.ctx.skip)(id, file);
            }
            p.fail(f);
            let back_off = RETRY.saturating_mul(1 << p.failures.min(8).saturating_sub(1));
            p.next_poll = now + back_off.min(sync.poll);
            if let Some(nc) = nc.clone() {
                let id = id.to_string();
                let tx = tx.clone();
                spectra_rt::spawn(async move {
                    let result = ocs::user(&nc).await.map(|_| ());
                    let _ = tx.send(Msg::Checked { id, result });
                });
            }
        }
        let (root, hidden, sid) = (p.cfg.root.clone(), sync.hidden, id.to_string());
        let stx = tx.clone();
        spectra_rt::spawn(async move {
            let conflicts = spectra_rt::spawn_blocking(move || scan::conflicts(&root, hidden))
                .await
                .unwrap_or_default();
            let _ = stx.send(Msg::Scanned { id: sid, conflicts });
        });
        if good && let Some(nc) = nc {
            spectra_rt::spawn(async move {
                let mut paths: Vec<String> = match ocs::shares(&nc, None).await {
                    Ok(s) => s.into_iter().map(|(p, _)| p).collect(),
                    Err(_) => return,
                };
                paths.extend(ocs::shared_with_me(&nc).await.unwrap_or_default());
                let _ = tx.send(Msg::Shared(paths));
            });
        }
    }

    pub(super) fn checked(&mut self, id: &str, result: Result<(), CallError>) {
        match result {
            Err(CallError::Auth) => {
                if !self.refused {
                    eprintln!("nextcloud: the server refused the app password; sign in again");
                    self.refused = true;
                    for p in self.pairs.values_mut() {
                        p.stop();
                    }
                    (self.ctx.refused)();
                }
            }
            // A proxy before a stopped PHP, or maintenance: unreachable too.
            Err(CallError::Net(_) | CallError::Server(502..=504)) => {
                if let Some(p) = self.pairs.get_mut(id) {
                    p.fail(Failure::new(
                        "offline",
                        fail::reason_of("offline", &p.cfg.local),
                    ));
                }
            }
            _ => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn excludes_are_rooted_at_the_pair() {
        let l = exclude_list(&[
            "*.tmp".into(),
            "/Build/".into(),
            "cache/*.bin".into(),
            " ".into(),
            "/".into(),
        ]);
        assert_eq!(l, ["*.tmp", "Build/", "cache/*.bin"]);
    }

    #[test]
    fn shared_paths_land_in_their_pair() {
        let paths = vec![
            "/Documents/report.odt".to_string(),
            "/Documents/Shared with Bob/".into(),
            "/Documents".into(),
            "/Photos/x.jpg".into(),
        ];
        let s: Vec<_> = shared_in("/Documents", &paths).into_iter().collect();
        assert_eq!(s, ["Shared with Bob", "report.odt"]);
        assert_eq!(shared_in("/", &paths).len(), 4);
        assert_eq!(slug("/home/a/Documents"), "home_a_Documents");
    }
}
