//! The service protocol: line JSON over the service's Unix socket
//! (`paths::socket`), every message an object with a `type`. See
//! docs/protocol.md.
//!
//! The service says `hello` (with `version`) and the `state` first, then the
//! state on every change. Every command carries a `seq` that its answer
//! brings back: `done` (`error` empty when it worked), or `link`, `shares`,
//! `versions`, `activity`, `file`. A path is a local one inside a folder
//! pair (`path`) or one on the server (`remote`, from `/`).

use serde::{Deserialize, Serialize};

use crate::model::{Activity, NextcloudState, PathEntry, Share, Version};

/// Bumped on any change a peer of another version could misread.
pub const VERSION: u32 = 1;

/// The lines a `log` answer carries at most.
pub const LOG_LINES: usize = 200;

/// A file or folder: `path` (local, inside a folder pair) or `remote`
/// (on the server, from the user's root).
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Target {
    #[serde(skip_serializing_if = "String::is_empty")]
    pub path: String,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub remote: String,
}

impl Target {
    pub fn local(p: impl Into<String>) -> Self {
        Self {
            path: p.into(),
            remote: String::new(),
        }
    }

    pub fn remote(p: impl Into<String>) -> Self {
        Self {
            path: String::new(),
            remote: p.into(),
        }
    }
}

/// What `share_options` does. Passwords stay out of `Debug`.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(tag = "do", rename_all = "snake_case")]
pub enum ShareAction {
    /// The file's shares.
    #[default]
    List,
    /// A new public link (read only).
    CreateLink {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        password: Option<String>,
        /// `YYYY-MM-DD`.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        expires: Option<String>,
    },
    /// A link's password or expiry; `""` removes it, absent leaves it.
    Update {
        id: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        password: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        expires: Option<String>,
    },
    /// Shares with a user of the server; `edit`: may change it.
    AddUser {
        user: String,
        #[serde(default)]
        edit: bool,
    },
    /// Removes a share (a link or a person).
    Remove { id: String },
}

impl std::fmt::Debug for ShareAction {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let pw = |p: &Option<String>| p.as_ref().map(|_| "<hidden>");
        match self {
            Self::List => f.write_str("List"),
            Self::CreateLink { password, expires } => f
                .debug_struct("CreateLink")
                .field("password", &pw(password))
                .field("expires", expires)
                .finish(),
            Self::Update {
                id,
                password,
                expires,
            } => f
                .debug_struct("Update")
                .field("id", id)
                .field("password", &pw(password))
                .field("expires", expires)
                .finish(),
            Self::AddUser { user, edit } => f
                .debug_struct("AddUser")
                .field("user", user)
                .field("edit", edit)
                .finish(),
            Self::Remove { id } => f.debug_struct("Remove").field("id", id).finish(),
        }
    }
}

/// What `versions` does.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "do", rename_all = "snake_case")]
pub enum VersionAction {
    #[default]
    List,
    /// Puts the version back on the server; the next run brings it here.
    Restore { id: String },
    /// Downloads a copy (answered `file`: its local path; the client opens it).
    Open { id: String },
}

/// Which side of a conflict stays.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Keep {
    /// The conflict copy (this computer's) replaces the file; the file goes
    /// to the trash.
    Mine,
    /// The file (the server's) stays; the conflict copy goes to the trash.
    Theirs,
    /// The conflict copy is renamed into a normal file and syncs.
    Both,
}

/// The sign-in form (`account_add`, `account_login`).
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct AccountForm {
    /// The server's address as typed.
    pub url: String,
    /// "Let my other apps use this account" (on by default): the sign-in
    /// becomes the shared account; off, it stays this app's own.
    #[serde(default = "yes")]
    pub share: bool,
}

fn yes() -> bool {
    true
}

/// Client → service.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum ClientMsg {
    /// Optional; `client` names it in the log ("files", "shell", "cli").
    Hello {
        #[serde(default)]
        client: String,
    },
    /// The state again (`state`).
    Status {
        #[serde(default)]
        seq: u64,
    },
    /// A run now: one pair (`folder`: its id) or all.
    SyncNow {
        #[serde(default)]
        seq: u64,
        #[serde(default)]
        folder: Option<String>,
    },
    Pause {
        #[serde(default)]
        seq: u64,
        #[serde(default)]
        folder: Option<String>,
    },
    Resume {
        #[serde(default)]
        seq: u64,
        #[serde(default)]
        folder: Option<String>,
    },
    /// The folders whose per-path states this client follows (replaces the
    /// ones before; `[]` stops). Answered with a `paths` per folder, then a
    /// `paths` whenever one changes.
    Paths {
        #[serde(default)]
        seq: u64,
        dirs: Vec<String>,
    },
    /// A public link (the existing one, else a new read-only one): `link`.
    ShareLink {
        #[serde(default)]
        seq: u64,
        #[serde(flatten)]
        target: Target,
    },
    /// The file's shares after `action`: `shares`.
    ShareOptions {
        #[serde(default)]
        seq: u64,
        #[serde(flatten)]
        target: Target,
        #[serde(default)]
        action: ShareAction,
    },
    /// `<server>/f/<fileid>` (Copy internal link, Open in browser): `link`.
    InternalLink {
        #[serde(default)]
        seq: u64,
        #[serde(flatten)]
        target: Target,
    },
    /// List (`versions`), restore (`done`) or open a copy (`file`).
    Versions {
        #[serde(default)]
        seq: u64,
        #[serde(flatten)]
        target: Target,
        #[serde(default)]
        action: VersionAction,
    },
    /// The file's activity: `activity` (`available` false without the
    /// server's activity app).
    Activity {
        #[serde(default)]
        seq: u64,
        #[serde(flatten)]
        target: Target,
    },
    /// `path`: the conflict copy or the file it conflicts with.
    ResolveConflict {
        #[serde(default)]
        seq: u64,
        path: String,
        keep: Keep,
    },
    /// "Sync this folder…": a pair kept in the app's state; `local`
    /// defaults to `~/Nextcloud/<name>`.
    AddFolder {
        #[serde(default)]
        seq: u64,
        remote: String,
        #[serde(default)]
        local: Option<String>,
    },
    /// Skips a file of a pair here (`path` relative to it; the server
    /// can't deliver it): it stays out of every run until `unskip_file`.
    SkipFile {
        #[serde(default)]
        seq: u64,
        folder: String,
        path: String,
    },
    UnskipFile {
        #[serde(default)]
        seq: u64,
        folder: String,
        path: String,
    },
    /// "Choose what to sync": a subfolder of a pair (`path` relative to
    /// its server folder, or a server path inside it) stops syncing. Its
    /// local files go to the home trash on the next run (files changed or
    /// new here stay in place, not synced); the server keeps it.
    SkipFolder {
        #[serde(default)]
        seq: u64,
        folder: String,
        path: String,
    },
    /// Syncs a folder skipped here again (downloaded on the next run); a
    /// config one: `in_config`.
    UnskipFolder {
        #[serde(default)]
        seq: u64,
        folder: String,
        path: String,
    },
    /// What skipping a folder would do here: `skip_preview`.
    SkipPreview {
        #[serde(default)]
        seq: u64,
        folder: String,
        path: String,
    },
    /// A folder pair's last run, as nextcloudcmd logged it (the window's
    /// "Show log", `spectra-nextcloud log`): `log`. Read here only, never
    /// sent anywhere else.
    Log {
        #[serde(default)]
        seq: u64,
        folder: String,
    },
    /// Removes a pair added here (a config one: `in_config`). The files stay.
    RemoveFolder {
        #[serde(default)]
        seq: u64,
        folder: String,
    },
    /// A server folder's folders, for picking one to sync (the window's
    /// "Add folder…"): `subfolders`. `remote` empty: the root.
    Subfolders {
        #[serde(default)]
        seq: u64,
        #[serde(default)]
        remote: String,
    },
    /// The account over WebDAV for Files' Places (NP1): `link`,
    /// `davs://user@host/remote.php/dav/files/user/`.
    BrowseUrl {
        #[serde(default)]
        seq: u64,
    },
    /// Sign in (Login Flow v2): the login page comes back as
    /// `state.signin.url` (step `browser`); the client opens it, the
    /// service never does.
    AccountAdd {
        #[serde(default)]
        seq: u64,
        form: AccountForm,
    },
    /// Sign the account in again (its server from the account).
    AccountLogin {
        #[serde(default)]
        seq: u64,
        #[serde(default)]
        account: String,
    },
    AccountCancel {
        #[serde(default)]
        seq: u64,
    },
    /// "Sign out everywhere": the app password revoked on the server and
    /// removed from the keyring; the account leaves accounts.json (a config
    /// one stays, signed out).
    AccountLogout {
        #[serde(default)]
        seq: u64,
        #[serde(default)]
        account: String,
    },
    /// Stops the service.
    Quit,
}

/// Service → client. Built, written and dropped at once: the size of `state`
/// costs nothing worth a box.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
#[allow(clippy::large_enum_variant)]
pub enum ServerMsg {
    Hello {
        version: u32,
        pid: u32,
        #[serde(default)]
        build: String,
    },
    /// The whole state: after `hello` and on every change.
    State {
        state: NextcloudState,
    },
    /// A followed folder's entries that are not plainly synced (the rest:
    /// `synced`). `folder`: the pair it is in (empty: in none, no states).
    Paths {
        dir: String,
        folder: String,
        entries: Vec<PathEntry>,
    },
    /// A command's end; `error` a kind, empty when it worked.
    Done {
        seq: u64,
        #[serde(default, skip_serializing_if = "String::is_empty")]
        error: String,
    },
    Link {
        seq: u64,
        url: String,
    },
    Shares {
        seq: u64,
        shares: Vec<Share>,
    },
    Versions {
        seq: u64,
        versions: Vec<Version>,
    },
    Activity {
        seq: u64,
        available: bool,
        items: Vec<Activity>,
    },
    /// The folders in `remote` (names, sorted without case) and each
    /// one's whole size on the server in bytes (`sizes[i]` is `names[i]`'s;
    /// empty from an older service).
    Subfolders {
        seq: u64,
        remote: String,
        names: Vec<String>,
        #[serde(default)]
        sizes: Vec<u64>,
    },
    /// A folder's local copy: its files and bytes, and how many of them
    /// changed or appeared here since the last good run (`only_here`: they
    /// stay in the folder when it is skipped).
    SkipPreview {
        seq: u64,
        folder: String,
        path: String,
        files: u32,
        bytes: u64,
        only_here: u32,
    },
    /// A folder pair's last run: its log's last lines (at most
    /// [`LOG_LINES`]; none when it has not run yet).
    Log {
        seq: u64,
        folder: String,
        lines: Vec<String>,
    },
    /// A local file the service made (a version's copy).
    File {
        seq: u64,
        path: String,
    },
    /// The service stops.
    Bye,
}

impl ServerMsg {
    pub fn done(seq: u64, r: Result<(), String>) -> Self {
        Self::Done {
            seq,
            error: r.err().unwrap_or_default(),
        }
    }
}

impl ClientMsg {
    /// The command's `seq` (0 for `hello` and `quit`).
    pub fn seq(&self) -> u64 {
        match self {
            Self::Hello { .. } | Self::Quit => 0,
            Self::Status { seq }
            | Self::SyncNow { seq, .. }
            | Self::Pause { seq, .. }
            | Self::Resume { seq, .. }
            | Self::Paths { seq, .. }
            | Self::ShareLink { seq, .. }
            | Self::ShareOptions { seq, .. }
            | Self::InternalLink { seq, .. }
            | Self::Versions { seq, .. }
            | Self::Activity { seq, .. }
            | Self::ResolveConflict { seq, .. }
            | Self::AddFolder { seq, .. }
            | Self::RemoveFolder { seq, .. }
            | Self::Log { seq, .. }
            | Self::SkipFile { seq, .. }
            | Self::UnskipFile { seq, .. }
            | Self::SkipFolder { seq, .. }
            | Self::UnskipFolder { seq, .. }
            | Self::SkipPreview { seq, .. }
            | Self::Subfolders { seq, .. }
            | Self::BrowseUrl { seq }
            | Self::AccountAdd { seq, .. }
            | Self::AccountLogin { seq, .. }
            | Self::AccountCancel { seq }
            | Self::AccountLogout { seq, .. } => *seq,
        }
    }
}

#[cfg(test)]
mod tests;
