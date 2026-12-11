use super::*;

/// A log as nextcloudcmd writes it: a run's start, then `lines` (each
/// after qDebug's prefix unless it has one).
fn log(lines: &[&str]) -> Vec<String> {
    let mut v = vec![
        "12-11 09:14:02:101 [ info nextcloud.sync.engine ]:\t#### Discovery start ####################################################".to_string(),
        "12-11 09:14:02:102 [ info nextcloud.sync.accessmanager ]:\t2 \"PROPFIND\" \"https://cloud.example.org/remote.php/dav/files/alice/Documents\" has X-Request-ID \"a1\"".into(),
    ];
    v.extend(lines.iter().map(|l| {
        if l.contains("]:") || l.starts_with('#') {
            l.to_string()
        } else {
            format!("12-11 09:14:03:401 [ warning nextcloud.sync.engine ]:\t{l}")
        }
    }));
    v
}

fn kind(lines: &[&str]) -> &'static str {
    classify(&log(lines), "~/Documents", "/Documents", false).kind
}

#[test]
fn each_failure_class_has_its_kind() {
    let cases: [(&[&str], &str); 15] = [
        (
            &["SQL error: \"database is locked\" in \"PRAGMA journal_mode=WAL;\""],
            "other_client",
        ),
        (
            &[
                "An old sync journal \"/home/alice/Documents/._sync_8c1f.db\" was found, but could not be removed. Please make sure that no application is currently using it.",
            ],
            "other_client",
        ),
        (
            &["Source dir '/home/alice/Documents' does not exist."],
            "local_missing",
        ),
        (
            &["Error opening \"/home/alice/Documents/a.txt\": Permission denied"],
            "local_access",
        ),
        (
            &[
                "Unable to open or create the local sync database. Make sure you have write access in the sync folder.",
            ],
            "local_access",
        ),
        (&["Free space on disk is less than 250 MB"], "disk_full"),
        (
            &["Error writing to \"/home/alice/Documents/big.iso\": No space left on device"],
            "disk_full",
        ),
        (
            &[
                "Could not complete propagation of \"big.iso\" by OCC::PropagateUploadFileNG(0x1) with status OCC::SyncFileItem::NormalError and error: \"Server replied \\\"507 Insufficient Storage\\\"\"",
            ],
            "no_space",
        ),
        (
            &["Authentication error: Either username or password are wrong."],
            "signin",
        ),
        (
            &["SSL handshake failed: the certificate is self-signed"],
            "tls",
        ),
        (
            &[
                "Network job timeout QUrl(\"https://cloud.example.org/status.php\")",
                "Error connecting to server: Connection refused",
            ],
            "offline",
        ),
        (&["Host cloud.example.org not found"], "offline"),
        (
            &["Server cloud.example.org is currently in maintenance mode."],
            "server",
        ),
        (
            &["Server replied with error: 500 Internal Server Error"],
            "server",
        ),
        (&["something odd happened"], "failed"),
    ];
    for (lines, want) in cases {
        assert_eq!(kind(lines), want, "{lines:?}");
    }
}

#[test]
fn a_journal_error_is_the_desktop_clients_while_it_runs() {
    let l = log(&["Cannot open the sync journal"]);
    assert_eq!(
        classify(&l, "~/Documents", "/Documents", true).kind,
        "other_client"
    );
    assert_eq!(
        classify(&l, "~/Documents", "/Documents", false).kind,
        "local_access"
    );
}

#[test]
fn reasons_are_plain_words() {
    let other = classify(
        &log(&["database is locked"]),
        "~/Documents",
        "/Documents",
        false,
    );
    assert_eq!(
        other.reason,
        "Another sync client is using this folder. Quit the Nextcloud desktop client, then Try again"
    );
    let access = classify(
        &log(&["Permission denied"]),
        "~/Documents",
        "/Documents",
        false,
    );
    assert_eq!(
        access.reason,
        "Can't write to ~/Documents (permission denied)"
    );
    let maint = classify(
        &log(&["Server x is currently in maintenance mode."]),
        "~/D",
        "/D",
        false,
    );
    assert_eq!(maint.reason, "The server is in maintenance mode");
}

#[test]
fn an_unknown_failure_says_the_last_error_line() {
    let l = log(&[
        "Something first went wrong",
        "12-11 09:14:04:001 [ info nextcloud.sync.engine ]:\tsome info after it",
        "12-11 09:14:04:002 [ info nextcloud.sync.propagator ]:\tCompleted propagation of \"a.txt\" by OCC::PropagateDownloadFile(0x1) with status OCC::SyncFileItem::Success",
    ]);
    let f = classify(&l, "~/Documents", "/Documents", false);
    assert_eq!(
        f,
        Failure::new("failed", "Something first went wrong".to_string())
    );
    // An unlevelled line counts when it says error.
    let l = vec!["ok".to_string(), "#### ERROR during sync: \"weird\"".into()];
    assert_eq!(
        classify(&l, "~/D", "/D", false).reason,
        "#### ERROR during sync: \"weird\""
    );
    // Nothing that reads as an error: the generic words.
    let quiet = vec!["12-11 09:14:04:001 [ info nextcloud.sync.engine ]:\tfine".to_string()];
    assert_eq!(
        classify(&quiet, "~/D", "/D", false).reason,
        "The sync failed (Show log has the details)"
    );
}

#[test]
fn a_long_line_is_shortened() {
    let long = "x".repeat(400);
    let r = classify(&log(&[&long]), "~/D", "/D", false).reason;
    assert_eq!(r.chars().count(), REASON_MAX);
    assert!(r.ends_with('…'));
}

#[test]
fn a_timestamp_is_no_status_code() {
    // "…:401" in a time must not read as HTTP 401.
    assert_eq!(
        kind(&["12-11 09:14:03:401 [ warning x ]:\tstrange"]),
        "failed"
    );
}
