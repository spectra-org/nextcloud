//! `spectra-nextcloud app` (103): the window is its own Quickshell process,
//! `qs -p <app dir>/nextcloud-app.qml` (shell in the repo,
//! share/spectra-nextcloud/shell in the package), asked over IPC target
//! `nextcloudapp` or started detached (the kit's spectra-qsapp). The app
//! gets `SPECTRA_NEXTCLOUD` (this binary) to start the service when none
//! answers.

use anyhow::Context;
use spectra_nextcloud_core::paths;

pub const SPEC: spectra_qsapp::Spec = spectra_qsapp::Spec {
    name: "nextcloud app",
    entry: "nextcloud-app.qml",
    target: "nextcloudapp",
    shell_id: "spectra-nextcloud",
    shell_dir_env: "SPECTRA_NEXTCLOUD_SHELL_DIR",
    beside: &["../share/spectra-nextcloud/shell", "../../shell"],
    fallback: "shell",
    service_env: "SPECTRA_NEXTCLOUD",
};

/// Runs `app …`; the window's output goes to `nextcloud/app.log` in the state dir.
pub fn run(args: spectra_qsapp::Args) -> anyhow::Result<()> {
    let log = paths::state_dir(&paths::env)
        .context("HOME is unset; set XDG_STATE_HOME")?
        .join("app.log");
    spectra_qsapp::command(&SPEC, args, &log)
}
