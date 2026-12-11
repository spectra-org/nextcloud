//! The home trash (freedesktop.org Trash spec): `files/<name>` and
//! `info/<name>.trashinfo`, so Files' trash can undo what a conflict's
//! "keep" replaced or what skipping a folder removed. Only within one
//! filesystem (a rename, a hard link).

use std::os::unix::fs::MetadataExt;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

fn encode(p: &str) -> String {
    p.bytes()
        .map(|b| match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' | b'/' => {
                (b as char).to_string()
            }
            _ => format!("%{b:02X}"),
        })
        .collect()
}

/// `YYYY-MM-DDThh:mm:ss` (UTC) of Unix seconds.
fn stamp(secs: u64) -> String {
    let days = (secs / 86400) as i64;
    let rem = secs % 86400;
    // Howard Hinnant's civil_from_days.
    let z = days + 719468;
    let era = z.div_euclid(146097);
    let doe = z - era * 146097;
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = yoe + era * 400 + i64::from(m <= 2);
    format!(
        "{y:04}-{m:02}-{d:02}T{:02}:{:02}:{:02}",
        rem / 3600,
        rem / 60 % 60,
        rem % 60
    )
}

/// A free entry for `path` in the trash, its `.trashinfo` written:
/// (`files/<name>`, the info file).
fn reserve(trash: &Path, path: &Path) -> std::io::Result<(PathBuf, PathBuf)> {
    let files = trash.join("files");
    let info = trash.join("info");
    std::fs::create_dir_all(&files)?;
    std::fs::create_dir_all(&info)?;
    let name = path
        .file_name()
        .ok_or_else(|| std::io::Error::other("no name"))?
        .to_string_lossy()
        .into_owned();
    let mut n = 1;
    let mut target = name.clone();
    while files.join(&target).exists() || info.join(format!("{target}.trashinfo")).exists() {
        n += 1;
        target = format!("{name}.{n}");
    }
    let secs = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    let abs = std::path::absolute(path)?;
    let text = format!(
        "[Trash Info]\nPath={}\nDeletionDate={}\n",
        encode(&abs.to_string_lossy()),
        stamp(secs)
    );
    let info_file = info.join(format!("{target}.trashinfo"));
    std::fs::write(&info_file, text)?;
    Ok((files.join(&target), info_file))
}

/// Moves `path` into the trash at `trash` (`$XDG_DATA_HOME/Trash`).
pub fn put(trash: &Path, path: &Path) -> std::io::Result<()> {
    let (target, info_file) = reserve(trash, path)?;
    if let Err(e) = std::fs::rename(path, target) {
        let _ = std::fs::remove_file(&info_file);
        return Err(e);
    }
    Ok(())
}

/// A trash entry a folder's files are linked into (`link`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Linked {
    pub entry: PathBuf,
    pub info: PathBuf,
}

/// Hard-links every file of `dir` into one new trash entry and leaves the
/// folder in place: what a sync then deletes here stays in the trash (the
/// sync deletes it itself, so its journal forgets it; a folder moved away
/// first would read as deleted here and be deleted on the server once
/// synced again). `None` when there is no such folder.
pub fn link(trash: &Path, dir: &Path) -> std::io::Result<Option<Linked>> {
    if !dir.is_dir() {
        return Ok(None);
    }
    let (entry, info) = reserve(trash, dir)?;
    if let Err(e) = link_tree(dir, &entry) {
        let _ = std::fs::remove_dir_all(&entry);
        let _ = std::fs::remove_file(&info);
        return Err(e);
    }
    Ok(Some(Linked { entry, info }))
}

fn link_tree(from: &Path, to: &Path) -> std::io::Result<()> {
    std::fs::create_dir(to)?;
    for e in std::fs::read_dir(from)? {
        let e = e?;
        let (src, dst) = (e.path(), to.join(e.file_name()));
        let t = e.file_type()?;
        if t.is_dir() {
            link_tree(&src, &dst)?;
        } else if t.is_symlink() {
            std::os::unix::fs::symlink(std::fs::read_link(&src)?, &dst)?;
        } else {
            std::fs::hard_link(&src, &dst)?;
        }
    }
    Ok(())
}

/// After the sync: a linked file still in `dir` (the sync kept it, changed
/// or new here) leaves the trash again, so the trash holds what was
/// removed; empty folders go, and an empty entry with its info.
pub fn unlink_kept(l: &Linked, dir: &Path) -> std::io::Result<()> {
    prune(&l.entry, dir)?;
    if !l.entry.exists() {
        std::fs::remove_file(&l.info)?;
    }
    Ok(())
}

fn prune(t: &Path, here: &Path) -> std::io::Result<()> {
    for e in std::fs::read_dir(t)? {
        let e = e?;
        let (tp, hp) = (e.path(), here.join(e.file_name()));
        if e.file_type()?.is_dir() {
            prune(&tp, &hp)?;
            continue;
        }
        let a = std::fs::symlink_metadata(&tp)?;
        let same = std::fs::symlink_metadata(&hp).is_ok_and(|b| {
            if a.file_type().is_symlink() {
                b.file_type().is_symlink()
            } else {
                (a.dev(), a.ino()) == (b.dev(), b.ino())
            }
        });
        if same {
            std::fs::remove_file(&tp)?;
        }
    }
    if std::fs::read_dir(t)?.next().is_none() {
        std::fs::remove_dir(t)?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn into_the_trash_with_its_info() {
        let t = tempfile::tempdir().unwrap();
        let f = t.path().join("a b.ods");
        std::fs::write(&f, "x").unwrap();
        let trash = t.path().join("Trash");
        put(&trash, &f).unwrap();
        std::fs::write(&f, "y").unwrap();
        put(&trash, &f).unwrap();
        assert!(!f.exists());
        assert!(trash.join("files/a b.ods").exists() && trash.join("files/a b.ods.2").exists());
        let info = std::fs::read_to_string(trash.join("info/a b.ods.trashinfo")).unwrap();
        assert!(info.contains("/a%20b.ods\nDeletionDate="), "{info}");
        assert_eq!(stamp(1796895600), "2026-12-10T09:40:00");
    }

    #[test]
    fn a_folder_linked_in_keeps_what_the_sync_removed() {
        let t = tempfile::tempdir().unwrap();
        let dir = t.path().join("Pictures/Family");
        std::fs::create_dir_all(dir.join("2019")).unwrap();
        std::fs::write(dir.join("a.jpg"), "a").unwrap();
        std::fs::write(dir.join("2019/b.jpg"), "b").unwrap();
        std::fs::write(dir.join("new.txt"), "only here").unwrap();
        let trash = t.path().join("Trash");
        let l = link(&trash, &dir).unwrap().unwrap();
        assert!(dir.join("a.jpg").exists(), "the folder stays for the sync");
        assert_eq!(l.entry, trash.join("files/Family"));
        // The sync removes what the server has unchanged.
        std::fs::remove_file(dir.join("a.jpg")).unwrap();
        std::fs::remove_dir_all(dir.join("2019")).unwrap();
        unlink_kept(&l, &dir).unwrap();
        assert_eq!(std::fs::read_to_string(l.entry.join("a.jpg")).unwrap(), "a");
        assert_eq!(
            std::fs::read_to_string(l.entry.join("2019/b.jpg")).unwrap(),
            "b"
        );
        assert!(!l.entry.join("new.txt").exists());
        assert!(dir.join("new.txt").exists());
        let info = std::fs::read_to_string(&l.info).unwrap();
        assert!(info.contains("/Pictures/Family\n"), "{info}");
        // Nothing removed: no entry left.
        let l = link(&trash, &dir).unwrap().unwrap();
        unlink_kept(&l, &dir).unwrap();
        assert!(!l.entry.exists() && !l.info.exists());
        assert_eq!(link(&trash, &t.path().join("gone")).unwrap(), None);
    }
}
