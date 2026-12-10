//! Starting the service (see `spectra_servicekit::launch`).

use std::path::{Path, PathBuf};

use crate::paths::{APP, Env};

pub use spectra_servicekit::launch::{
    Ask, Build, Diff, Once, compare, managed, own_dir, spawn_detached, why,
};

/// The systemd user unit the home-manager module makes for the service.
pub const UNIT: &str = APP.unit;

/// The service binary: `SPECTRA_NEXTCLOUD`, else `spectra-nextcloud` in `beside`
/// when it is there, else `spectra-nextcloud` on PATH.
pub fn service_binary(env: Env, beside: Option<&Path>) -> PathBuf {
    APP.service_binary(env, beside)
}

/// The systemctl arguments when a unit owns the service, else `None`.
pub fn systemctl_args(env: Env, args: &[&str]) -> Option<Vec<&'static str>> {
    APP.systemctl_args(env, args)
}

/// Starts the service (`bin args…`): through systemd when a unit owns it,
/// else detached with output appended to `log`.
pub fn start_service(env: Env, bin: &Path, args: &[&str], log: &Path) -> std::io::Result<()> {
    APP.start_service(env, bin, args, log)
}
