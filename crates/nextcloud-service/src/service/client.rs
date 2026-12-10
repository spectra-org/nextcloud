//! One connection: `hello` and the state, then the state on every change,
//! the `paths` of the folders it follows when they change, and the answers
//! to its commands (each command runs on its own task: a server call never
//! holds up the state).

use std::collections::BTreeMap;
use std::path::Path;
use std::sync::Arc;
use std::time::Duration;

use spectra_nextcloud_core::model::PathEntry;
use spectra_nextcloud_core::protocol::{ClientMsg, ServerMsg};
use spectra_rt::io::{AsyncBufReadExt, AsyncWriteExt, BufReader, NextLine};
use spectra_rt::net::{UnixListener, UnixStream};
use spectra_rt::sync::mpsc;
use spectra_servicekit::wire::line;

use super::{Hub, commands};
use crate::engine::files::Files;

/// Accepts clients until the task is aborted.
pub async fn accept(listener: UnixListener, hub: Arc<Hub>) {
    let mut conns = spectra_rt::JoinSet::new();
    loop {
        spectra_rt::select! {
            a = listener.accept() => match a {
                Ok((s, _)) => conns.spawn(client(s, hub.clone())),
                Err(_) => spectra_rt::time::sleep(Duration::from_millis(100)).await,
            },
            Some(_) = conns.join_next() => {}
        }
    }
}

/// A followed folder's `paths` message: its pair and entries.
pub fn paths_of(files: &[Files], dir: &str) -> ServerMsg {
    let found = files
        .iter()
        .find_map(|f| f.rel(Path::new(dir)).map(|rel| (f, rel)));
    let (folder, entries) = match found {
        Some((f, rel)) => (f.id.clone(), f.entries(&rel)),
        None => (String::new(), Vec::new()),
    };
    ServerMsg::Paths {
        dir: dir.to_string(),
        folder,
        entries,
    }
}

async fn client(s: UnixStream, hub: Arc<Hub>) {
    let mut w = s.clone();
    let mut lines = BufReader::new(s).lines();
    let mut state = hub.state.subscribe();
    let mut files = hub.engine.files.clone();
    let mut bye = hub.bye.subscribe();
    let (otx, mut orx) = mpsc::unbounded_channel::<ServerMsg>();
    // The folders followed and what they last showed.
    let mut dirs: BTreeMap<String, (String, Vec<PathEntry>)> = BTreeMap::new();
    if send(&mut w, &hub.hello).await.is_err() {
        return;
    }
    let first = ServerMsg::State {
        state: state.borrow_and_update().clone(),
    };
    if send(&mut w, &first).await.is_err() {
        return;
    }
    loop {
        let out: Vec<ServerMsg> = spectra_rt::select! {
            l = lines.next_line() => match l {
                Ok(Some(l)) => match serde_json::from_str::<ClientMsg>(&l) {
                    Ok(ClientMsg::Hello { client }) => {
                        if !client.is_empty() {
                            eprintln!("nextcloud: {client} connected");
                        }
                        Vec::new()
                    }
                    Ok(ClientMsg::Quit) => {
                        hub.stop.notify_one();
                        Vec::new()
                    }
                    Ok(ClientMsg::Status { .. }) => {
                        vec![ServerMsg::State { state: state.borrow().clone() }]
                    }
                    Ok(ClientMsg::Paths { seq, dirs: want }) => {
                        let f = files.borrow().clone();
                        dirs.clear();
                        let mut out = Vec::new();
                        for d in want {
                            let m = paths_of(&f, &d);
                            if let ServerMsg::Paths { folder, entries, .. } = &m {
                                dirs.insert(d.clone(), (folder.clone(), entries.clone()));
                            }
                            out.push(m);
                        }
                        out.push(ServerMsg::done(seq, Ok(())));
                        out
                    }
                    Ok(m) => {
                        let (hub, otx) = (hub.clone(), otx.clone());
                        spectra_rt::spawn(async move {
                            for r in commands::run(&hub, m).await {
                                let _ = otx.send(r);
                            }
                        });
                        Vec::new()
                    }
                    Err(e) => {
                        eprintln!("nextcloud: a client's line: {e}");
                        Vec::new()
                    }
                },
                _ => return,
            },
            m = orx.recv() => m.into_iter().collect(),
            c = state.changed() => match c {
                Ok(()) => vec![ServerMsg::State { state: state.borrow_and_update().clone() }],
                Err(_) => return,
            },
            c = files.changed() => match c {
                Ok(()) => {
                    let f = files.borrow_and_update().clone();
                    let mut out = Vec::new();
                    for (d, last) in dirs.iter_mut() {
                        let m = paths_of(&f, d);
                        if let ServerMsg::Paths { folder, entries, .. } = &m
                            && (folder, entries) != (&last.0, &last.1)
                        {
                            *last = (folder.clone(), entries.clone());
                            out.push(m);
                        }
                    }
                    out
                }
                Err(_) => return,
            },
            _ = bye.changed() => {
                let _ = send(&mut w, &ServerMsg::Bye).await;
                return;
            },
        };
        for m in out {
            if send(&mut w, &m).await.is_err() {
                return;
            }
        }
    }
}

async fn send(w: &mut UnixStream, m: &ServerMsg) -> std::io::Result<()> {
    w.write_all(line(m).as_bytes()).await
}
