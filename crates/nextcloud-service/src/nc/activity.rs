//! The activity app's list for one file (OCS v2 `activity/filter`).
//! `None` when the server has no activity app (the item is hidden).

use serde_json::Value;
use spectra_nextcloud_core::model::Activity;

use super::{CallError, Nc, Res};
use crate::http::{Request, encode};

pub async fn of_file(nc: &Nc, fileid: &str) -> Res<Option<Vec<Activity>>> {
    let url = nc.url(&format!(
        "/ocs/v2.php/apps/activity/api/v2/activity/filter?format=json&object_type=files&object_id={}&sort=desc",
        encode(fileid)
    ));
    let resp = match nc.send(Request::new("GET", url).ocs()).await {
        Err(CallError::NotFound) => return Ok(None),
        r => r?,
    };
    // 304: no activity (yet).
    if resp.status == 304 || resp.status == 204 {
        return Ok(Some(Vec::new()));
    }
    if !resp.ok() {
        return Err(CallError::Server(resp.status));
    }
    let v: Value = serde_json::from_slice(&resp.body).map_err(|_| CallError::Server(200))?;
    let items = v["ocs"]["data"]
        .as_array()
        .map(|a| {
            a.iter()
                .map(|i| Activity {
                    id: i["activity_id"].as_i64().unwrap_or(0),
                    kind: i["type"].as_str().unwrap_or_default().into(),
                    subject: i["subject"].as_str().unwrap_or_default().into(),
                    user: i["user"].as_str().unwrap_or_default().into(),
                    time: i["datetime"].as_str().unwrap_or_default().into(),
                })
                .collect()
        })
        .unwrap_or_default();
    Ok(Some(items))
}
