//! The app's own state, `<state>/spectra/nextcloud/state.json`: folder
//! pairs added here ("Sync this folder…"), pauses set here (they win
//! over the config's `paused` until changed again), files and folders
//! skipped here. Pairs from the config are never written here.

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use spectra_nextcloud_core::config::{self, Config};
use spectra_nextcloud_core::paths::expand;

use crate::engine::pair::PairCfg;

pub const FILE: &str = "state.json";
pub const VERSION: u32 = 1;

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Added {
    pub local: String,
    pub remote: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct State {
    pub version: u32,
    pub folders: Vec<Added>,
    /// Pair id → paused.
    pub paused: BTreeMap<String, bool>,
    /// Pair id → files skipped here (the server could not deliver them).
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    pub skipped: BTreeMap<String, BTreeSet<String>>,
    /// Pair id → subfolders skipped here ("Choose what to sync"), relative
    /// to the pair; merged with the config's `skip`.
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    pub skipped_folders: BTreeMap<String, BTreeSet<String>>,
    /// Pair id → skipped folders whose local copy goes to the trash before
    /// the next run (cleared after a good one).
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    pub to_trash: BTreeMap<String, BTreeSet<String>>,
}

impl Default for State {
    fn default() -> Self {
        Self {
            version: VERSION,
            folders: Vec::new(),
            paused: BTreeMap::new(),
            skipped: BTreeMap::new(),
            skipped_folders: BTreeMap::new(),
            to_trash: BTreeMap::new(),
        }
    }
}

pub fn path(dir: &Path) -> PathBuf {
    dir.join(FILE)
}

pub fn load(dir: &Path) -> State {
    match std::fs::read_to_string(path(dir)) {
        Ok(t) => serde_json::from_str(&t).unwrap_or_else(|e| {
            eprintln!("nextcloud: {}: {e}; starting empty", path(dir).display());
            State::default()
        }),
        Err(_) => State::default(),
    }
}

/// Changes the state and writes it (renamed over the old one).
pub fn edit<R>(dir: &Path, f: impl FnOnce(&mut State) -> R) -> std::io::Result<R> {
    let mut s = load(dir);
    let r = f(&mut s);
    s.version = VERSION;
    std::fs::create_dir_all(dir)?;
    let tmp = dir.join(format!(".{FILE}.tmp"));
    std::fs::write(&tmp, serde_json::to_string_pretty(&s)? + "\n")?;
    std::fs::rename(tmp, path(dir))?;
    Ok(r)
}

/// The pairs: the config's, then the ones added here that don't overlap
/// them; pauses set here win.
pub fn pairs(cfg: &Config, st: &State, home: &Path) -> Vec<PairCfg> {
    let mut out: Vec<PairCfg> = Vec::new();
    let mut add = |local: &str, remote: &str, skip: &[String], paused: bool, source| {
        let root = expand(local, home);
        let id = root.display().to_string();
        if out
            .iter()
            .any(|p| p.root.starts_with(&root) || root.starts_with(&p.root))
        {
            eprintln!("nextcloud: {id} overlaps another folder pair; left out");
            return;
        }
        let list = |m: &BTreeMap<String, BTreeSet<String>>| -> Vec<String> {
            m.get(&id)
                .map(|s| s.iter().cloned().collect())
                .unwrap_or_default()
        };
        let (skipped, skipped_folders, trash) = (
            list(&st.skipped),
            list(&st.skipped_folders),
            list(&st.to_trash),
        );
        out.push(PairCfg {
            paused: st.paused.get(&id).copied().unwrap_or(paused),
            id,
            local: local.into(),
            root,
            remote: crate::nc::norm(remote),
            skip: skip.to_vec(),
            skipped,
            skipped_folders,
            trash,
            source,
        });
    };
    for f in &cfg.sync.folders {
        add(&f.local, &f.remote, &f.skip, f.paused, "config");
    }
    for f in &st.folders {
        if config::check_folder(&f.local, &f.remote).is_ok() {
            add(&f.local, &f.remote, &[], false, "app");
        }
    }
    out
}

/// Skips (`on`) or un-skips a file of a pair here.
pub fn skip_file(dir: &Path, id: &str, rel: &str, on: bool) -> std::io::Result<()> {
    edit(dir, |s| {
        let set = s.skipped.entry(id.to_string()).or_default();
        if on {
            set.insert(rel.to_string());
        } else {
            set.remove(rel);
        }
        if set.is_empty() {
            s.skipped.remove(id);
        }
    })
}

fn set_in(m: &mut BTreeMap<String, BTreeSet<String>>, id: &str, rel: &str, on: bool) {
    let set = m.entry(id.to_string()).or_default();
    if on {
        set.insert(rel.to_string());
    } else {
        set.remove(rel);
    }
    if set.is_empty() {
        m.remove(id);
    }
}

/// Skips (`on`: its local copy goes to the trash before the next run) or
/// un-skips a subfolder of a pair here. Answers whether it changed.
pub fn skip_folder(dir: &Path, id: &str, rel: &str, on: bool) -> std::io::Result<bool> {
    edit(dir, |s| {
        let had = s.skipped_folders.get(id).is_some_and(|f| f.contains(rel));
        set_in(&mut s.skipped_folders, id, rel, on);
        if on != had {
            set_in(&mut s.to_trash, id, rel, on);
        }
        had != on
    })
}

/// The local copies of these skipped folders are in the trash (a good run
/// applied the skip).
pub fn trashed(dir: &Path, id: &str, rels: &[String]) -> std::io::Result<()> {
    edit(dir, |s| {
        for r in rels {
            set_in(&mut s.to_trash, id, r, false);
        }
    })
}

/// "Sync this folder…": `local` defaults to `~/Nextcloud/<name>`. Errors:
/// `bad_path`, `overlap`.
pub fn add_folder(
    cfg: &Config,
    dir: &Path,
    home: &Path,
    remote: &str,
    local: Option<&str>,
) -> Result<String, &'static str> {
    let remote = crate::nc::norm(remote);
    let name = remote.rsplit('/').next().filter(|n| !n.is_empty());
    let local = match (local.map(str::trim).filter(|l| !l.is_empty()), name) {
        (Some(l), _) => l.to_string(),
        (None, Some(n)) => format!("~/Nextcloud/{n}"),
        (None, None) => "~/Nextcloud".into(),
    };
    config::check_folder(&local, &remote).map_err(|_| "bad_path")?;
    let root = expand(&local, home);
    let st = load(dir);
    if pairs(cfg, &st, home)
        .iter()
        .any(|p| p.root.starts_with(&root) || root.starts_with(&p.root))
    {
        return Err("overlap");
    }
    edit(dir, |s| {
        s.folders.push(Added {
            local: local.clone(),
            remote: remote.clone(),
        })
    })
    .map_err(|_| "store")?;
    Ok(root.display().to_string())
}

/// Removes a pair added here; `in_config` for one of the config.
pub fn remove_folder(dir: &Path, home: &Path, id: &str) -> Result<(), &'static str> {
    let found = edit(dir, |s| {
        let before = s.folders.len();
        s.folders
            .retain(|f| expand(&f.local, home).display().to_string() != id);
        let found = before != s.folders.len();
        if found {
            s.paused.remove(id);
            s.skipped.remove(id);
            s.skipped_folders.remove(id);
            s.to_trash.remove(id);
        }
        found
    })
    .map_err(|_| "store")?;
    if found { Ok(()) } else { Err("in_config") }
}

#[cfg(test)]
mod tests {
    use super::*;
    use spectra_nextcloud_core::config::file::parse_nextcloud_toml;

    #[test]
    fn added_folders_and_pauses_live_in_the_state() {
        let t = tempfile::tempdir().unwrap();
        let dir = t.path();
        let home = Path::new("/h");
        let cfg = parse_nextcloud_toml(
            "[[sync.folders]]\nlocal = \"~/Documents\"\nremote = \"/Documents\"\npaused = true\n",
        )
        .unwrap();
        let id = add_folder(&cfg, dir, home, "/Archive/2019", None).unwrap();
        assert_eq!(id, "/h/Nextcloud/2019");
        assert_eq!(
            add_folder(&cfg, dir, home, "/X", Some("~/Documents/x")),
            Err("overlap")
        );
        assert_eq!(
            add_folder(&cfg, dir, home, "/X", Some("rel")),
            Err("bad_path")
        );
        edit(dir, |s| s.paused.insert("/h/Documents".into(), false)).unwrap();
        let p = pairs(&cfg, &load(dir), home);
        assert_eq!(p.len(), 2);
        assert_eq!((p[0].source, p[0].paused), ("config", false));
        assert_eq!(
            (p[1].source, p[1].remote.as_str()),
            ("app", "/Archive/2019")
        );
        assert_eq!(remove_folder(dir, home, "/h/Documents"), Err("in_config"));
        remove_folder(dir, home, &id).unwrap();
        assert_eq!(pairs(&cfg, &load(dir), home).len(), 1);
    }

    #[test]
    fn skipped_folders_wait_for_the_trash_once() {
        let t = tempfile::tempdir().unwrap();
        let dir = t.path();
        let home = Path::new("/h");
        let cfg = parse_nextcloud_toml(
            "[[sync.folders]]\nlocal = \"~/Pictures\"\nremote = \"/Photos\"\nskip = [\"/Photos/Raw\"]\n",
        )
        .unwrap();
        let id = "/h/Pictures";
        assert!(skip_folder(dir, id, "2025/Family", true).unwrap());
        assert!(!skip_folder(dir, id, "2025/Family", true).unwrap());
        let p = &pairs(&cfg, &load(dir), home)[0];
        assert_eq!(p.skipped_folders, ["2025/Family"]);
        assert_eq!(p.trash, ["2025/Family"]);
        assert_eq!(p.unsynced(), ["Raw/", "2025/Family/"]);
        trashed(dir, id, &["2025/Family".into()]).unwrap();
        let p = &pairs(&cfg, &load(dir), home)[0];
        assert!(p.trash.is_empty());
        assert_eq!(p.skipped_folders, ["2025/Family"]);
        // Un-skipped before its run: nothing goes to the trash.
        skip_folder(dir, id, "Old", true).unwrap();
        skip_folder(dir, id, "Old", false).unwrap();
        let s = load(dir);
        assert!(s.to_trash.is_empty());
        assert_eq!(s.skipped_folders[id].len(), 1);
    }
}
