//! WebDAV: a file's id and share types (PROPFIND `oc:fileid`,
//! `oc:share-types`), a folder's folders (to pick one to sync), the
//! versions the server keeps (list, restore by MOVE, download a copy).

use spectra_nextcloud_core::model::Version;

use super::xml::{http_date, multistatus};
use super::{CallError, Nc, Res, norm};
use crate::http::{Request, decode, encode};

const PROPS: &str = r#"<?xml version="1.0"?>
<d:propfind xmlns:d="DAV:" xmlns:oc="http://owncloud.org/ns" xmlns:nc="http://nextcloud.org/ns">
 <d:prop><oc:fileid/><oc:share-types/><d:getlastmodified/><d:getcontentlength/></d:prop>
</d:propfind>"#;

const DIR_PROPS: &str = r#"<?xml version="1.0"?>
<d:propfind xmlns:d="DAV:" xmlns:oc="http://owncloud.org/ns">
 <d:prop><d:resourcetype/><oc:size/></d:prop>
</d:propfind>"#;

const VERSION_PROPS: &str = r#"<?xml version="1.0"?>
<d:propfind xmlns:d="DAV:" xmlns:nc="http://nextcloud.org/ns">
 <d:prop><d:getlastmodified/><d:getcontentlength/><nc:version-author/></d:prop>
</d:propfind>"#;

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Info {
    pub fileid: String,
    pub share_types: Vec<u32>,
    pub mtime: u64,
    pub size: u64,
}

fn propfind(url: String, depth: &str, body: &str) -> Request {
    Request::new("PROPFIND", url)
        .header("Depth", depth)
        .body("application/xml; charset=utf-8", body)
}

/// A file's or folder's id and share types.
pub async fn info(nc: &Nc, remote: &str) -> Res<Info> {
    let r = nc.send(propfind(nc.files_url(remote), "0", PROPS)).await?;
    if r.status != 207 {
        return Err(CallError::Server(r.status));
    }
    let e = multistatus(&r.text())
        .and_then(|v| v.into_iter().next())
        .ok_or(CallError::Server(r.status))?;
    Ok(Info {
        fileid: e.prop("fileid").ok_or(CallError::Server(207))?.to_string(),
        share_types: e.share_types.clone(),
        mtime: e.prop("getlastmodified").and_then(http_date).unwrap_or(0),
        size: e
            .prop("getcontentlength")
            .and_then(|s| s.parse().ok())
            .unwrap_or(0),
    })
}

/// The folders in a server folder: names (sorted without case) and each
/// one's whole size (`oc:size`; 0 when the server leaves it out).
pub async fn subfolders(nc: &Nc, remote: &str) -> Res<Vec<(String, u64)>> {
    let r = nc
        .send(propfind(nc.files_url(remote), "1", DIR_PROPS))
        .await?;
    if r.status != 207 {
        return Err(CallError::Server(r.status));
    }
    let list = multistatus(&r.text()).ok_or(CallError::Server(r.status))?;
    let me = format!(
        "/remote.php/dav/files/{}{}",
        nc.auth.user,
        norm(remote).trim_end_matches('/')
    );
    let mut names: Vec<(String, u64)> = list
        .iter()
        .filter(|e| e.props.contains_key("collection"))
        .map(|e| {
            let h = decode(&e.href).trim_end_matches('/').to_string();
            let size = e.prop("size").and_then(|s| s.parse().ok()).unwrap_or(0);
            (h, size)
        })
        .filter(|(h, _)| !h.ends_with(&me))
        .filter_map(|(h, s)| h.rsplit('/').next().map(|n| (n.to_string(), s)))
        .filter(|(n, _)| !n.is_empty())
        .collect();
    names.sort_by_key(|(n, _)| n.to_lowercase());
    Ok(names)
}

fn versions_url(nc: &Nc, fileid: &str) -> String {
    nc.url(&format!(
        "/remote.php/dav/versions/{}/versions/{}",
        encode(&nc.auth.user),
        encode(fileid)
    ))
}

/// The versions the server keeps, newest first, the current file first of all.
pub async fn versions(nc: &Nc, remote: &str) -> Res<Vec<Version>> {
    let cur = info(nc, remote).await?;
    let url = versions_url(nc, &cur.fileid);
    let r = nc.send(propfind(url, "1", VERSION_PROPS)).await?;
    if r.status != 207 {
        return Err(CallError::Server(r.status));
    }
    let entries = multistatus(&r.text()).ok_or(CallError::Server(207))?;
    let mut out: Vec<Version> = entries
        .iter()
        .filter_map(|e| {
            let id = e.href.trim_end_matches('/').rsplit('/').next()?;
            // The collection itself is the file's id.
            (id != cur.fileid).then(|| Version {
                id: id.to_string(),
                mtime: e.prop("getlastmodified").and_then(http_date).unwrap_or(0),
                size: e
                    .prop("getcontentlength")
                    .and_then(|s| s.parse().ok())
                    .unwrap_or(0),
                author: e.prop("version-author").unwrap_or_default().to_string(),
                current: false,
            })
        })
        .collect();
    out.sort_by_key(|v| std::cmp::Reverse(v.mtime));
    out.insert(
        0,
        Version {
            id: String::new(),
            mtime: cur.mtime,
            size: cur.size,
            author: String::new(),
            current: true,
        },
    );
    Ok(out)
}

/// Puts version `id` back on the server (MOVE into `restore/`).
pub async fn restore(nc: &Nc, remote: &str, id: &str) -> Res<()> {
    let cur = info(nc, remote).await?;
    let from = format!("{}/{}", versions_url(nc, &cur.fileid), encode(id));
    let to = nc.url(&format!(
        "/remote.php/dav/versions/{}/restore/target",
        encode(&nc.auth.user)
    ));
    let r = nc
        .send(Request::new("MOVE", from).header("Destination", to))
        .await?;
    if r.ok() {
        Ok(())
    } else {
        Err(CallError::Server(r.status))
    }
}

/// Version `id`'s content.
pub async fn download(nc: &Nc, remote: &str, id: &str) -> Res<Vec<u8>> {
    let cur = info(nc, remote).await?;
    let url = format!("{}/{}", versions_url(nc, &cur.fileid), encode(id));
    let r = nc.send(Request::new("GET", url)).await?;
    if r.ok() {
        Ok(r.body)
    } else {
        Err(CallError::Server(r.status))
    }
}
