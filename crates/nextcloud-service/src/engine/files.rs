//! Per-path states of one folder pair, from what the service saw (never
//! from nextcloudcmd's journal, whose schema changes with updates):
//! pending (changed here since the last good run, our watcher), syncing
//! (those, while a run goes), conflict (by the client's file names), error
//! (named in the last run's log), shared (the server's shares). A listed
//! folder gets the entries that are not plainly synced; a sub-folder takes
//! the worst state inside it.

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

use spectra_nextcloud_core::conflict;
use spectra_nextcloud_core::model::{PathEntry, PathState};

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Files {
    /// The pair's id (its local folder).
    pub id: String,
    pub root: PathBuf,
    /// Paths relative to `root`, `/`-separated.
    pub pending: BTreeSet<String>,
    pub syncing: BTreeSet<String>,
    /// Conflict copies.
    pub conflicts: BTreeSet<String>,
    pub errors: BTreeSet<String>,
    pub shared: BTreeSet<String>,
}

/// The parent folder and name of a relative path.
fn split(p: &str) -> (&str, &str) {
    p.rsplit_once('/').unwrap_or(("", p))
}

impl Files {
    pub fn new(id: &str, root: &Path) -> Self {
        Self {
            id: id.into(),
            root: root.to_path_buf(),
            ..Default::default()
        }
    }

    /// `dir` relative to the root, if it is inside (`""`: the root).
    pub fn rel(&self, dir: &Path) -> Option<String> {
        let r = dir.strip_prefix(&self.root).ok()?;
        Some(r.to_string_lossy().trim_end_matches('/').to_string())
    }

    /// The files in conflict: each copy and the file it conflicts with.
    fn conflicted(&self) -> BTreeSet<String> {
        let mut out = BTreeSet::new();
        for c in &self.conflicts {
            out.insert(c.clone());
            let (dir, name) = split(c);
            if let Some(k) = conflict::parse(name) {
                out.insert(if dir.is_empty() {
                    k.original
                } else {
                    format!("{dir}/{}", k.original)
                });
            }
        }
        out
    }

    /// The entries of the folder `rel` (relative to the root) that are not
    /// plainly synced, by name.
    pub fn entries(&self, rel: &str) -> Vec<PathEntry> {
        let prefix = if rel.is_empty() {
            String::new()
        } else {
            format!("{rel}/")
        };
        let child = |p: &str| -> Option<String> {
            let rest = p.strip_prefix(&prefix)?;
            let name = rest.split('/').next()?;
            (!name.is_empty()).then(|| name.to_string())
        };
        let mut states: BTreeMap<String, PathState> = BTreeMap::new();
        let mut mark = |set: &BTreeSet<String>, s: PathState| {
            for p in set {
                if let Some(n) = child(p) {
                    let e = states.entry(n).or_default();
                    *e = (*e).max(s);
                }
            }
        };
        mark(&self.pending, PathState::Pending);
        mark(&self.syncing, PathState::Syncing);
        mark(&self.errors, PathState::Error);
        mark(&self.conflicted(), PathState::Conflict);
        for p in &self.shared {
            if let Some(n) = child(p)
                && p.strip_prefix(&prefix) == Some(n.as_str())
            {
                states.entry(n).or_default();
            }
        }
        states
            .into_iter()
            .map(|(name, state)| PathEntry {
                shared: self.shared.contains(&format!("{prefix}{name}")),
                name,
                state,
            })
            .collect()
    }
}

/// Names the service never counts as a change: the client's journal and
/// logs, its temporary downloads, office lock files, and dotfiles when they
/// are not synced.
pub fn ignored(name: &str, hidden: bool) -> bool {
    name.starts_with(".sync_")
        || name.starts_with("._sync_")
        || name == ".nextcloudsync.log"
        || name == ".owncloudsync.log"
        || name == ".sync-exclude.lst"
        || name.starts_with(".~lock.")
        || (name.starts_with('.') && name.contains(".~"))
        || (!hidden && name.starts_with('.'))
}

/// Whether any part of a relative path is [`ignored`].
pub fn ignored_path(rel: &str, hidden: bool) -> bool {
    rel.split('/').any(|n| ignored(n, hidden))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn set(a: &[&str]) -> BTreeSet<String> {
        a.iter().map(|s| s.to_string()).collect()
    }

    #[test]
    fn a_folder_takes_the_worst_inside() {
        let f = Files {
            pending: set(&["draft.md", "Notes/a.md"]),
            syncing: set(&["Notes/b.md"]),
            conflicts: set(&["budget (conflicted copy 2026-12-10 101512).ods"]),
            errors: set(&["scan:aux.pdf"]),
            shared: set(&["report-2026.odt", "Notes/deep.md"]),
            ..Files::new("/h/Documents", Path::new("/h/Documents"))
        };
        let e = f.entries("");
        let get = |n: &str| e.iter().find(|x| x.name == n).cloned();
        assert_eq!(get("Notes").unwrap().state, PathState::Syncing);
        assert!(!get("Notes").unwrap().shared);
        assert_eq!(get("draft.md").unwrap().state, PathState::Pending);
        assert_eq!(get("budget.ods").unwrap().state, PathState::Conflict);
        assert_eq!(
            get("budget (conflicted copy 2026-12-10 101512).ods")
                .unwrap()
                .state,
            PathState::Conflict
        );
        assert_eq!(get("scan:aux.pdf").unwrap().state, PathState::Error);
        let r = get("report-2026.odt").unwrap();
        assert_eq!((r.state, r.shared), (PathState::Synced, true));
        assert_eq!(e.len(), 6);
        let inner = f.entries("Notes");
        assert_eq!(inner.len(), 3);
        assert!(inner.iter().any(|x| x.name == "deep.md" && x.shared));
        assert_eq!(f.rel(Path::new("/h/Documents/Notes")), Some("Notes".into()));
        assert_eq!(f.rel(Path::new("/h/Other")), None);
    }

    #[test]
    fn the_clients_own_files_are_no_change() {
        assert!(ignored(".sync_1a2b3c.db-wal", true));
        assert!(ignored(".report.odt.~8f2a", true));
        assert!(ignored(".~lock.report.odt#", true));
        assert!(ignored(".bashrc", false));
        assert!(!ignored(".bashrc", true));
        assert!(!ignored("report.odt", false));
        assert!(ignored_path(".git/config", false));
    }
}
