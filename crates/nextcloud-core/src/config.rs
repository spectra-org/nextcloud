//! The Nextcloud config: nextcloud.toml's keys, or the `[nextcloud]` table
//! of Spectra's config.toml (`file` says which). Behaviour only: the folder
//! pairs and how often they sync. The login lives in the shared account
//! (`<state>/spectra/accounts.json` and the keyring); the config may only
//! declare it (`[account]`: server, user, `password_file`).

pub mod file;

use std::path::{Path, PathBuf};

use anyhow::bail;
use serde::{Deserialize, Serialize};
use spectra_accounts::Declared;

pub use file::{Source, load, source};

use crate::paths::expand;

/// The shared account's kind in `accounts.json`.
pub const KIND: &str = "nextcloud";
/// What a config-declared account is managed by (its lock's words).
pub const MANAGED_BY: &str = "nextcloud.toml";

/// `[account]`: the shared Nextcloud account, declared by the config (106's
/// managed accounts: locked in the app). Without it the account is signed in
/// from the app's window (Login Flow v2).
#[derive(Deserialize, Serialize, Debug, Clone, PartialEq, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Account {
    /// The shared account's name (other apps refer to it by it).
    #[serde(default = "default_name")]
    pub name: String,
    /// The server's address, `https://cloud.example.org`.
    pub server: String,
    /// The login name.
    pub user: String,
    /// A file holding the app password (sops-nix, agenix); without it the
    /// password is signed in once in the app and kept in the keyring.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub password_file: Option<String>,
}

fn default_name() -> String {
    KIND.into()
}

/// The window's title bar and buttons.
#[derive(
    Deserialize, Serialize, schemars::JsonSchema, Debug, Clone, Copy, PartialEq, Eq, Default,
)]
#[serde(rename_all = "snake_case")]
pub enum Decorations {
    /// The window's own minimize, maximize and close in its header on a
    /// floating desktop (KDE, GNOME) and nothing on a tiling one
    /// (Hyprland, sway, niri, river).
    #[default]
    Auto,
    /// Always the window's own buttons (no desktop title bar).
    App,
    /// The desktop's title bar.
    System,
    /// Neither (the header still moves the window, the edges resize).
    None,
}

impl Decorations {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Auto => "auto",
            Self::App => "app",
            Self::System => "system",
            Self::None => "none",
        }
    }
}

/// `[window]`: the Nextcloud window.
#[derive(Deserialize, Serialize, Debug, Clone, PartialEq, schemars::JsonSchema, Default)]
#[serde(default, deny_unknown_fields)]
pub struct Window {
    /// The window's title bar and buttons (`auto`: its own buttons on a
    /// floating desktop, none on a tiling one).
    pub decorations: Decorations,
}

/// `[[sync.folders]]`: one folder pair.
#[derive(Deserialize, Serialize, Debug, Clone, PartialEq, schemars::JsonSchema, Default)]
#[serde(default, deny_unknown_fields)]
pub struct Folder {
    /// The local folder (`~/Documents`).
    pub local: String,
    /// The folder on the server (`/Documents`).
    pub remote: String,
    /// Server folders not synced (selective sync), as server paths
    /// (`/Photos/Raw`) or relative to `remote` (`Raw`).
    pub skip: Vec<String>,
    /// Not synced until resumed (`spectra-nextcloud resume`).
    pub paused: bool,
}

/// `[sync]`: folder sync with nextcloudcmd.
#[derive(Deserialize, Serialize, Debug, Clone, PartialEq, schemars::JsonSchema)]
#[serde(default, deny_unknown_fields)]
pub struct Sync {
    /// Sync the folders (off: only the account and the calls Files uses).
    pub enable: bool,
    /// A run per folder this often even without changes (server changes when
    /// the server has no notify_push).
    #[schemars(range(min = 30, max = 86400))]
    pub poll_secs: u64,
    /// Local changes settle this long before a run.
    #[schemars(range(min = 0, max = 600))]
    pub debounce_secs: u64,
    /// Sync hidden files (dotfiles; nextcloudcmd `-h`).
    pub hidden: bool,
    /// Never synced, either way (Nextcloud's exclude syntax): a name or glob
    /// anywhere (`*.tmp`, `.~lock.*`); with a `/`, a path from the folder's
    /// root (`Build/`, `cache/*.bin`); a trailing `/` matches folders only.
    pub exclude: Vec<String>,
    pub folders: Vec<Folder>,
}

impl Default for Sync {
    fn default() -> Self {
        Self {
            enable: true,
            poll_secs: 300,
            debounce_secs: 3,
            hidden: false,
            exclude: Vec::new(),
            folders: Vec::new(),
        }
    }
}

#[derive(Deserialize, Serialize, Debug, Clone, PartialEq, schemars::JsonSchema, Default)]
#[serde(default, deny_unknown_fields)]
pub struct Config {
    /// Use the Nextcloud app (on where it is installed unless set).
    pub enable: bool,
    /// Whether `enable` was in the file (read, never written).
    #[serde(skip)]
    #[schemars(skip)]
    pub enable_set: bool,
    pub account: Option<Account>,
    pub sync: Sync,
    pub window: Window,
}

impl Config {
    pub fn validate(&self) -> anyhow::Result<()> {
        if !(30..=86400).contains(&self.sync.poll_secs) {
            bail!("nextcloud: sync.poll_secs must be 30-86400");
        }
        if self.sync.debounce_secs > 600 {
            bail!("nextcloud: sync.debounce_secs must be 0-600");
        }
        if let Some(a) = &self.account {
            if a.server.trim().is_empty() || a.user.trim().is_empty() {
                bail!("nextcloud: account needs server and user");
            }
            if a.name.trim().is_empty() {
                bail!("nextcloud: account.name must not be empty");
            }
        }
        let home = Path::new("/home");
        let mut locals = Vec::new();
        for f in &self.sync.folders {
            check_folder(&f.local, &f.remote)?;
            locals.push(expand(&f.local, home));
        }
        if let Some((a, b)) = overlap(&locals) {
            bail!(
                "nextcloud: sync.folders {} and {} overlap (one inside the other)",
                a.display(),
                b.display()
            );
        }
        Ok(())
    }

    /// The account the config declares, as the accounts kit takes it.
    pub fn declared(&self) -> Vec<Declared> {
        self.account
            .iter()
            .filter_map(|a| Declared::from_entry(a, KIND))
            .collect()
    }
}

/// A pair's paths: `local` absolute or under `~`, `remote` from `/`.
pub fn check_folder(local: &str, remote: &str) -> anyhow::Result<()> {
    let l = local.trim();
    if l.is_empty() || !(l.starts_with('/') || l == "~" || l.starts_with("~/")) {
        bail!("nextcloud: a folder's local must be absolute or start with ~/ ({local:?})");
    }
    if !remote.trim().starts_with('/') {
        bail!("nextcloud: a folder's remote must start with / ({remote:?})");
    }
    if l == "/" || l == "~" {
        bail!("nextcloud: a folder's local can't be / or your home");
    }
    Ok(())
}

/// Two paths where one is inside the other (or the same), if any.
pub fn overlap(paths: &[PathBuf]) -> Option<(PathBuf, PathBuf)> {
    for (i, a) in paths.iter().enumerate() {
        for b in &paths[i + 1..] {
            if a.starts_with(b) || b.starts_with(a) {
                return Some((a.clone(), b.clone()));
            }
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    const MOCKUP: &str = r#"
[sync]
enable = true
poll_secs = 300
debounce_secs = 3
hidden = true
exclude = ["*.tmp", ".~lock.*"]

[[sync.folders]]
local = "~/Documents"
remote = "/Documents"

[[sync.folders]]
local = "~/Pictures"
remote = "/Photos"
skip = ["/Photos/Raw"]

[[sync.folders]]
local = "~/Videos"
remote = "/Videos"
paused = true
"#;

    #[test]
    fn the_mockups_config_reads() {
        let c = file::parse_nextcloud_toml(MOCKUP).unwrap();
        assert!(c.enable && c.enable_set && c.sync.enable && c.sync.hidden);
        assert_eq!(c.sync.folders.len(), 3);
        assert_eq!(c.sync.folders[1].skip, vec!["/Photos/Raw".to_string()]);
        assert!(c.sync.folders[2].paused);
        assert!(c.account.is_none() && c.declared().is_empty());
    }

    #[test]
    fn the_window_decorations_default_to_auto() {
        assert_eq!(
            file::parse_nextcloud_toml("").unwrap().window.decorations,
            Decorations::Auto
        );
        let c = file::parse_nextcloud_toml("[window]\ndecorations = \"system\"\n").unwrap();
        assert_eq!(c.window.decorations, Decorations::System);
        assert!(file::parse_nextcloud_toml("[window]\ndecorations = \"both\"\n").is_err());
    }

    #[test]
    fn defaults_and_the_spectra_table() {
        let c = file::parse_spectra_toml("[nextcloud.sync]\npoll_secs = 60\n").unwrap();
        assert!(!c.enable && c.sync.enable);
        assert_eq!((c.sync.poll_secs, c.sync.debounce_secs), (60, 3));
        assert!(!c.sync.hidden);
    }

    #[test]
    fn a_declared_account_goes_to_the_kit_locked() {
        let c = file::parse_nextcloud_toml(
            "[account]\nserver = \"https://cloud.example.org\"\nuser = \"alice\"\npassword_file = \"/run/secrets/nc\"\n",
        )
        .unwrap();
        let d = c.declared();
        assert_eq!(d.len(), 1);
        assert_eq!(
            (d[0].name.as_str(), d[0].kind.as_str()),
            ("nextcloud", KIND)
        );
        let mut f = spectra_accounts::SharedFile::default();
        assert!(f.declare(&d, MANAGED_BY));
        let a = f.first(KIND).unwrap();
        assert_eq!(a.url, "https://cloud.example.org");
        assert_eq!(a.user, "alice");
        assert_eq!(
            a.password_file.as_deref(),
            Some(Path::new("/run/secrets/nc"))
        );
        assert!(a.managed() && a.is_locked("url") && a.is_locked("user"));
    }

    #[test]
    fn bad_values_are_refused() {
        for (t, want) in [
            ("[sync]\npoll_secs = 5\n", "30-86400"),
            (
                "[[sync.folders]]\nlocal = \"Documents\"\nremote = \"/D\"\n",
                "absolute",
            ),
            (
                "[[sync.folders]]\nlocal = \"~/D\"\nremote = \"D\"\n",
                "start with /",
            ),
            (
                "[[sync.folders]]\nlocal = \"~/D\"\nremote = \"/D\"\n[[sync.folders]]\nlocal = \"~/D/x\"\nremote = \"/E\"\n",
                "overlap",
            ),
            (
                "[account]\nserver = \"\"\nuser = \"a\"\n",
                "server and user",
            ),
            ("nope = 1\n", "nextcloud: "),
        ] {
            let e = format!("{:#}", file::parse_nextcloud_toml(t).unwrap_err());
            assert!(e.contains(want), "{t}: {e}");
        }
    }
}
