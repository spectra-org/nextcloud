//! The state the service pushes (`state`), the per-path states Files asks
//! for (`paths`), and the answers of the server calls (shares, versions,
//! activity). Field names are the wire's (snake_case); docs/protocol.md
//! shows them as JSON.

use serde::{Deserialize, Serialize};
use spectra_accounts::wire::{AccountView, SignInView};

/// A folder pair's state, and the whole sync's (the worst of them, for the
/// bar). Worst first: `signin`, `error`, `conflict`, `syncing`, `pending`,
/// `paused`, `idle`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PairState {
    #[default]
    Idle,
    Paused,
    Pending,
    Syncing,
    Conflict,
    Error,
    /// No account, or the server refused the app password.
    Signin,
}

/// A file's or folder's state inside a folder pair. A folder takes the worst
/// inside it: `conflict`, `error`, `syncing`, `pending`, `synced`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PathState {
    /// No change seen here since the last good run (not "matches the
    /// server": a server change shows only as the pair's `pending`).
    #[default]
    Synced,
    /// Changed here since the last good run.
    Pending,
    /// Changed here, and a run is going.
    Syncing,
    /// The last run named it in an error.
    Error,
    /// A conflict copy, or the file one conflicts with.
    Conflict,
}

/// Why a running sync is slow, and what to do (`FolderState::warning`).
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Warning {
    /// `other_client`.
    pub kind: String,
    /// In plain words.
    pub reason: String,
}

/// A run's progress, from nextcloudcmd's log as a best effort: `None` when
/// the log said nothing usable (show "Syncing…").
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Progress {
    /// Files done in this run.
    pub files_done: u32,
    /// Files this run will do, when the log said.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub files_total: Option<u32>,
}

/// A subfolder of a pair that doesn't sync.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct SkippedFolder {
    /// Relative to the pair (`2025/Family`).
    pub path: String,
    /// `config` (nextcloud.toml's `skip`) or `app` (skipped here).
    pub source: String,
}

/// One folder pair.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct FolderState {
    /// The local folder, absolute: the pair's id in every command.
    pub id: String,
    /// The local folder's own name (`Documents`).
    pub name: String,
    /// As configured (`~/Documents`).
    pub local: String,
    /// The folder on the server (`/Documents`).
    pub remote: String,
    /// `config` (nextcloud.toml) or `app` ("Sync this folder…", added here).
    pub source: String,
    pub state: PairState,
    pub paused: bool,
    /// The end of the last run that went well (Unix seconds).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub last_sync: Option<u64>,
    /// With `error`: a kind (`offline`, `signin`, `no_space`, `disk_full`,
    /// `other_client`, `server_file_broken`, `local_access`, `local_missing`,
    /// `server`, `tls`, `no_client`, `failed`).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
    /// With `error`: why, in plain words (for `failed` the last error line
    /// of the run's log).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub reason: Option<String>,
    /// With `server_file_broken`: the file, relative to the pair.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub file: Option<String>,
    /// With `server_file_broken`: how the server's admin repairs it
    /// (`occ files:scan …`).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub hint: Option<String>,
    /// Files skipped here (the server could not deliver them), relative to
    /// the pair; `unskip_file` brings one back.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub skipped: Vec<String>,
    /// Subfolders that don't sync ("Choose what to sync"), relative to the
    /// pair: the config's `skip` (`source` `config`, locked) and the ones
    /// skipped here (`app`; `unskip_folder` brings one back).
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub skipped_folders: Vec<SkippedFolder>,
    /// Failed runs in a row (0 after a good one).
    #[serde(skip_serializing_if = "is_zero")]
    pub failures: u32,
    /// While a run goes.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub progress: Option<Progress>,
    /// While a run goes and something slows it that the user can fix (a
    /// warning, not a failure): `other_client` when the sync journal is held
    /// or the desktop client runs.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub warning: Option<Warning>,
    /// Files changed here since the last good run.
    pub pending: u32,
    /// The server said something changed (notify_push or a poll): the whole
    /// pair is pending until the next run.
    pub remote_changed: bool,
    /// Conflict copies, relative to the pair (`Pictures/IMG (conflicted copy …).jpg`).
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub conflicts: Vec<String>,
    /// Files the last run's log named in an error, relative to the pair.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub errors: Vec<String>,
}

fn is_zero(n: &u32) -> bool {
    *n == 0
}

/// The shared Nextcloud account as the window and the bar show it: the
/// kit's account view, and what the server told.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct AccountInfo {
    #[serde(flatten)]
    pub view: AccountView,
    pub user: String,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub display_name: String,
    /// The other Spectra apps with an account that uses this one.
    pub used_by: Vec<String>,
    /// Whether this sign-in is the shared account (else the app's own).
    pub shared: bool,
    /// The server runs notify_push and the service listens to it.
    pub push: bool,
    /// The server has the activity app (else hide "Activity…").
    pub activity: bool,
    /// The server's version (`32.0.1`), once it answered.
    #[serde(skip_serializing_if = "String::is_empty")]
    pub version: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub quota_used: Option<u64>,
    /// `None`: unlimited or unknown.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub quota_total: Option<u64>,
}

/// Everything a client sees, pushed after `hello` and on every change.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct NextcloudState {
    /// The worst folder's state, `signin` without a usable account.
    pub state: PairState,
    /// `[sync] enable`.
    pub enabled: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub account: Option<AccountInfo>,
    /// The running sign-in (the kit's steps).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub signin: Option<SignInView>,
    pub folders: Vec<FolderState>,
    /// `[window] decorations` of the config: auto | app | system | none.
    pub decorations: String,
}

impl NextcloudState {
    /// The worst of the folders (none signed in: `signin`).
    pub fn overall(&self) -> PairState {
        let signed = self.account.as_ref().is_some_and(|a| a.view.login == "ok");
        if !signed {
            return PairState::Signin;
        }
        let active = self.folders.iter().filter(|f| !f.paused);
        match active.map(|f| f.state).max() {
            Some(s) => s,
            None if self.folders.is_empty() => PairState::Idle,
            None => PairState::Paused,
        }
    }
}

/// One entry of a listed folder that is not plainly synced.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct PathEntry {
    /// The entry's name in the folder.
    pub name: String,
    pub state: PathState,
    /// Shared from the server (a link or people); beside the state.
    pub shared: bool,
}

/// A share of a file (OCS share API), as Share options lists it.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Share {
    pub id: String,
    /// `link`, `user`, `group`, `email`, `federated` or `other`.
    pub kind: String,
    /// Who it is with (a user or group id; empty for a link).
    #[serde(skip_serializing_if = "String::is_empty")]
    pub with: String,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub with_name: String,
    /// A link's address.
    #[serde(skip_serializing_if = "String::is_empty")]
    pub url: String,
    /// Nextcloud's bits: 1 read, 2 update, 4 create, 8 delete, 16 share.
    pub permissions: u32,
    /// `YYYY-MM-DD`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub expires: Option<String>,
    /// A link with a password.
    pub password: bool,
}

impl Share {
    pub fn can_edit(&self) -> bool {
        self.permissions & 2 != 0
    }
}

/// One version the server keeps of a file.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Version {
    /// The id `restore` and `open` take (the server's, a timestamp).
    pub id: String,
    /// Unix seconds.
    pub mtime: u64,
    pub size: u64,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub author: String,
    /// The file as it is now.
    pub current: bool,
}

/// One activity on a file (the server's activity app).
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Activity {
    pub id: i64,
    /// `file_changed`, `shared`, …
    pub kind: String,
    /// The server's sentence ("You changed report.odt").
    pub subject: String,
    pub user: String,
    /// ISO 8601.
    pub time: String,
}

#[cfg(test)]
mod tests {
    use super::*;

    fn signed() -> Option<AccountInfo> {
        Some(AccountInfo {
            view: AccountView {
                login: "ok".into(),
                ..Default::default()
            },
            ..Default::default()
        })
    }

    #[test]
    fn the_worst_folder_wins() {
        let f = |state, paused| FolderState {
            state,
            paused,
            ..Default::default()
        };
        let mut s = NextcloudState {
            account: signed(),
            folders: vec![f(PairState::Idle, false), f(PairState::Syncing, false)],
            ..Default::default()
        };
        assert_eq!(s.overall(), PairState::Syncing);
        s.folders.push(f(PairState::Conflict, false));
        assert_eq!(s.overall(), PairState::Conflict);
        s.folders = vec![f(PairState::Paused, true)];
        assert_eq!(s.overall(), PairState::Paused);
        s.account = None;
        assert_eq!(s.overall(), PairState::Signin);
    }

    #[test]
    fn a_folder_takes_the_worst_path_state() {
        let worst = [PathState::Pending, PathState::Conflict, PathState::Syncing]
            .into_iter()
            .max();
        assert_eq!(worst, Some(PathState::Conflict));
        assert!(PathState::Error > PathState::Syncing);
    }
}
