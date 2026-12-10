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
use super::log::{Counts, why};
use super::{Actor, Msg, scan};
use crate::nc::{CallError, Nc, ocs};

/// Progress goes out at most this often.
const PROGRESS_EVERY: Duration = Duration::from_millis(250);
/// After a run, notify_push's echo of our own uploads is ignored this long.
const QUIET: Duration = Duration::from_secs(5);
/// The first retry after a failed run; doubled each time, up to `poll`.
const RETRY: Duration = Duration::from_secs(30);

/// A file name from a pair id.
fn slug(id: &str) -> String {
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

/// The list nextcloudcmd gets: never empty, as it keeps the journal's old
/// list when it gets none or an empty one (its `selectiveSyncFixup`), and
/// an un-skipped folder would never come back.
fn unsynced_list(cfg: &super::pair::PairCfg) -> Vec<String> {
    let l = cfg.unsynced();
    if l.is_empty() {
        vec![NOTHING_SKIPPED.into()]
    } else {
        l
    }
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
                exclude: write_list(&dir.join("exclude.lst"), &sync.exclude)?,
                confdir: confdir.clone(),
                hidden: sync.hidden,
            })
        })();
        let job = match prepared {
            Ok(j) => j,
            Err(e) => {
                eprintln!("nextcloud: {}: {e}", p.cfg.id);
                p.error = Some("local_missing".into());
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
        let id = id.to_string();
        p.running = Some(spectra_rt::spawn(async move {
            let counts = Arc::new(Mutex::new((Counts::default(), Instant::now())));
            let c = counts.clone();
            let ptx = tx.clone();
            let pid = id.clone();
            let line = Box::new(move |l: &str| {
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
            let failed = std::mem::take(&mut counts.lock().unwrap().0.failed);
            let _ = tx.send(Msg::Finished {
                id,
                generation,
                result,
                failed,
            });
        }));
    }

    pub(super) fn finished(
        &mut self,
        id: &str,
        generation: u64,
        result: std::io::Result<Outcome>,
        failed: Vec<String>,
    ) {
        let now = Instant::now();
        let sync = self.setup.sync.clone();
        let log_dir = self.ctx.dir.join("logs");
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
        self.quiet_until = now + QUIET;
        p.files.errors = failed.into_iter().collect();
        if let Ok(o) = &result {
            let _ = std::fs::create_dir_all(&log_dir);
            let _ = std::fs::write(
                log_dir.join(format!("{}.log", slug(id))),
                o.tail.join("\n") + "\n",
            );
        }
        let good = matches!(&result, Ok(o) if o.code == Some(0));
        if good {
            p.last_sync = Some(unix_now());
            p.error = None;
            p.failures = 0;
            p.remote_changed = false;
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
            p.error = Some(
                match &result {
                    Err(e) if e.kind() == std::io::ErrorKind::NotFound => "no_client",
                    Ok(o) => why(&o.tail),
                    Err(_) => "failed",
                }
                .into(),
            );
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
                    p.error = Some("offline".into());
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
