//! "Choose what to sync": a pair's subfolders skipped or synced again here
//! (kept in the app's state, merged with the config's `skip`), and what
//! skipping one would do to its local copy.

use std::os::unix::fs::MetadataExt;
use std::path::Path;

use spectra_nextcloud_core::model::FolderState;
use spectra_nextcloud_core::protocol::ServerMsg;

use super::Hub;
use crate::engine::pair;
use crate::store;

type Res<T> = Result<T, String>;

/// The pair and the subfolder `path` names (relative to the pair's server
/// folder, or a server path inside it).
fn subfolder(hub: &Hub, folder: &str, path: &str) -> Res<(FolderState, String)> {
    let f = (hub.engine.folders.borrow().iter())
        .find(|f| f.id == folder)
        .cloned()
        .ok_or("no_folder")?;
    let p = path.trim();
    let base = f.remote.trim_end_matches('/');
    if p.starts_with('/') && !base.is_empty() && p != base && !p.starts_with(&format!("{base}/")) {
        return Err("bad_path".into());
    }
    let rel = pair::relative(&f.remote, p).ok_or("bad_path")?;
    if rel
        .split('/')
        .any(|c| c == ".." || c == "." || c.is_empty())
    {
        return Err("bad_path".into());
    }
    Ok((f, rel))
}

fn in_config(f: &FolderState, rel: &str) -> bool {
    (f.skipped_folders.iter()).any(|s| s.path == rel && s.source == "config")
}

/// Skips (`on`) or syncs again a subfolder; one the config skips can't be
/// synced from here (`in_config`).
pub fn set(hub: &Hub, folder: &str, path: &str, on: bool) -> Res<()> {
    let (f, rel) = subfolder(hub, folder, path)?;
    if in_config(&f, &rel) {
        return if on { Ok(()) } else { Err("in_config".into()) };
    }
    let changed = store::skip_folder(&hub.dirs.state, &f.id, &rel, on).map_err(|_| "store")?;
    if changed {
        hub.reload();
    }
    Ok(())
}

/// The subfolder's local files and bytes, and how many changed or appeared
/// here since the last good run (seen by the watcher, or newer than it):
/// those stay in place when it is skipped.
pub async fn preview(hub: &Hub, seq: u64, folder: String, path: String) -> Res<ServerMsg> {
    let (f, rel) = subfolder(hub, &folder, &path)?;
    let prefix = format!("{rel}/");
    let pending: Vec<String> = (hub.engine.files.borrow().iter())
        .find(|p| p.id == f.id)
        .map(|p| {
            (p.pending.iter())
                .filter(|r| r.starts_with(&prefix))
                .cloned()
                .collect()
        })
        .unwrap_or_default();
    let (root, since) = (std::path::PathBuf::from(&f.id), f.last_sync);
    let r = rel.clone();
    let (files, bytes, only_here) = spectra_rt::spawn_blocking(move || {
        let mut c = (0u32, 0u64, 0u32);
        count(&root, &r, since, &pending, &mut c);
        c
    })
    .await
    .unwrap_or_default();
    Ok(ServerMsg::SkipPreview {
        seq,
        folder,
        path: rel,
        files,
        bytes,
        only_here,
    })
}

fn count(root: &Path, rel: &str, since: Option<u64>, pending: &[String], c: &mut (u32, u64, u32)) {
    let Ok(rd) = std::fs::read_dir(root.join(rel)) else {
        return;
    };
    for e in rd.flatten() {
        let r = format!("{rel}/{}", e.file_name().to_string_lossy());
        let Ok(m) = e.metadata() else { continue };
        if m.is_dir() {
            count(root, &r, since, pending, c);
            continue;
        }
        c.0 += 1;
        c.1 += m.len();
        let newer = since.is_some_and(|s| m.mtime() > s as i64);
        if newer || pending.contains(&r) {
            c.2 += 1;
        }
    }
}
