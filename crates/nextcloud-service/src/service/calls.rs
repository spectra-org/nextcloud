//! The calls behind Files' Nextcloud menu: share link and options, the
//! internal link, versions, activity (one HTTP call each with the account's
//! app password; Files never holds it), a server folder's folders (the
//! window's "Add folder…"), and resolving a conflict here.

use std::path::{Path, PathBuf};

use spectra_nextcloud_core::conflict;
use spectra_nextcloud_core::protocol::{
    ClientMsg, Keep, ServerMsg, ShareAction, Target, VersionAction,
};

use super::Hub;
use crate::engine;
use crate::nc::{Nc, activity, dav, norm, ocs};
use crate::trash;

type Res<T> = Result<T, String>;

fn kind(e: crate::nc::CallError) -> String {
    e.kind().into()
}

/// A local path's pair: (its id, its server folder, the path relative to it).
fn pair_of(hub: &Hub, path: &Path) -> Option<(String, String, String)> {
    hub.engine.folders.borrow().iter().find_map(|f| {
        let rel = path.strip_prefix(&f.id).ok()?;
        Some((
            f.id.clone(),
            f.remote.clone(),
            rel.to_string_lossy().trim_end_matches('/').to_string(),
        ))
    })
}

/// The server path of a target; `not_synced` for a local path outside the pairs.
fn remote_of(hub: &Hub, t: &Target) -> Res<String> {
    if !t.remote.is_empty() {
        return Ok(norm(&t.remote));
    }
    let (_, remote, rel) = pair_of(hub, Path::new(&t.path)).ok_or("not_synced")?;
    Ok(if rel.is_empty() {
        remote
    } else {
        norm(&format!("{}/{rel}", remote.trim_end_matches('/')))
    })
}

async fn shares(nc: &Nc, remote: &str) -> Res<ServerMsg> {
    let list = ocs::shares(nc, Some(remote)).await.map_err(kind)?;
    Ok(ServerMsg::Shares {
        seq: 0,
        shares: list.into_iter().map(|(_, s)| s).collect(),
    })
}

async fn share_options(nc: &Nc, remote: &str, a: ShareAction) -> Res<()> {
    match a {
        ShareAction::List => {}
        ShareAction::CreateLink { password, expires } => {
            let mut p = vec![("shareType", "3"), ("permissions", "1")];
            if let Some(pw) = password.as_deref().filter(|s| !s.is_empty()) {
                p.push(("password", pw));
            }
            if let Some(e) = expires.as_deref().filter(|s| !s.is_empty()) {
                p.push(("expireDate", e));
            }
            ocs::create(nc, remote, &p).await.map_err(kind)?;
        }
        ShareAction::Update {
            id,
            password,
            expires,
        } => {
            if let Some(pw) = password {
                ocs::update(nc, &id, "password", &pw).await.map_err(kind)?;
            }
            if let Some(e) = expires {
                ocs::update(nc, &id, "expireDate", &e).await.map_err(kind)?;
            }
        }
        ShareAction::AddUser { user, edit } => {
            let mut p = vec![("shareType", "0"), ("shareWith", user.as_str())];
            if !edit {
                p.push(("permissions", "1"));
            }
            ocs::create(nc, remote, &p).await.map_err(kind)?;
        }
        ShareAction::Remove { id } => ocs::delete(nc, &id).await.map_err(kind)?,
    }
    Ok(())
}

/// Where an opened version's copy goes: `<cache>/versions/name (version id).ext`.
fn copy_path(cache: &Path, remote: &str, id: &str) -> PathBuf {
    let name = remote.rsplit('/').next().unwrap_or("file");
    let (stem, ext) = match name.rfind('.') {
        Some(i) if i > 0 => (&name[..i], &name[i..]),
        _ => (name, ""),
    };
    cache.join("versions").join(format!("{stem} ({id}){ext}"))
}

/// The server calls; `None`-free: every one answers.
pub async fn run(hub: &Hub, m: ClientMsg) -> Res<Vec<ServerMsg>> {
    let seq = m.seq();
    let nc = hub.nc()?;
    let with_seq = |mut m: ServerMsg| {
        if let ServerMsg::Shares { seq: s, .. } = &mut m {
            *s = seq;
        }
        vec![m]
    };
    match m {
        ClientMsg::ShareLink { target, .. } => {
            let remote = remote_of(hub, &target)?;
            let list = ocs::shares(&nc, Some(&remote)).await.map_err(kind)?;
            let url = match list.into_iter().find(|(_, s)| s.kind == "link") {
                Some((_, s)) => s.url,
                None => {
                    let p = [("shareType", "3"), ("permissions", "1")];
                    ocs::create(&nc, &remote, &p).await.map_err(kind)?.url
                }
            };
            Ok(vec![ServerMsg::Link { seq, url }])
        }
        ClientMsg::ShareOptions { target, action, .. } => {
            let remote = remote_of(hub, &target)?;
            share_options(&nc, &remote, action).await?;
            Ok(with_seq(shares(&nc, &remote).await?))
        }
        ClientMsg::InternalLink { target, .. } => {
            let remote = remote_of(hub, &target)?;
            let i = dav::info(&nc, &remote).await.map_err(kind)?;
            Ok(vec![ServerMsg::Link {
                seq,
                url: nc.url(&format!("/f/{}", i.fileid)),
            }])
        }
        ClientMsg::Versions { target, action, .. } => {
            let remote = remote_of(hub, &target)?;
            match action {
                VersionAction::List => {
                    let versions = dav::versions(&nc, &remote).await.map_err(kind)?;
                    Ok(vec![ServerMsg::Versions { seq, versions }])
                }
                VersionAction::Restore { id } => {
                    dav::restore(&nc, &remote, &id).await.map_err(kind)?;
                    // The next run brings it here.
                    let pair = pair_of(hub, Path::new(&target.path)).map(|p| p.0);
                    hub.engine.send(engine::Msg::SyncNow(pair));
                    Ok(vec![ServerMsg::done(seq, Ok(()))])
                }
                VersionAction::Open { id } => {
                    let bytes = dav::download(&nc, &remote, &id).await.map_err(kind)?;
                    let p = copy_path(&hub.dirs.cache, &remote, &id);
                    let write = || -> std::io::Result<()> {
                        std::fs::create_dir_all(p.parent().unwrap_or(Path::new("/")))?;
                        std::fs::write(&p, bytes)
                    };
                    write().map_err(|_| "write")?;
                    Ok(vec![ServerMsg::File {
                        seq,
                        path: p.display().to_string(),
                    }])
                }
            }
        }
        ClientMsg::Activity { target, .. } => {
            let remote = remote_of(hub, &target)?;
            let i = dav::info(&nc, &remote).await.map_err(kind)?;
            let items = activity::of_file(&nc, &i.fileid).await.map_err(kind)?;
            // The admin turned the app off (or on): the menu follows.
            let offered = hub
                .state
                .borrow()
                .account
                .as_ref()
                .is_some_and(|a| a.activity);
            if offered != items.is_some() {
                hub.account.send(crate::account::Msg::Recheck);
            }
            Ok(vec![ServerMsg::Activity {
                seq,
                available: items.is_some(),
                items: items.unwrap_or_default(),
            }])
        }
        ClientMsg::Subfolders { remote, .. } => {
            let (names, sizes) = dav::subfolders(&nc, &remote)
                .await
                .map_err(kind)?
                .into_iter()
                .unzip();
            Ok(vec![ServerMsg::Subfolders {
                seq,
                remote: norm(&remote),
                names,
                sizes,
            }])
        }
        _ => Err("unknown".into()),
    }
}

/// A conflict at `path` (the copy, or the file it conflicts with), solved
/// here; the watcher sees the change and the next run uploads it.
pub fn resolve(hub: &Hub, path: &str, keep: Keep) -> Res<()> {
    let p = Path::new(path);
    pair_of(hub, p).ok_or("not_synced")?;
    let dir = p.parent().ok_or("not_found")?;
    let name = p
        .file_name()
        .ok_or("not_found")?
        .to_string_lossy()
        .into_owned();
    let (copy, c) = match conflict::parse(&name) {
        Some(c) => (p.to_path_buf(), c),
        None => std::fs::read_dir(dir)
            .map_err(|_| "not_found")?
            .flatten()
            .find_map(|e| {
                let n = e.file_name().to_string_lossy().into_owned();
                conflict::parse(&n)
                    .filter(|c| c.original == name)
                    .map(|c| (e.path(), c))
            })
            .ok_or("no_conflict")?,
    };
    let original = dir.join(&c.original);
    let trash_dir = &hub.dirs.trash;
    match keep {
        Keep::Mine => {
            if original.exists() {
                trash::put(trash_dir, &original).map_err(|_| "trash")?;
            }
            std::fs::rename(&copy, &original).map_err(|_| "rename")?;
        }
        Keep::Theirs => trash::put(trash_dir, &copy).map_err(|_| "trash")?,
        Keep::Both => {
            let user = hub
                .account
                .out
                .borrow()
                .creds
                .as_ref()
                .map(|c| c.user.clone())
                .unwrap_or_default();
            let to = conflict::keep_both_name(&c, &user, |n| dir.join(n).exists());
            std::fs::rename(&copy, dir.join(to)).map_err(|_| "rename")?;
        }
    }
    Ok(())
}
