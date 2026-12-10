//! OCS: the user (the authenticated check that tells a refused login from
//! a network error), the capabilities (notify_push, activity, version),
//! the share API and revoking the app password.

use serde_json::Value;
use spectra_nextcloud_core::model::Share;

use super::{CallError, Nc, Res};
use crate::http::{Request, encode, form};

const SHARES: &str = "/ocs/v2.php/apps/files_sharing/api/v1/shares";

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct User {
    pub display_name: String,
    pub quota_used: Option<u64>,
    pub quota_total: Option<u64>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Caps {
    pub version: String,
    /// notify_push's WebSocket, when the server has it.
    pub push: Option<String>,
    pub activity: bool,
}

fn num(v: &Value) -> Option<i64> {
    v.as_i64().or_else(|| v.as_str()?.parse().ok())
}

fn text(v: &Value) -> String {
    match v {
        Value::String(s) => s.clone(),
        Value::Number(n) => n.to_string(),
        _ => String::new(),
    }
}

/// The signed-in user: 401 means the app password was refused.
pub async fn user(nc: &Nc) -> Res<User> {
    let d = nc
        .ocs(Request::new(
            "GET",
            nc.url("/ocs/v1.php/cloud/user?format=json"),
        ))
        .await?;
    let q = &d["quota"];
    let total = num(&q["total"]).or_else(|| num(&q["quota"]));
    Ok(User {
        display_name: text(&d["displayname"]).trim().to_string(),
        quota_used: num(&q["used"]).and_then(|n| u64::try_from(n).ok()),
        // Negative: unlimited or unknown.
        quota_total: total.and_then(|n| u64::try_from(n).ok()),
    })
}

pub async fn capabilities(nc: &Nc) -> Res<Caps> {
    let d = nc
        .ocs(Request::new(
            "GET",
            nc.url("/ocs/v2.php/cloud/capabilities?format=json"),
        ))
        .await?;
    let c = &d["capabilities"];
    Ok(Caps {
        version: text(&d["version"]["string"]),
        push: c["notify_push"]["endpoints"]["websocket"]
            .as_str()
            .filter(|s| !s.is_empty())
            .map(str::to_string),
        activity: c.get("activity").is_some_and(|a| !a.is_null()),
    })
}

fn kind(t: i64) -> &'static str {
    match t {
        0 => "user",
        1 => "group",
        3 => "link",
        4 => "email",
        6 => "federated",
        _ => "other",
    }
}

fn share(v: &Value) -> Share {
    let t = num(&v["share_type"]).unwrap_or(-1);
    Share {
        id: text(&v["id"]),
        kind: kind(t).into(),
        with: if t == 3 {
            String::new()
        } else {
            text(&v["share_with"])
        },
        with_name: text(&v["share_with_displayname"]),
        url: text(&v["url"]),
        permissions: num(&v["permissions"]).unwrap_or(1) as u32,
        expires: v["expiration"]
            .as_str()
            .filter(|s| !s.is_empty())
            .map(|s| s.chars().take(10).collect()),
        password: v["password"].as_str().is_some_and(|p| !p.is_empty())
            || (t == 3 && v["share_with"].as_str().is_some_and(|p| !p.is_empty())),
    }
}

/// A share's path on the server (`/Documents/a.odt`), from the list.
fn share_path(v: &Value) -> String {
    text(&v["path"])
}

/// The shares of `remote` (`None`: every share the user made), with their paths.
pub async fn shares(nc: &Nc, remote: Option<&str>) -> Res<Vec<(String, Share)>> {
    let q = match remote {
        Some(p) => format!("?format=json&reshares=true&path={}", encode(p)),
        None => "?format=json".into(),
    };
    let d = nc
        .ocs(Request::new("GET", nc.url(&format!("{SHARES}{q}"))))
        .await?;
    Ok(d.as_array()
        .map(|a| a.iter().map(|v| (share_path(v), share(v))).collect())
        .unwrap_or_default())
}

/// The paths shared with the user (where they sit in the user's tree).
pub async fn shared_with_me(nc: &Nc) -> Res<Vec<String>> {
    let d = nc
        .ocs(Request::new(
            "GET",
            nc.url(&format!("{SHARES}?format=json&shared_with_me=true")),
        ))
        .await?;
    Ok(d.as_array()
        .map(|a| a.iter().map(|v| text(&v["file_target"])).collect())
        .unwrap_or_default())
}

/// A new share: `pairs` beside `path` (`shareType`, `shareWith`, …).
pub async fn create(nc: &Nc, path: &str, pairs: &[(&str, &str)]) -> Res<Share> {
    let mut all = vec![("path", path)];
    all.extend_from_slice(pairs);
    let d = nc
        .ocs(
            Request::new("POST", nc.url(&format!("{SHARES}?format=json")))
                .body("application/x-www-form-urlencoded", form(&all)),
        )
        .await?;
    Ok(share(&d))
}

/// Changes one field of a share (the API takes one per call).
pub async fn update(nc: &Nc, id: &str, key: &str, value: &str) -> Res<Share> {
    let d = nc
        .ocs(
            Request::new(
                "PUT",
                nc.url(&format!("{SHARES}/{}?format=json", encode(id))),
            )
            .body("application/x-www-form-urlencoded", form(&[(key, value)])),
        )
        .await?;
    Ok(share(&d))
}

pub async fn delete(nc: &Nc, id: &str) -> Res<()> {
    nc.ocs(Request::new(
        "DELETE",
        nc.url(&format!("{SHARES}/{}?format=json", encode(id))),
    ))
    .await
    .map(|_| ())
}

/// Revokes the app password on the server (sign out everywhere).
pub async fn revoke(nc: &Nc) -> Res<()> {
    match nc
        .ocs(Request::new(
            "DELETE",
            nc.url("/ocs/v2.php/core/apppassword?format=json"),
        ))
        .await
    {
        // Already gone: as good as revoked.
        Ok(_) | Err(CallError::Auth) => Ok(()),
        Err(e) => Err(e),
    }
}
