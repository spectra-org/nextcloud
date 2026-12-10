//! The Nextcloud client's conflict file names (its `src/common/utility.cpp`):
//! `name (conflicted copy [user ]yyyy-MM-dd hhmmss).ext`, case clashes
//! `name (case clash from yyyy-MM-dd hhmmss).ext`, and the old
//! `name_conflict-yyyyMMdd-hhmmss.ext`. A conflict is found by its name
//! only: a renamed copy is just a file.

/// What a conflict file's name says.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Conflict {
    /// The name of the file it conflicts with.
    pub original: String,
    /// `conflict` or `case_clash`.
    pub kind: &'static str,
    /// Who made it, when the client wrote a user into the name.
    pub user: Option<String>,
    /// `yyyy-MM-dd hhmmss` (the old form: `yyyyMMdd-hhmmss`).
    pub when: String,
}

fn is_stamp(s: &str) -> bool {
    let b = s.as_bytes();
    b.len() == 17
        && b.iter().enumerate().all(|(i, c)| match i {
            4 | 7 => *c == b'-',
            10 => *c == b' ',
            _ => c.is_ascii_digit(),
        })
}

fn is_old_stamp(s: &str) -> bool {
    let b = s.as_bytes();
    b.len() == 15
        && b.iter().enumerate().all(|(i, c)| {
            if i == 8 {
                *c == b'-'
            } else {
                c.is_ascii_digit()
            }
        })
}

/// The conflict a file name (no directory) stands for, if it is one.
pub fn parse(name: &str) -> Option<Conflict> {
    for (marker, kind) in [
        (" (conflicted copy ", "conflict"),
        (" (case clash from ", "case_clash"),
    ] {
        let Some(i) = name.find(marker) else {
            continue;
        };
        let rest = &name[i + marker.len()..];
        let Some(close) = rest.find(')') else {
            continue;
        };
        let inside = &rest[..close];
        if inside.len() < 17 || !is_stamp(&inside[inside.len() - 17..]) {
            continue;
        }
        let user = inside[..inside.len() - 17].trim_end();
        if kind == "case_clash" && !user.is_empty() {
            continue;
        }
        return Some(Conflict {
            original: format!("{}{}", &name[..i], &rest[close + 1..]),
            kind,
            user: (!user.is_empty()).then(|| user.to_string()),
            when: inside[inside.len() - 17..].to_string(),
        });
    }
    let i = name.find("_conflict-")?;
    let rest = &name[i + "_conflict-".len()..];
    let stamp = rest.get(..15).filter(|s| is_old_stamp(s))?;
    Some(Conflict {
        original: format!("{}{}", &name[..i], &rest[15..]),
        kind: "conflict",
        user: None,
        when: stamp.to_string(),
    })
}

/// "Keep both": the name a conflict copy takes as a normal file,
/// `budget (alice, 2026-12-10).ods`; `taken` says which names exist.
pub fn keep_both_name(c: &Conflict, user: &str, taken: impl Fn(&str) -> bool) -> String {
    let date = if c.when.len() == 17 {
        c.when[..10].to_string()
    } else {
        format!("{}-{}-{}", &c.when[..4], &c.when[4..6], &c.when[6..8])
    };
    let who = c.user.as_deref().unwrap_or(user);
    let (stem, ext) = split_ext(&c.original);
    let label = if who.is_empty() {
        date
    } else {
        format!("{who}, {date}")
    };
    let mut n = 1;
    loop {
        let more = if n == 1 {
            String::new()
        } else {
            format!(" {n}")
        };
        let name = format!("{stem} ({label}{more}){ext}");
        if !taken(&name) {
            return name;
        }
        n += 1;
    }
}

/// `budget.ods` → (`budget`, `.ods`); a dotfile or no dot: no extension.
fn split_ext(name: &str) -> (&str, &str) {
    match name.rfind('.') {
        Some(i) if i > 0 => (&name[..i], &name[i..]),
        _ => (name, ""),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_clients_names() {
        let c = parse("budget (conflicted copy 2026-12-10 101512).ods").unwrap();
        assert_eq!(c.original, "budget.ods");
        assert_eq!((c.kind, c.user.as_deref()), ("conflict", None));
        assert_eq!(c.when, "2026-12-10 101512");
        let c = parse("budget (conflicted copy alice 2026-12-10 101512).ods").unwrap();
        assert_eq!(c.original, "budget.ods");
        assert_eq!(c.user.as_deref(), Some("alice"));
        let c = parse("README (case clash from 2026-12-10 101512)").unwrap();
        assert_eq!((c.original.as_str(), c.kind), ("README", "case_clash"));
        let c = parse("notes.tar_conflict-20201231-235959.gz").unwrap();
        assert_eq!(c.original, "notes.tar.gz");
        let c = parse(".bashrc (conflicted copy 2026-12-10 101512)").unwrap();
        assert_eq!(c.original, ".bashrc");
    }

    #[test]
    fn look_alikes_are_files() {
        for n in [
            "budget.ods",
            "budget (conflicted copy).ods",
            "budget (conflicted copy 2026-12-10).ods",
            "budget (case clash from bob 2026-12-10 101512).ods",
            "x_conflict-2020.txt",
        ] {
            assert_eq!(parse(n), None, "{n}");
        }
    }

    #[test]
    fn keep_both_names_a_free_file() {
        let c = parse("budget (conflicted copy 2026-12-10 101512).ods").unwrap();
        assert_eq!(
            keep_both_name(&c, "alice", |_| false),
            "budget (alice, 2026-12-10).ods"
        );
        assert_eq!(
            keep_both_name(&c, "alice", |n| n == "budget (alice, 2026-12-10).ods"),
            "budget (alice, 2026-12-10 2).ods"
        );
        let c = parse("x_conflict-20201231-235959").unwrap();
        assert_eq!(keep_both_name(&c, "", |_| false), "x (2020-12-31)");
    }
}
