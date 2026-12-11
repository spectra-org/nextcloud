use super::super::fail::classify;
use super::*;

const FILE: &str =
    "games/space-engineers/default/Saves/Star System/Backup/2026-05-04 184209/Sandbox_config.sbc";

/// The owner's Documents run (nextcloudcmd 35.0.3, 2026-12-11), its lines
/// about that folder copied verbatim: the GETs, one file's 503 (the
/// server's file cache lists it, its storage lacks it), the FatalError
/// that aborts the run, the cancelled downloads (SoftError), a folder
/// made fine, "Sync run took", "Closing DB".
fn owners_run() -> Vec<String> {
    include_str!(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/tests/fixtures/owners-run.log"
    ))
    .lines()
    .map(String::from)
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
        "The server can't deliver one file: Sandbox_config.sbc (it may be missing on the server)"
    );
}

#[test]
fn a_single_5xx_get_without_the_fatal_line() {
    // Only the 503 and another item done: still that one file.
    let tail: Vec<String> = owners_run()
        .into_iter()
        .filter(|l| !l.contains("FatalError"))
        .collect();
    assert_eq!(broken_file(&tail, "/Documents").as_deref(), Some(FILE));
    // Nothing else went through: the server itself, not one file.
    let only: Vec<String> = tail
        .into_iter()
        .filter(|l| l.contains("HTTP status 503"))
        .collect();
    assert!(!only.is_empty());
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
    tail.push("12-11 07:33:13:582 [ warning nextcloud.sync.networkjob ]:\tNetwork request error \"Error transferring https://cloud.example.org/remote.php/dav/files/alice/Documents/other.txt - server replied: Service Unavailable\" HTTP status 503 httpReason \"Service Unavailable\"".into());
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
