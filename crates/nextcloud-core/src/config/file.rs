//! Which file the nextcloud config comes from: `SPECTRA_NEXTCLOUD_CONFIG`, else
//! `nextcloud.toml` beside Spectra's config, else its `[nextcloud]` table, else the
//! defaults (see `spectra_servicekit::config`).

use super::Config;
use crate::paths::{APP, Env};

pub use spectra_servicekit::config::Source;

impl spectra_servicekit::config::AppConfig for Config {
    fn set_enable_set(&mut self, set: bool) {
        self.enable_set = set;
    }

    fn validate(&self) -> anyhow::Result<()> {
        Config::validate(self)
    }
}

/// The source by the rules above (looks at the disk).
pub fn source(env: Env) -> Source {
    APP.config_source(env)
}

/// Reads and checks the config from `src`.
pub fn load(src: &Source) -> anyhow::Result<Config> {
    APP.load(src)
}

/// A nextcloud.toml's text.
pub fn parse_nextcloud_toml(text: &str) -> anyhow::Result<Config> {
    APP.parse_own(text)
}

/// Spectra's config.toml text: only its `[nextcloud]` table counts here.
pub fn parse_spectra_toml(text: &str) -> anyhow::Result<Config> {
    APP.parse_spectra(text)
}
