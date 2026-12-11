//! A client's commands: the folder pairs (sync now, pause, add, remove),
//! the account, and the server calls (`calls`). Each answers with `done` or
//! its own reply, carrying the command's `seq`.

use spectra_nextcloud_core::protocol::{ClientMsg, LOG_LINES, ServerMsg};

use super::{Hub, calls};
use crate::account;
use crate::engine;
use crate::store;

fn done(seq: u64, r: Result<(), String>) -> Vec<ServerMsg> {
    vec![ServerMsg::done(seq, r)]
}

/// The pair ids a command names (`None`: all of them).
fn ids(hub: &Hub, folder: &Option<String>) -> Result<Vec<String>, String> {
    let all: Vec<String> = hub
        .engine
        .folders
        .borrow()
        .iter()
        .map(|f| f.id.clone())
        .collect();
    match folder {
        None => Ok(all),
        Some(f) if all.contains(f) => Ok(vec![f.clone()]),
        Some(_) => Err("no_folder".into()),
    }
}

fn pause(hub: &Hub, folder: &Option<String>, paused: bool) -> Result<(), String> {
    let ids = ids(hub, folder)?;
    store::edit(&hub.dirs.state, |s| {
        for id in ids {
            s.paused.insert(id, paused);
        }
    })
    .map_err(|_| "store")?;
    hub.reload();
    Ok(())
}

/// "Skip this file" / "Un-skip": `path` relative to the pair, inside it.
fn skip(hub: &Hub, folder: &str, path: &str, on: bool) -> Result<(), String> {
    ids(hub, &Some(folder.to_string()))?;
    let rel = path.trim_matches('/');
    if rel.is_empty()
        || rel
            .split('/')
            .any(|c| c == ".." || c == "." || c.is_empty())
    {
        return Err("bad_path".into());
    }
    store::skip_file(&hub.dirs.state, folder, rel, on).map_err(|_| "store")?;
    hub.reload();
    Ok(())
}

/// A run log's last lines (none before the first run).
fn last_lines(path: &std::path::Path) -> Vec<String> {
    let text = std::fs::read_to_string(path).unwrap_or_default();
    let lines: Vec<&str> = text.lines().collect();
    let from = lines.len().saturating_sub(LOG_LINES);
    lines[from..].iter().map(|l| l.to_string()).collect()
}

pub async fn run(hub: &Hub, m: ClientMsg) -> Vec<ServerMsg> {
    let seq = m.seq();
    match m {
        ClientMsg::SyncNow { folder, .. } => {
            let r = ids(hub, &folder).map(|_| hub.engine.send(engine::Msg::SyncNow(folder)));
            done(seq, r)
        }
        ClientMsg::Pause { folder, .. } => done(seq, pause(hub, &folder, true)),
        ClientMsg::Resume { folder, .. } => done(seq, pause(hub, &folder, false)),
        ClientMsg::AddFolder { remote, local, .. } => {
            let r = store::add_folder(
                &hub.config(),
                &hub.dirs.state,
                &hub.dirs.home,
                &remote,
                local.as_deref(),
            )
            .map(|_| hub.reload())
            .map_err(String::from);
            done(seq, r)
        }
        ClientMsg::RemoveFolder { folder, .. } => {
            let r = store::remove_folder(&hub.dirs.state, &hub.dirs.home, &folder)
                .map(|_| hub.reload())
                .map_err(String::from);
            done(seq, r)
        }
        ClientMsg::SkipFile { folder, path, .. } => done(seq, skip(hub, &folder, &path, true)),
        ClientMsg::UnskipFile { folder, path, .. } => done(seq, skip(hub, &folder, &path, false)),
        ClientMsg::SkipFolder { folder, path, .. } => {
            done(seq, super::skip::set(hub, &folder, &path, true))
        }
        ClientMsg::UnskipFolder { folder, path, .. } => {
            done(seq, super::skip::set(hub, &folder, &path, false))
        }
        ClientMsg::SkipPreview { folder, path, .. } => {
            match super::skip::preview(hub, seq, folder, path).await {
                Ok(m) => vec![m],
                Err(e) => done(seq, Err(e)),
            }
        }
        ClientMsg::Log { folder, .. } => match ids(hub, &Some(folder.clone())) {
            Ok(_) => vec![ServerMsg::Log {
                seq,
                lines: last_lines(&engine::log_path(&hub.dirs.state, &folder)),
                folder,
            }],
            Err(e) => done(seq, Err(e)),
        },
        ClientMsg::AccountAdd { form, .. } => {
            let r = hub
                .account
                .ask(|done| account::Msg::Add {
                    url: form.url,
                    share: form.share,
                    done,
                })
                .await;
            done(seq, r)
        }
        ClientMsg::AccountLogin { .. } => done(
            seq,
            hub.account.ask(|done| account::Msg::Again { done }).await,
        ),
        ClientMsg::AccountCancel { .. } => {
            hub.account.send(account::Msg::Cancel);
            done(seq, Ok(()))
        }
        ClientMsg::AccountLogout { .. } => done(
            seq,
            hub.account.ask(|done| account::Msg::Logout { done }).await,
        ),
        ClientMsg::BrowseUrl { .. } => match hub.nc() {
            Ok(nc) => vec![ServerMsg::Link {
                seq,
                url: crate::nc::browse_url(&nc.base, &nc.auth.user),
            }],
            Err(e) => done(seq, Err(e)),
        },
        ClientMsg::ResolveConflict { path, keep, .. } => {
            let r = calls::resolve(hub, &path, keep);
            done(seq, r)
        }
        other => calls::run(hub, other)
            .await
            .unwrap_or_else(|e| done(seq, Err(e))),
    }
}
