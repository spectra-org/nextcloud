//! The CLI's words for the state.

use spectra_nextcloud_core::model::{FolderState, NextcloudState, PairState};

fn word(s: PairState) -> &'static str {
    match s {
        PairState::Idle => "synced",
        PairState::Paused => "paused",
        PairState::Pending => "changes waiting",
        PairState::Syncing => "syncing",
        PairState::Conflict => "conflicts",
        PairState::Error => "error",
        PairState::Signin => "sign in needed",
    }
}

fn folder(f: &FolderState) -> String {
    let mut s = format!(
        "{}  {} <-> {}  {}",
        f.name,
        f.local,
        f.remote,
        word(f.state)
    );
    if let Some(p) = &f.progress {
        s += &format!(" ({} files)", p.files_done);
    }
    if !f.conflicts.is_empty() {
        s += &format!(", {} conflict(s)", f.conflicts.len());
    }
    if f.pending > 0 {
        s += &format!(", {} changed here", f.pending);
    }
    if f.source == "app" {
        s += ", added here";
    }
    // A failed folder: why, what to do, and where the details are.
    if let Some(kind) = &f.error {
        let reason = f
            .reason
            .clone()
            .unwrap_or_else(|| crate::engine::log::fail::reason_of(kind, &f.local));
        s += &format!("\n    {reason} [{kind}]");
        if let Some(h) = &f.hint {
            s += &format!("\n    The server's admin can repair it: {h}");
        }
        if let Some(file) = &f.file {
            s += &format!(
                "\n    spectra-nextcloud skip {} '{file}' leaves it out here",
                f.name
            );
        }
        s += &format!("\n    spectra-nextcloud log {} shows the last run", f.name);
    }
    if let Some(w) = &f.warning {
        s += &format!("\n    warning: {} [{}]", w.reason, w.kind);
    }
    for d in &f.skipped_folders {
        s += &if d.source == "config" {
            format!("\n    not synced: {}/ (skip in nextcloud.toml)", d.path)
        } else {
            format!(
                "\n    not synced: {}/ (spectra-nextcloud unskip {} '{}')",
                d.path, f.name, d.path
            )
        };
    }
    for file in &f.skipped {
        s += &format!(
            "\n    skipped here: {file} (spectra-nextcloud unskip {} '{file}')",
            f.name
        );
    }
    s
}

pub fn status_text(s: &NextcloudState) -> String {
    let mut out = String::new();
    match &s.account {
        Some(a) => {
            out += &format!(
                "Account: {} on {} ({}{})\n",
                a.user,
                a.view.host,
                match a.view.login.as_str() {
                    "ok" => "signed in",
                    "expired" => "sign in again",
                    _ => "sign in needed",
                },
                if a.push { ", push" } else { "" }
            );
        }
        None => out += "Account: none (spectra-nextcloud login <server>)\n",
    }
    out += &format!("Sync: {}\n", if s.enabled { word(s.state) } else { "off" });
    out += &folders_text(s);
    out
}

pub fn folders_text(s: &NextcloudState) -> String {
    if s.folders.is_empty() {
        return "No folder pairs ([[sync.folders]] in nextcloud.toml).\n".into();
    }
    s.folders.iter().map(|f| folder(f) + "\n").collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use spectra_nextcloud_core::model::SkippedFolder;

    #[test]
    fn a_failed_folder_says_why_and_what_to_do() {
        let s = NextcloudState {
            folders: vec![FolderState {
                name: "Documents".into(),
                local: "~/Documents".into(),
                remote: "/Documents".into(),
                state: PairState::Error,
                error: Some("server_file_broken".into()),
                reason: Some(
                    "The server can't deliver one file: a.vx2 (it may be missing on the server)"
                        .into(),
                ),
                file: Some("games/a.vx2".into()),
                hint: Some("occ files:scan alice --path=\"alice/files/Documents/games\"".into()),
                skipped: vec!["old/b.vx2".into()],
                skipped_folders: vec![
                    SkippedFolder {
                        path: "Raw".into(),
                        source: "config".into(),
                    },
                    SkippedFolder {
                        path: "2025/Family".into(),
                        source: "app".into(),
                    },
                ],
                conflicts: vec!["newconf (conflicted copy 2026-12-11 080210).cfg".into()],
                ..Default::default()
            }],
            ..Default::default()
        };
        let t = folders_text(&s);
        assert_eq!(
            t,
            "Documents  ~/Documents <-> /Documents  error, 1 conflict(s)\n    \
             The server can't deliver one file: a.vx2 (it may be missing on the server) [server_file_broken]\n    \
             The server's admin can repair it: occ files:scan alice --path=\"alice/files/Documents/games\"\n    \
             spectra-nextcloud skip Documents 'games/a.vx2' leaves it out here\n    \
             spectra-nextcloud log Documents shows the last run\n    \
             not synced: Raw/ (skip in nextcloud.toml)\n    \
             not synced: 2025/Family/ (spectra-nextcloud unskip Documents '2025/Family')\n    \
             skipped here: old/b.vx2 (spectra-nextcloud unskip Documents 'old/b.vx2')\n"
        );
        // An older service without a reason: the kind's words.
        let mut old = s.clone();
        old.folders[0].reason = None;
        old.folders[0].error = Some("other_client".into());
        assert!(folders_text(&old).contains("Quit the Nextcloud desktop client"));
    }
}
