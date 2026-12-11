//! One folder pair as the engine keeps it: its config, its per-path sets,
//! when it runs next, and the state clients see.

use std::path::PathBuf;
use std::time::SystemTime;

use spectra_nextcloud_core::model::{FolderState, PairState, Progress};
use spectra_rt::JoinHandle;
use spectra_rt::time::Instant;

use super::files::Files;

/// A pair as configured (nextcloud.toml, or added in the app).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PairCfg {
    /// The local folder, absolute.
    pub id: String,
    /// As written (`~/Documents`).
    pub local: String,
    pub root: PathBuf,
    pub remote: String,
    pub skip: Vec<String>,
    /// Files skipped here (the app's state), relative to the pair.
    pub skipped: Vec<String>,
    /// `config` or `app`.
    pub source: &'static str,
    pub paused: bool,
}

impl PairCfg {
    /// The selective-sync list nextcloudcmd takes: folders relative to the
    /// pair, each ending in `/`.
    pub fn unsynced(&self) -> Vec<String> {
        let base = self.remote.trim_end_matches('/');
        self.skip
            .iter()
            .filter_map(|s| {
                let s = s.trim();
                let rel = if s == base {
                    ""
                } else {
                    s.strip_prefix(&format!("{base}/")).unwrap_or(s)
                };
                let rel = rel.trim_matches('/');
                (!rel.is_empty()).then(|| format!("{rel}/"))
            })
            .collect()
    }
}

pub struct Pair {
    pub cfg: PairCfg,
    pub files: Files,
    /// Tells this run's messages from an older one's.
    pub generation: u64,
    pub running: Option<JoinHandle<()>>,
    pub run_started: SystemTime,
    /// Changes seen while a run went (ours or the user's).
    pub during: std::collections::BTreeSet<String>,
    /// A run is wanted at this time (a change settled, Sync now).
    pub due: Option<Instant>,
    /// The timer's next run.
    pub next_poll: Instant,
    pub last_sync: Option<u64>,
    pub error: Option<String>,
    /// With `error`: its words.
    pub reason: Option<String>,
    /// With `server_file_broken`: the file and the admin's repair.
    pub file: Option<String>,
    pub hint: Option<String>,
    /// The file the server could not deliver, and in how many runs in a row.
    pub broken: Option<(String, u32)>,
    pub failures: u32,
    pub progress: Option<Progress>,
    pub remote_changed: bool,
    /// While a run goes: the journal is held, the desktop client runs.
    pub warning: Option<spectra_nextcloud_core::model::Warning>,
}

impl Pair {
    pub fn new(cfg: PairCfg, now: Instant) -> Self {
        let files = Files::new(&cfg.id, &cfg.root);
        Self {
            cfg,
            files,
            generation: 0,
            running: None,
            run_started: SystemTime::UNIX_EPOCH,
            during: Default::default(),
            // A run at start.
            due: Some(now),
            next_poll: now,
            last_sync: None,
            error: None,
            reason: None,
            file: None,
            hint: None,
            broken: None,
            failures: 0,
            progress: None,
            warning: None,
            remote_changed: false,
        }
    }

    /// A failed run or start: its kind and words.
    pub fn fail(&mut self, f: super::log::fail::Failure) {
        self.error = Some(f.kind.into());
        self.reason = Some(f.reason);
        self.file = f.file;
    }

    pub fn stop(&mut self) {
        if let Some(r) = self.running.take() {
            r.abort();
            self.files.pending.append(&mut self.files.syncing);
            self.progress = None;
        }
    }

    pub fn state(&self, signed_in: bool) -> PairState {
        if !signed_in {
            PairState::Signin
        } else if self.cfg.paused {
            PairState::Paused
        } else if self.running.is_some() {
            PairState::Syncing
        } else if self.error.is_some() {
            PairState::Error
        } else if !self.files.conflicts.is_empty() {
            PairState::Conflict
        } else if !self.files.pending.is_empty() || self.remote_changed {
            PairState::Pending
        } else {
            PairState::Idle
        }
    }

    pub fn view(&self, signed_in: bool) -> FolderState {
        FolderState {
            id: self.cfg.id.clone(),
            name: self
                .cfg
                .root
                .file_name()
                .map(|n| n.to_string_lossy().into_owned())
                .unwrap_or_default(),
            local: self.cfg.local.clone(),
            remote: self.cfg.remote.clone(),
            source: self.cfg.source.into(),
            state: self.state(signed_in),
            paused: self.cfg.paused,
            last_sync: self.last_sync,
            error: self.error.clone(),
            reason: self.reason.clone(),
            file: self.file.clone(),
            hint: self.hint.clone(),
            skipped: self.cfg.skipped.clone(),
            failures: self.failures,
            progress: self.progress.clone(),
            warning: self.warning.clone().filter(|_| self.running.is_some()),
            pending: self.files.pending.len() as u32,
            remote_changed: self.remote_changed,
            conflicts: self.files.conflicts.iter().cloned().collect(),
            errors: self.files.errors.iter().cloned().collect(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn skip_becomes_folders_relative_to_the_pair() {
        let c = PairCfg {
            id: "/h/Pictures".into(),
            local: "~/Pictures".into(),
            root: "/h/Pictures".into(),
            remote: "/Photos".into(),
            skip: vec!["/Photos/Raw".into(), "Old/2019".into(), "/Photos".into()],
            skipped: vec![],
            source: "config",
            paused: false,
        };
        assert_eq!(c.unsynced(), ["Raw/", "Old/2019/"]);
    }
}
