use super::super::fail::classify;
use super::*;

const FILE: &str = "games/space-engineers/default/Saves/Star System/Backup/2026-05-04 184209/Pertam-12345d60133.vx2";

/// The owner's Documents run (2026-12-11), paths as logged: one file's
/// GET answered 503 (the server's file cache lists it, its storage lacks
/// it), the propagator's FatalError aborts the run and cancels the other
/// downloads, and many items were conflicts. Other requests went through.
fn owners_run() -> Vec<String> {
    [
        r#"12-11 08:02:10:101 [ info nextcloud.sync.engine ]:	#### Discovery end ####################################################"#,
        r#"12-11 08:02:10:340 [ info nextcloud.sync.propagator ]:	Completed propagation of "security/recovery-keys/github.txt" by OCC::PropagateDownloadFile(0x5a1) with status OCC::SyncFileItem::Conflict"#,
        r#"12-11 08:02:10:352 [ info nextcloud.sync.propagator ]:	Completed propagation of "newconf.cfg" by OCC::PropagateDownloadFile(0x5a2) with status OCC::SyncFileItem::Conflict"#,
        r#"12-11 08:02:11:512 [ warning nextcloud.sync.networkjob ]:	QNetworkReply::ServiceUnavailableError "Server replied \"503 Service Unavailable\" to \"GET https://cloud.example.org/remote.php/dav/files/alice/Documents/games/space-engineers/default/Saves/Star%20System/Backup/2026-05-04%20184209/Pertam-12345d60133.vx2\"" QVariant(int, 503) "<?xml version=\"1.0\" encoding=\"utf-8\"?>"#,
        r#"12-11 08:02:11:530 [ warning nextcloud.sync.propagator ]:	Could not complete propagation of "games/space-engineers/default/Saves/Star System/Backup/2026-05-04 184209/Pertam-12345d60133.vx2" by OCC::PropagateDownloadFile(0x5b0) with status OCC::SyncFileItem::FatalError and error: "Could not open file: Documents/games/space-engineers/default/Saves/Star System/Backup/2026-05-04 184209/Pertam-12345d60133.vx2 (657063), file doesn't seem to exist""#,
        r#"12-11 08:02:11:531 [ warning nextcloud.sync.propagator ]:	Could not complete propagation of "games/space-engineers/default/Saves/Star System/Backup/2026-05-04 184209/Pertam-12345d60134.vx2" by OCC::PropagateDownloadFile(0x5b1) with status OCC::SyncFileItem::SoftError and error: "Operation canceled""#,
        r#"12-11 08:02:11:540 [ info nextcloud.sync.engine ]:	Sync run took 1439 ms"#,
    ]
    .iter()
    .map(|s| s.to_string())
    .collect()
}

#[test]
fn the_owners_run_is_one_broken_file_not_offline() {
    let tail = owners_run();
    assert_eq!(broken_file(&tail, "/Documents").as_deref(), Some(FILE));
    let f = classify(&tail, "~/Documents", "/Documents", false);
    assert_eq!(f.kind, "server_file_broken");
    assert_eq!(f.file.as_deref(), Some(FILE));
    assert_eq!(
        f.reason,
        "The server can't deliver one file: Pertam-12345d60133.vx2 (it may be missing on the server)"
    );
}

#[test]
fn a_single_5xx_get_without_the_fatal_line() {
    // Only the 503 and other files going through: still that one file.
    let tail: Vec<String> = owners_run()
        .into_iter()
        .filter(|l| !l.contains("FatalError"))
        .collect();
    assert_eq!(broken_file(&tail, "/Documents").as_deref(), Some(FILE));
    // Nothing else went through: the server itself, not one file.
    let only: Vec<String> = tail.into_iter().filter(|l| l.contains("503")).collect();
    assert_eq!(broken_file(&only, "/Documents"), None);
    assert_ne!(
        classify(&only, "~/Documents", "/Documents", false).kind,
        "server_file_broken"
    );
}

#[test]
fn two_files_failing_is_the_server() {
    let mut tail = owners_run();
    tail.retain(|l| !l.contains("FatalError"));
    tail.push(r#"[ warning nextcloud.sync.networkjob ]:	"Server replied \"503 Service Unavailable\" to \"GET https://cloud.example.org/remote.php/dav/files/alice/Documents/other.txt\"""#.into());
    assert_eq!(broken_file(&tail, "/Documents"), None);
}

#[test]
fn the_repair_hint() {
    assert_eq!(
        repair_hint("alice", "/Documents", FILE),
        "occ files:scan alice --path=\"alice/files/Documents/games/space-engineers/default/Saves/Star System/Backup/2026-05-04 184209\""
    );
    assert_eq!(
        repair_hint("alice", "/", "a.txt"),
        "occ files:scan alice --path=\"alice/files\""
    );
}
