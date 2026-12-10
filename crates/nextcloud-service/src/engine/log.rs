//! What nextcloudcmd's log says, as a best effort: its lines are internal
//! and change with updates. Anything unread degrades to "Syncing…" (no
//! numbers) and a folder-level error, never to a failure.
//!
//! Read: `Completed propagation of "<path>" … with status <Status>` (a file
//! done; an `…Error` status or `FileNameInvalid`/`FileNameClash` names a
//! file in error), and a few words that tell why a run failed.

/// The path and whether it failed, from a "Completed propagation" line.
pub fn completed(line: &str) -> Option<(String, bool)> {
    let i = line.find("Completed propagation of \"")?;
    let rest = &line[i + "Completed propagation of \"".len()..];
    let end = rest.find('"')?;
    let path = rest[..end].to_string();
    let status = rest[end..]
        .split("status ")
        .nth(1)
        .map(|s| s.split_whitespace().next().unwrap_or(""))
        .unwrap_or("");
    let failed = status.contains("Error")
        || status.contains("FileNameInvalid")
        || status.contains("FileNameClash");
    Some((path, failed))
}

/// Why a failed run failed, from its log: `no_space`, else `failed`.
pub fn why(tail: &[String]) -> &'static str {
    let any = |w: &str| tail.iter().any(|l| l.contains(w));
    if any("Insufficient Storage")
        || any("No space left")
        || any("insufficient storage")
        || any("quota")
    {
        "no_space"
    } else {
        "failed"
    }
}

/// A run's counts as its log goes.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Counts {
    pub done: u32,
    pub failed: Vec<String>,
}

impl Counts {
    /// Takes one line; true when it changed the counts.
    pub fn take(&mut self, line: &str) -> bool {
        match completed(line) {
            Some((p, true)) => {
                self.done += 1;
                self.failed.push(p);
                true
            }
            Some((_, false)) => {
                self.done += 1;
                true
            }
            None => false,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_what_it_knows() {
        let ok = r#"12-10 10:15:12:345 [ info nextcloud.sync.propagator ]:	Completed propagation of "Notes/a.md" by OCC::PropagateUploadFileNG(0x55) with status OCC::SyncFileItem::Success result: """#;
        let bad = r#"[ info nextcloud.sync.propagator ]: Completed propagation of "scan:aux.pdf" by OCC::PropagateIgnoreJob(0x1) with status OCC::SyncFileItem::FileNameInvalid result: "File names containing the character ':' are not supported""#;
        assert_eq!(completed(ok), Some(("Notes/a.md".into(), false)));
        assert_eq!(completed(bad), Some(("scan:aux.pdf".into(), true)));
        assert_eq!(completed("#### Discovery end ####"), None);
        let mut c = Counts::default();
        assert!(c.take(ok) && c.take(bad) && !c.take("other"));
        assert_eq!(
            (c.done, c.failed.as_slice()),
            (2, &["scan:aux.pdf".to_string()][..])
        );
        assert_eq!(why(&["HTTP 507 Insufficient Storage".into()]), "no_space");
        assert_eq!(why(&["something".into()]), "failed");
    }
}
