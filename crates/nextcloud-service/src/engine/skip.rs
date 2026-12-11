//! Folders skipped here ("Choose what to sync"): before the run that applies
//! a new skip, their local files are hard-linked into the home trash; the
//! run (nextcloudcmd's selective sync) then deletes the unchanged ones
//! itself, so its journal forgets them, and keeps the ones changed or new
//! here. After it the trash keeps only what was deleted.

use std::path::Path;

use crate::trash::{self, Linked};

/// Linking a skipped folder into the trash failed: the run does not start.
#[derive(Debug)]
pub struct TrashFailed(pub String);

impl std::fmt::Display for TrashFailed {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}

impl std::error::Error for TrashFailed {}

/// The words of a failed run whose error is a [`TrashFailed`].
pub fn trash_failed(e: &std::io::Error) -> Option<String> {
    e.get_ref()
        .and_then(|i| i.downcast_ref::<TrashFailed>())
        .map(|t| t.0.clone())
}

/// A folder (relative to the pair) and its trash entry.
pub type Staged = Vec<(String, Linked)>;

/// Links each folder (relative to `root`) into the trash at `trash`.
pub fn stage(trash: &Path, root: &Path, rels: &[String]) -> std::io::Result<Staged> {
    let mut out = Vec::new();
    for r in rels {
        match trash::link(trash, &root.join(r)) {
            Ok(Some(l)) => out.push((r.clone(), l)),
            Ok(None) => {}
            Err(e) => {
                unstage(root, &out);
                return Err(std::io::Error::other(TrashFailed(format!(
                    "Could not move {r} to the trash ({e}); nothing was deleted. \
                     Sync it again, or move it out of the folder yourself."
                ))));
            }
        }
    }
    Ok(out)
}

/// After the run: each entry keeps only what the run deleted here.
pub fn unstage(root: &Path, staged: &Staged) {
    for (r, l) in staged {
        let dir = root.join(r);
        if let Err(e) = trash::unlink_kept(l, &dir) {
            eprintln!("nextcloud: tidying the trash of {}: {e}", dir.display());
        }
    }
}
