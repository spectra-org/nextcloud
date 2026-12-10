//! After every run: the conflict copies in a pair, found by the client's
//! names (a run that only made conflicts exits 0: nextcloudcmd 35).

use std::collections::BTreeSet;
use std::path::Path;

use spectra_nextcloud_core::conflict;

use super::files::ignored;

/// Every conflict copy under `root`, relative to it.
pub fn conflicts(root: &Path, hidden: bool) -> BTreeSet<String> {
    let mut out = BTreeSet::new();
    walk(root, "", hidden, &mut out);
    out
}

fn walk(dir: &Path, rel: &str, hidden: bool, out: &mut BTreeSet<String>) {
    let Ok(rd) = std::fs::read_dir(dir) else {
        return;
    };
    for e in rd.flatten() {
        let name = e.file_name().to_string_lossy().into_owned();
        if ignored(&name, hidden) {
            continue;
        }
        let child = if rel.is_empty() {
            name.clone()
        } else {
            format!("{rel}/{name}")
        };
        match e.file_type() {
            Ok(t) if t.is_dir() => walk(&e.path(), &child, hidden, out),
            Ok(t) if t.is_file() && conflict::parse(&name).is_some() => {
                out.insert(child);
            }
            _ => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_copies_at_any_depth() {
        let t = tempfile::tempdir().unwrap();
        let r = t.path();
        std::fs::create_dir_all(r.join("a/b")).unwrap();
        for f in [
            "budget.ods",
            "budget (conflicted copy 2026-12-10 101512).ods",
            "a/b/x (case clash from 2026-12-10 101512).txt",
            "a/plain.txt",
        ] {
            std::fs::write(r.join(f), "").unwrap();
        }
        let c: Vec<_> = conflicts(r, false).into_iter().collect();
        assert_eq!(
            c,
            [
                "a/b/x (case clash from 2026-12-10 101512).txt",
                "budget (conflicted copy 2026-12-10 101512).ods"
            ]
        );
    }
}
