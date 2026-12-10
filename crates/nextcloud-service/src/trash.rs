//! The home trash (freedesktop.org Trash spec): `files/<name>` and
//! `info/<name>.trashinfo`, so Files' trash can undo what a conflict's
//! "keep" replaced. Only within one filesystem (a rename).

use std::path::Path;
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

/// Moves `path` into the trash at `trash` (`$XDG_DATA_HOME/Trash`).
pub fn put(trash: &Path, path: &Path) -> std::io::Result<()> {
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
    if let Err(e) = std::fs::rename(path, files.join(&target)) {
        let _ = std::fs::remove_file(&info_file);
        return Err(e);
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
}
