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
    if let Some(e) = &f.error {
        s += &format!(" ({e})");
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
