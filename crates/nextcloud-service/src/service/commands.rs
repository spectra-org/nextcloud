//! A client's commands: the folder pairs (sync now, pause, add, remove),
//! the account, and the server calls (`calls`). Each answers with `done` or
//! its own reply, carrying the command's `seq`.

use spectra_nextcloud_core::protocol::{ClientMsg, ServerMsg};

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
