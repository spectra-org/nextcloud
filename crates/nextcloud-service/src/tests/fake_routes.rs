//! The fake Nextcloud's answers, by route (see `fake`).

use serde_json::{Value, json};

use super::fake::{Fake, PASSWORD, Req, USER, ocs, pairs};

type Out = (u16, &'static str, Vec<u8>);

const SHARES: &str = "/ocs/v2.php/apps/files_sharing/api/v1/shares";

fn xml(body: String) -> Out {
    (207, "application/xml", body.into_bytes())
}

pub fn login(f: &Fake, r: &Req) -> Out {
    let mut d = f.data.lock().unwrap();
    if r.path == "/index.php/login/v2" {
        let body = json!({
            "poll": {"token": "t0k", "endpoint": format!("{}/login/v2/poll", f.base)},
            "login": format!("{}/login/v2/flow/abc", f.base),
        });
        return (200, "application/json", body.to_string().into_bytes());
    }
    if d.login_pending > 0 {
        d.login_pending -= 1;
        return (404, "application/json", b"[]".to_vec());
    }
    let body = json!({"server": f.base, "loginName": USER, "appPassword": PASSWORD});
    (200, "application/json", body.to_string().into_bytes())
}

fn propfind_file(f: &Fake, remote: &str) -> Out {
    let d = f.data.lock().unwrap();
    let Some(id) = d.files.get(remote) else {
        return (404, "text/plain", Vec::new());
    };
    let types: String = d
        .shares
        .iter()
        .filter(|s| s["path"] == remote)
        .map(|s| format!("<oc:share-type>{}</oc:share-type>", s["share_type"]))
        .collect();
    xml(format!(
        r#"<?xml version="1.0"?><d:multistatus xmlns:d="DAV:" xmlns:oc="http://owncloud.org/ns"><d:response><d:href>/remote.php/dav/files/{USER}{remote}</d:href><d:propstat><d:prop><oc:fileid>{id}</oc:fileid><oc:share-types>{types}</oc:share-types><d:getlastmodified>Thu, 10 Dec 2026 09:40:00 GMT</d:getlastmodified><d:getcontentlength>88</d:getcontentlength></d:prop></d:propstat></d:response></d:multistatus>"#
    ))
}

/// PROPFIND depth 1 on a folder: itself, then its folders and files
/// (hrefs encoded as a server sends them).
fn propfind_dir(f: &Fake, remote: &str) -> Out {
    let d = f.data.lock().unwrap();
    let remote = if remote.is_empty() { "/" } else { remote };
    if remote != "/" && !d.dirs.contains(remote) {
        return (404, "text/plain", Vec::new());
    }
    let base = format!("/remote.php/dav/files/{USER}");
    let href = |p: &str, dir: bool| {
        let e = crate::http::encode_path(p.trim_end_matches('/'));
        format!("{base}{e}{}", if dir { "/" } else { "" })
    };
    let size = |p: &str| -> u64 {
        let under = format!("{}/", p.trim_end_matches('/'));
        (d.sizes.iter())
            .filter(|(f, _)| f.starts_with(&under) || *f == p)
            .map(|(_, s)| s)
            .sum()
    };
    let entry = |p: &str, dir: bool| {
        let kind = if dir { "<d:collection/>" } else { "" };
        format!(
            "<d:response><d:href>{}</d:href><d:propstat><d:prop><d:resourcetype>{kind}</d:resourcetype><oc:size>{}</oc:size></d:prop></d:propstat></d:response>",
            href(p, dir),
            size(p)
        )
    };
    let parent = remote.trim_end_matches('/');
    let child = |p: &&String| {
        p.strip_prefix(parent)
            .and_then(|r| r.strip_prefix('/'))
            .is_some_and(|r| !r.is_empty() && !r.contains('/'))
    };
    let mut body = format!(
        r#"<?xml version="1.0"?><d:multistatus xmlns:d="DAV:" xmlns:oc="http://owncloud.org/ns">{}"#,
        entry(remote, true)
    );
    for p in d.dirs.iter().filter(child) {
        body += &entry(p, true);
    }
    for p in d.files.keys().filter(child) {
        body += &entry(p, false);
    }
    xml(body + "</d:multistatus>")
}

fn versions(f: &Fake, r: &Req, rest: &str) -> Out {
    let mut d = f.data.lock().unwrap();
    let mut parts = rest.split('/');
    let id: u64 = parts.next().and_then(|s| s.parse().ok()).unwrap_or(0);
    let version = parts.next();
    let Some(list) = d.versions.get(&id).cloned() else {
        return (404, "text/plain", Vec::new());
    };
    match (r.method.as_str(), version) {
        ("PROPFIND", None) => {
            let mut body = format!(
                r#"<?xml version="1.0"?><d:multistatus xmlns:d="DAV:" xmlns:nc="http://nextcloud.org/ns"><d:response><d:href>/remote.php/dav/versions/{USER}/versions/{id}/</d:href></d:response>"#
            );
            for (v, mtime, size, _) in &list {
                body += &format!(
                    "<d:response><d:href>/remote.php/dav/versions/{USER}/versions/{id}/{v}</d:href><d:propstat><d:prop><d:getlastmodified>{mtime}</d:getlastmodified><d:getcontentlength>{size}</d:getcontentlength><nc:version-author>bob</nc:version-author></d:prop></d:propstat></d:response>"
                );
            }
            xml(body + "</d:multistatus>")
        }
        ("GET", Some(v)) => match list.iter().find(|x| x.0 == v) {
            Some(x) => (200, "application/octet-stream", x.3.clone().into_bytes()),
            None => (404, "text/plain", Vec::new()),
        },
        ("MOVE", Some(v)) => {
            let to = r.headers.get("destination").cloned().unwrap_or_default();
            if !to.ends_with(&format!("/remote.php/dav/versions/{USER}/restore/target")) {
                return (400, "text/plain", Vec::new());
            }
            d.restored.push(v.to_string());
            (201, "text/plain", Vec::new())
        }
        _ => (405, "text/plain", Vec::new()),
    }
}

fn shares(f: &Fake, r: &Req) -> Out {
    let mut d = f.data.lock().unwrap();
    let id = r
        .path
        .strip_prefix(SHARES)
        .unwrap_or("")
        .trim_start_matches('/');
    match r.method.as_str() {
        "GET" if r.query.get("shared_with_me").is_some_and(|v| v == "true") => {
            ocs(200, json!([{"file_target": "/Shared with me"}]))
        }
        "GET" => {
            let path = r.query.get("path");
            let list: Vec<Value> = d
                .shares
                .iter()
                .filter(|s| path.is_none_or(|p| s["path"] == p.as_str()))
                .cloned()
                .collect();
            ocs(200, Value::Array(list))
        }
        "POST" => {
            let p = pairs(&r.body);
            d.next_share += 1;
            let sid = d.next_share;
            let t: i64 = p.get("shareType").and_then(|s| s.parse().ok()).unwrap_or(3);
            let s = json!({
                "id": sid.to_string(),
                "share_type": t,
                "path": p.get("path").cloned().unwrap_or_default(),
                "share_with": p.get("shareWith").cloned().unwrap_or_default(),
                "share_with_displayname": p.get("shareWith").map(|w| format!("{w} Example")).unwrap_or_default(),
                "url": if t == 3 { format!("{}/s/tok{sid}", f.base) } else { String::new() },
                "permissions": p.get("permissions").and_then(|s| s.parse::<i64>().ok()).unwrap_or(if t == 3 { 1 } else { 31 }),
                "expiration": p.get("expireDate").map(|e| format!("{e} 00:00:00")),
                "password": p.get("password").cloned(),
            });
            d.shares.push(s.clone());
            ocs(200, s)
        }
        "PUT" => {
            let p = pairs(&r.body);
            let Some(s) = d.shares.iter_mut().find(|s| s["id"] == id) else {
                return ocs(404, Value::Null);
            };
            if let Some(pw) = p.get("password") {
                s["password"] = json!(pw);
            }
            if let Some(e) = p.get("expireDate") {
                s["expiration"] = json!(format!("{e} 00:00:00"));
            }
            ocs(200, s.clone())
        }
        "DELETE" => {
            d.shares.retain(|s| s["id"] != id);
            ocs(200, json!([]))
        }
        _ => (405, "text/plain", Vec::new()),
    }
}

pub fn route(f: &Fake, r: &Req) -> Out {
    let files = format!("/remote.php/dav/files/{USER}");
    let vers = format!("/remote.php/dav/versions/{USER}/versions/");
    if let Some(rest) = r.path.strip_prefix(&vers) {
        return versions(f, r, rest);
    }
    if r.method == "PROPFIND"
        && let Some(remote) = r.path.strip_prefix(&files)
    {
        if r.headers.get("depth").is_some_and(|v| v == "1") {
            return propfind_dir(f, remote.trim_end_matches('/'));
        }
        return propfind_file(f, remote.trim_end_matches('/'));
    }
    if r.path.starts_with(SHARES) {
        return shares(f, r);
    }
    let d = f.data.lock().unwrap();
    match (r.method.as_str(), r.path.as_str()) {
        ("GET", "/ocs/v1.php/cloud/user") => ocs(
            200,
            json!({"id": USER, "displayname": "Alice Example", "quota": {"used": 38, "total": 100, "quota": 100}}),
        ),
        ("GET", "/ocs/v2.php/cloud/capabilities") => {
            let mut caps = json!({});
            if let Some(u) = &d.push_url {
                caps["notify_push"] = json!({"endpoints": {"websocket": u}});
            }
            if d.activity_app {
                caps["activity"] = json!({"apiv2": ["filters"]});
            }
            ocs(
                200,
                json!({"version": {"string": "32.0.1"}, "capabilities": caps}),
            )
        }
        ("GET", "/ocs/v2.php/apps/activity/api/v2/activity/filter") if d.activity_app => ocs(
            200,
            json!([{"activity_id": 7, "type": "file_changed", "user": "bob", "subject": "Bob changed report.odt", "datetime": "2026-12-10T08:12:00+00:00"}]),
        ),
        ("DELETE", "/ocs/v2.php/core/apppassword") => {
            drop(d);
            f.data.lock().unwrap().revoked = true;
            ocs(200, json!([]))
        }
        _ => (404, "text/plain", Vec::new()),
    }
}
