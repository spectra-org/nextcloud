//! Why a run failed, from its log as a best effort (nextcloudcmd's lines
//! are internal): a kind clients act on and a reason in plain words. What
//! no rule knows is `failed`, its reason the log's last error line.

/// A failed run: `kind` is the folder's `error`, `reason` its words.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Failure {
    pub kind: &'static str,
    pub reason: String,
    /// With `server_file_broken`: the file, relative to the pair.
    pub file: Option<String>,
}

impl Failure {
    pub fn new(kind: &'static str, reason: impl Into<String>) -> Self {
        Self {
            kind,
            reason: reason.into(),
            file: None,
        }
    }
}

/// The reason clients show when the service gave none (an older one's
/// state) and the CLI's words for a kind. `local`: the folder as
/// configured (`~/Documents`).
pub fn reason_of(kind: &str, local: &str) -> String {
    match kind {
        "offline" => "Can't reach the server; trying again by itself".into(),
        "signin" => "The server refused the sign-in: sign in again".into(),
        "no_space" => "Your Nextcloud storage is full".into(),
        "disk_full" => "This computer's disk is full".into(),
        "other_client" => "Another sync client is using this folder. Quit the Nextcloud desktop client, then Try again".into(),
        "local_access" => format!("Can't write to {local} (permission denied)"),
        "local_missing" => format!("{local} is missing and can't be made"),
        "server" => "The server had an error; it may be busy or updating".into(),
        "maintenance" => "The server is in maintenance mode".into(),
        "tls" => "The server's certificate isn't trusted".into(),
        "no_client" => "nextcloudcmd is missing (it comes with spectra-nextcloud)".into(),
        _ => "The sync failed (Show log has the details)".into(),
    }
}

/// The sync journal could not be opened or written.
const JOURNAL: [&str; 4] = [
    "cannot open the sync journal",
    "no way to create a sync journal",
    "unable to open or create the local sync database",
    "unable to read from the sync journal",
];
/// Another program holds the journal (the desktop client on this folder).
const HELD: [&str; 4] = [
    "database is locked",
    "database is busy",
    "sqlite_busy",
    "no application is currently using it",
];
const ACCESS: [&str; 4] = [
    "permission denied",
    "operation not permitted",
    "read-only file system",
    "write access",
];
const DISK: [&str; 3] = [
    "no space left on device",
    "free space on disk is less than",
    "disk space is low",
];
const QUOTA: [&str; 4] = [
    "insufficient storage",
    "out of quota",
    "quota exceeded",
    "not enough free space on the server",
];
const AUTH: [&str; 5] = [
    "authentication error",
    "host requires authentication",
    "invalid credentials",
    "authentication failed",
    "unauthorized",
];
const TLS: [&str; 4] = [
    "ssl handshake",
    "certificate is not trusted",
    "self-signed certificate",
    "certificate has expired",
];
const NET: [&str; 9] = [
    "host not found",
    "connection refused",
    "network is unreachable",
    "network unreachable",
    "connection timed out",
    "socket operation timed out",
    "temporary failure in name resolution",
    "error connecting to server",
    "remote host closed",
];
const SERVER: [&str; 5] = [
    "internal server error",
    "service unavailable",
    "bad gateway",
    "gateway timeout",
    "server replied with error",
];

/// A failed run's kind and reason from its log's last lines. `local`: the
/// folder as configured, `remote` its server folder; `desktop`: the Nextcloud desktop client runs
/// (`desktop_client_running`), which makes a journal error its doing.
pub fn classify(tail: &[String], local: &str, remote: &str, desktop: bool) -> Failure {
    let lower: Vec<String> = tail.iter().map(|l| l.to_lowercase()).collect();
    let any = |words: &[&str]| lower.iter().any(|l| words.iter().any(|w| l.contains(w)));
    let kind = |k: &'static str| Failure::new(k, reason_of(k, local));
    let journal = any(&JOURNAL);
    if any(&HELD) || (journal && desktop) {
        kind("other_client")
    } else if let Some(file) = super::broken::broken_file(tail, remote) {
        super::broken::failure(file)
    } else if lower
        .iter()
        .any(|l| l.contains("source dir") && l.contains("does not exist"))
    {
        kind("local_missing")
    } else if any(&ACCESS) || journal {
        kind("local_access")
    } else if any(&DISK) {
        kind("disk_full")
    } else if any(&QUOTA) {
        kind("no_space")
    } else if any(&AUTH) {
        kind("signin")
    } else if any(&TLS) {
        kind("tls")
    } else if any(&NET)
        || lower
            .iter()
            .any(|l| l.contains("host ") && l.contains(" not found"))
    {
        kind("offline")
    } else if any(&["maintenance mode"]) {
        Failure::new("server", reason_of("maintenance", local))
    } else if any(&SERVER) {
        kind("server")
    } else {
        match last_error(tail) {
            Some(l) => Failure::new("failed", l),
            None => kind("failed"),
        }
    }
}

/// A log line's message: after qDebug's `<time> [ <level> <category> ]:`.
fn message(line: &str) -> (&str, &str) {
    if let Some(open) = line.find("[ ")
        && let Some(close) = line[open..].find("]:")
    {
        let head = &line[open + 2..open + close];
        let level = head.split_whitespace().next().unwrap_or("");
        return (level, line[open + close + 2..].trim());
    }
    ("", line.trim())
}

/// The longest reason a client gets (the log has the rest).
const REASON_MAX: usize = 160;

/// The last line that reads as an error: a `warning`, `critical` or
/// `fatal` one, or an unlevelled one that says error or failed; a file
/// done well is not one.
pub fn last_error(tail: &[String]) -> Option<String> {
    tail.iter().rev().find_map(|l| {
        if super::completed(l).is_some_and(|(_, failed)| !failed) {
            return None;
        }
        let (level, msg) = message(l);
        let lower = msg.to_lowercase();
        let errorish = match level {
            "warning" | "critical" | "fatal" => true,
            "" => lower.contains("error") || lower.contains("failed"),
            _ => false,
        };
        (errorish && !msg.is_empty()).then(|| shorten(msg))
    })
}

fn shorten(s: &str) -> String {
    let s = s.trim();
    if s.chars().count() <= REASON_MAX {
        return s.to_string();
    }
    let cut: String = s.chars().take(REASON_MAX - 1).collect();
    format!("{}…", cut.trim_end())
}

/// A log line that says the sync journal is held by another program:
/// nextcloudcmd 35 logs it only after its busy wait (about 100 s, seen in
/// vm-sync), so one line is a stall well past 10 s.
pub fn journal_held(line: &str) -> bool {
    let l = line.to_lowercase();
    HELD.iter().any(|w| l.contains(w))
}

/// The warning a running sync shows while the journal is held or the
/// desktop client runs: not a failure, the run may still go through.
pub fn other_client_warning() -> spectra_nextcloud_core::model::Warning {
    spectra_nextcloud_core::model::Warning {
        kind: "other_client".into(),
        reason: "Another sync client is using this folder. Quit the Nextcloud desktop client"
            .into(),
    }
}

/// The Nextcloud desktop client runs in this session (its process name;
/// nothing else of it is read, and it is never stopped from here).
pub fn desktop_client_running() -> bool {
    let Ok(dir) = std::fs::read_dir("/proc") else {
        return false;
    };
    dir.flatten()
        .filter(|e| {
            e.file_name()
                .to_string_lossy()
                .bytes()
                .all(|b| b.is_ascii_digit())
        })
        .any(|e| {
            std::fs::read_to_string(e.path().join("comm"))
                .is_ok_and(|c| matches!(c.trim(), "nextcloud" | ".nextcloud-wrap"))
        })
}

#[cfg(test)]
mod tests;
