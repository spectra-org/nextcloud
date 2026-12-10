//! `spectra-nextcloud app` (103): the window is its own Quickshell process,
//! `qs -p <app dir>/nextcloud-app.qml` (shell in the repo,
//! share/spectra-nextcloud/shell in the package), asked over IPC target
//! `nextcloudapp` or started detached (the kit's spectra-qsapp). The app
//! gets `SPECTRA_NEXTCLOUD` (this binary) to start the service when none
//! answers. `--page folders|accounts` opens it on that page: a started
//! window reads it from `SPECTRA_NEXTCLOUD_PAGE`, a running one is asked.

use std::process::{Command, Stdio};

use anyhow::{Context, bail};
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

/// The page a started window opens on (NextcloudApp reads it).
pub const PAGE_ENV: &str = "SPECTRA_NEXTCLOUD_PAGE";
const PAGES: [&str; 2] = ["folders", "accounts"];

/// `--page <name>` taken out of the words after `app`; the rest for
/// spectra-qsapp.
pub fn page_arg(words: &[String]) -> anyhow::Result<(Option<String>, Vec<String>)> {
    let mut page = None;
    let mut rest = Vec::new();
    let mut it = words.iter();
    while let Some(w) = it.next() {
        let value = match w.strip_prefix("--page") {
            Some("") => it
                .next()
                .context("--page needs a value (folders, accounts)")?,
            Some(v) if v.starts_with('=') => &v[1..],
            _ => {
                rest.push(w.clone());
                continue;
            }
        };
        if !PAGES.contains(&value) {
            bail!("app: no page {value} (folders, accounts)");
        }
        page = Some(value.to_string());
    }
    Ok((page, rest))
}

/// Runs `app …`; the window's output goes to `nextcloud/app.log` in the state dir.
pub fn run(words: &[String]) -> anyhow::Result<()> {
    let (page, rest) = page_arg(words)?;
    let args = spectra_qsapp::Args::parse(rest)?;
    let log = paths::state_dir(&paths::env)
        .context("HOME is unset; set XDG_STATE_HOME")?
        .join("app.log");
    let Some(page) = page.filter(|_| args.verb == spectra_qsapp::Verb::Open) else {
        return spectra_qsapp::command(&SPEC, args, &log);
    };
    // SAFETY: the CLI's `app` runs on the main thread before any other
    // thread starts; the started window inherits it.
    unsafe { std::env::set_var(PAGE_ENV, &page) };
    let dir = args.shell_dir.clone().unwrap_or_else(|| SPEC.default_dir());
    let entry = SPEC.entry(&dir);
    let entry = std::fs::canonicalize(&entry).unwrap_or(entry);
    let qs = spectra_qsapp::qs::qs_for(args.qs.clone(), &entry);
    spectra_qsapp::command(&SPEC, args, &log)?;
    // A window that was running opened on its last page: ask it for this
    // one (fails quietly for one just started; it read the env).
    let _ = Command::new(&qs)
        .arg("ipc")
        .arg("-p")
        .arg(&entry)
        .args(["call", SPEC.target, "page", &page])
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status();
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn words(s: &str) -> Vec<String> {
        s.split_whitespace().map(String::from).collect()
    }

    #[test]
    fn the_page_is_taken_out() {
        assert_eq!(
            page_arg(&words("open --page folders")).unwrap(),
            (Some("folders".into()), words("open"))
        );
        assert_eq!(
            page_arg(&words("--page=accounts --qs /x")).unwrap(),
            (Some("accounts".into()), words("--qs /x"))
        );
        assert_eq!(page_arg(&words("toggle")).unwrap(), (None, words("toggle")));
        assert!(page_arg(&words("open --page")).is_err());
        assert!(page_arg(&words("open --page settings")).is_err());
    }
}
