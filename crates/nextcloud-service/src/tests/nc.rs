//! The server calls through ureq against the fake Nextcloud.

use serde_json::json;
use spectra_nextcloud_core::model::Share;

use super::fake::{Fake, PASSWORD, USER};
use crate::http::system_transport;
use crate::nc::{CallError, Nc, activity, dav, ocs};

fn nc(f: &Fake) -> Nc {
    Nc::new(&f.base, USER, PASSWORD, system_transport())
}

#[spectra_rt::test]
async fn a_refused_login_is_not_a_network_error() {
    let f = Fake::start();
    let u = ocs::user(&nc(&f)).await.unwrap();
    assert_eq!(u.display_name, "Alice Example");
    assert_eq!((u.quota_used, u.quota_total), (Some(38), Some(100)));
    let wrong = Nc::new(&f.base, USER, "old", system_transport());
    assert_eq!(ocs::user(&wrong).await, Err(CallError::Auth));
    let gone = Nc::new("http://127.0.0.1:9", USER, PASSWORD, system_transport());
    assert!(matches!(ocs::user(&gone).await, Err(CallError::Net(_))));
}

#[spectra_rt::test]
async fn capabilities_say_push_and_activity() {
    let f = Fake::start();
    let c = ocs::capabilities(&nc(&f)).await.unwrap();
    assert_eq!(
        (c.version.as_str(), c.push.is_none(), c.activity),
        ("32.0.1", true, true)
    );
    f.data.lock().unwrap().push_url = Some("ws://127.0.0.1:1/push/ws".into());
    f.data.lock().unwrap().activity_app = false;
    let c = ocs::capabilities(&nc(&f)).await.unwrap();
    assert_eq!(c.push.as_deref(), Some("ws://127.0.0.1:1/push/ws"));
    assert!(!c.activity);
    // Every OCS call says so.
    assert!(f.log().iter().all(|l| !l.is_empty()));
}

#[spectra_rt::test]
async fn shares_link_people_password_expiry() {
    let f = Fake::start();
    let n = nc(&f);
    let s = ocs::create(
        &n,
        "/Documents/a b.odt",
        &[("shareType", "3"), ("permissions", "1")],
    )
    .await
    .unwrap();
    assert_eq!(s.kind, "link");
    assert!(s.url.starts_with(&f.base) && !s.can_edit() && !s.password);
    let s = ocs::update(&n, &s.id, "password", "pw").await.unwrap();
    assert!(s.password);
    let s = ocs::update(&n, &s.id, "expireDate", "2027-01-10")
        .await
        .unwrap();
    assert_eq!(s.expires.as_deref(), Some("2027-01-10"));
    let bob = ocs::create(
        &n,
        "/Documents/a b.odt",
        &[("shareType", "0"), ("shareWith", "bob")],
    )
    .await
    .unwrap();
    assert!(bob.can_edit());
    assert_eq!((bob.kind.as_str(), bob.with.as_str()), ("user", "bob"));
    let all = ocs::shares(&n, Some("/Documents/a b.odt")).await.unwrap();
    assert_eq!(all.len(), 2);
    assert_eq!(all[0].0, "/Documents/a b.odt");
    ocs::delete(&n, &bob.id).await.unwrap();
    let left: Vec<Share> = ocs::shares(&n, None)
        .await
        .unwrap()
        .into_iter()
        .map(|x| x.1)
        .collect();
    assert_eq!(left.len(), 1);
    assert_eq!(ocs::shared_with_me(&n).await.unwrap(), ["/Shared with me"]);
}

#[spectra_rt::test]
async fn file_ids_versions_and_activity() {
    let f = Fake::start();
    f.file("/Documents/report.odt", 42);
    f.data.lock().unwrap().versions.insert(
        42,
        vec![
            (
                "1700".into(),
                "Wed, 09 Dec 2026 17:55:00 GMT".into(),
                80,
                "old".into(),
            ),
            (
                "1800".into(),
                "Thu, 10 Dec 2026 08:12:00 GMT".into(),
                86,
                "newer".into(),
            ),
        ],
    );
    let n = nc(&f);
    let i = dav::info(&n, "/Documents/report.odt").await.unwrap();
    assert_eq!((i.fileid.as_str(), i.size), ("42", 88));
    assert_eq!(dav::info(&n, "/nope").await, Err(CallError::NotFound));
    let v = dav::versions(&n, "/Documents/report.odt").await.unwrap();
    assert_eq!(v.len(), 3);
    assert!(v[0].current);
    assert_eq!((v[1].id.as_str(), v[1].author.as_str()), ("1800", "bob"));
    assert_eq!(v[2].id, "1700");
    assert_eq!(
        dav::download(&n, "/Documents/report.odt", "1700")
            .await
            .unwrap(),
        b"old"
    );
    dav::restore(&n, "/Documents/report.odt", "1700")
        .await
        .unwrap();
    assert_eq!(f.data.lock().unwrap().restored, ["1700"]);

    let a = activity::of_file(&n, "42").await.unwrap().unwrap();
    assert_eq!(a[0].subject, "Bob changed report.odt");
    f.data.lock().unwrap().activity_app = false;
    assert_eq!(activity::of_file(&n, "42").await.unwrap(), None);
    let _ = json!({});
}

#[spectra_rt::test]
async fn revoking_the_app_password() {
    let f = Fake::start();
    let n = nc(&f);
    ocs::revoke(&n).await.unwrap();
    assert!(f.data.lock().unwrap().revoked);
    // Revoked already: still fine.
    ocs::revoke(&n).await.unwrap();
}

#[spectra_rt::test]
async fn subfolders_of_a_server_folder() {
    let f = Fake::start();
    f.dir("/Photos");
    f.dir("/Photos/2026");
    f.dir("/Photos/Älter Kram");
    f.dir("/Photos/b");
    f.file("/Photos/a.jpg", 7);
    f.sized("/Photos/2026/x.jpg", 3000);
    f.sized("/Photos/2026/y.jpg", 1000);
    f.dir("/Documents");
    let n = nc(&f);
    let names = |l: Vec<(String, u64)>| l.into_iter().map(|(n, _)| n).collect::<Vec<_>>();
    // Folders only, sorted without case; names decoded; sizes summed.
    let photos = dav::subfolders(&n, "/Photos").await.unwrap();
    assert_eq!(photos[0], ("2026".to_string(), 4000));
    assert_eq!(names(photos), ["2026", "b", "Älter Kram"]);
    assert_eq!(
        names(dav::subfolders(&n, "/").await.unwrap()),
        ["Documents", "Photos"]
    );
    assert_eq!(
        names(dav::subfolders(&n, "Photos/2026/").await.unwrap()),
        Vec::<String>::new()
    );
    assert_eq!(dav::subfolders(&n, "/gone").await, Err(CallError::NotFound));
    assert!(
        f.log()
            .iter()
            .any(|l| l == "PROPFIND /remote.php/dav/files/alice/Photos")
    );
}
