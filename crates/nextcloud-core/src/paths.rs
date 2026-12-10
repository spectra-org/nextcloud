//! Where the nextcloud app keeps things (see `spectra_servicekit::paths`).

use std::path::{Path, PathBuf};

use spectra_servicekit::App;
pub use spectra_servicekit::env::{Env, env};
pub use spectra_servicekit::paths::{config_dir, spectra_config};

pub const APP: App = App {
    name: "nextcloud",
    bin: "spectra-nextcloud",
    bin_env: "SPECTRA_NEXTCLOUD",
    config_env: "SPECTRA_NEXTCLOUD_CONFIG",
    unit: "spectra-nextcloud.service",
};

/// The service's socket; `None` without `XDG_RUNTIME_DIR` (and no `SPECTRA_SOCKET`).
pub fn socket(env: Env) -> Option<PathBuf> {
    APP.socket(env)
}

/// `$XDG_STATE_HOME/spectra/nextcloud` (or `~/.local/state/…`).
pub fn state_dir(env: Env) -> Option<PathBuf> {
    APP.state_dir(env)
}

/// The shared accounts file, `<state>/spectra/accounts.json` (beside the
/// app's state dir).
pub fn shared_file(env: Env) -> Option<PathBuf> {
    state_dir(env).map(|d| spectra_accounts::shared::beside(&d))
}

fn var(env: Env, k: &str) -> Option<PathBuf> {
    env(k).filter(|v| !v.is_empty()).map(PathBuf::from)
}

/// `$HOME`.
pub fn home(env: Env) -> Option<PathBuf> {
    var(env, "HOME")
}

/// `$XDG_CACHE_HOME/spectra/nextcloud` (or `~/.cache/…`): copies of old
/// versions opened from the server.
pub fn cache_dir(env: Env) -> Option<PathBuf> {
    let base = var(env, "XDG_CACHE_HOME").or_else(|| home(env).map(|h| h.join(".cache")))?;
    Some(base.join("spectra").join("nextcloud"))
}

/// `~` and `~/…` against `home`; anything else as it is.
pub fn expand(path: &str, home: &Path) -> PathBuf {
    let p = path.trim();
    if p == "~" {
        return home.to_path_buf();
    }
    match p.strip_prefix("~/") {
        Some(rest) => home.join(rest),
        None => PathBuf::from(p),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::ffi::OsString;

    #[test]
    fn names() {
        let e = |k: &str| -> Option<OsString> {
            match k {
                "SPECTRA_SOCKET" => Some("/tmp/x/s".into()),
                "HOME" => Some("/h".into()),
                _ => None,
            }
        };
        assert_eq!(socket(&e), Some("/tmp/x/s-nextcloud".into()));
        assert_eq!(
            state_dir(&e),
            Some("/h/.local/state/spectra/nextcloud".into())
        );
        assert_eq!(
            shared_file(&e),
            Some("/h/.local/state/spectra/accounts.json".into())
        );
        assert_eq!(cache_dir(&e), Some("/h/.cache/spectra/nextcloud".into()));
        let h = Path::new("/h");
        assert_eq!(expand("~/Documents", h), PathBuf::from("/h/Documents"));
        assert_eq!(expand("~", h), PathBuf::from("/h"));
        assert_eq!(expand("/data/x", h), PathBuf::from("/data/x"));
    }
}
