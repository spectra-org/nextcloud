//! The account part against the fake Nextcloud and the kit's FakeStore
//! (never the real keyring).

use std::sync::Arc;
use std::sync::atomic::{AtomicU32, Ordering};
use std::time::Duration;

use spectra_accounts::shared;
use spectra_nextcloud_core::config::file::parse_nextcloud_toml;
use spectra_nextcloud_core::config::{Config, KIND};
use spectra_rt::BoxFuture;
use spectra_secret::{FakeStore, SecretStore};

use super::{Ctx, Handle, Msg, Notifier, Out, spawn};
use crate::http::system_transport;
use crate::tests::fake::{Fake, PASSWORD, USER};

#[derive(Default)]
struct Count(AtomicU32);

impl Notifier for Count {
    fn signin(&self) -> BoxFuture<'static, ()> {
        self.0.fetch_add(1, Ordering::SeqCst);
        Box::pin(async {})
    }
}

struct Rig {
    t: tempfile::TempDir,
    fake: Fake,
    store: Arc<FakeStore>,
    notes: Arc<Count>,
    h: Handle,
}

fn rig_with(cfg: Config, store: FakeStore) -> Rig {
    let t = tempfile::tempdir().unwrap();
    let fake = Fake::start();
    let store = Arc::new(store);
    let notes = Arc::new(Count::default());
    let ctx = Ctx {
        dir: t.path().join("spectra/nextcloud"),
        shared_file: t.path().join("spectra/accounts.json"),
        state_home: t.path().to_path_buf(),
        secrets: store.clone(),
        http: system_transport(),
        notifier: notes.clone(),
        remote: Arc::new(|| {}),
        poll: Duration::from_millis(20),
    };
    let h = spawn(ctx, cfg);
    Rig {
        t,
        fake,
        store,
        notes,
        h,
    }
}

impl Rig {
    async fn out_where(&self, ok: impl Fn(&Out) -> bool) -> Out {
        let mut rx = self.h.out.clone();
        let wait = async {
            loop {
                if ok(&rx.borrow_and_update()) {
                    return rx.borrow().clone();
                }
                rx.changed().await.unwrap();
            }
        };
        match spectra_rt::time::timeout(Duration::from_secs(5), wait).await {
            Ok(o) => o,
            Err(_) => panic!("not reached; now {:?}", *self.h.out.borrow()),
        }
    }
    fn notes(&self) -> u32 {
        self.notes.0.load(Ordering::SeqCst)
    }
}

#[spectra_rt::test]
async fn no_account_is_one_quiet_notification() {
    let r = rig_with(Config::default(), FakeStore::default());
    let o = r.out_where(|_| true).await;
    assert!(o.info.is_none() && o.creds.is_none() && o.signin.is_none());
    r.h.send(Msg::Reload(Box::default()));
    spectra_rt::time::sleep(Duration::from_millis(100)).await;
    assert_eq!(r.notes(), 1);
}

#[spectra_rt::test]
async fn a_config_account_with_a_password_file() {
    let fake = Fake::start();
    let t = tempfile::tempdir().unwrap();
    let pw = t.path().join("pw");
    std::fs::write(&pw, format!("{PASSWORD}\n")).unwrap();
    let cfg = parse_nextcloud_toml(&format!(
        "[account]\nserver = \"{}\"\nuser = \"{USER}\"\npassword_file = \"{}\"\n",
        fake.base,
        pw.display()
    ))
    .unwrap();
    let r = rig_with(cfg, FakeStore::default());
    // The rig's own fake is another server: the config names this one.
    let o = r
        .out_where(|o| o.info.as_ref().is_some_and(|i| i.view.status == "ok"))
        .await;
    let i = o.info.unwrap();
    assert_eq!(
        (i.user.as_str(), i.display_name.as_str(), i.version.as_str()),
        (USER, "Alice Example", "32.0.1")
    );
    assert!(i.shared && i.activity && !i.push);
    assert_eq!(
        (i.view.source.as_str(), i.view.auth.as_str()),
        ("config", "file")
    );
    assert_eq!(o.creds.unwrap().password, PASSWORD);
    let sf = shared::read(&r.t.path().join("spectra/accounts.json")).unwrap();
    assert!(sf.first(KIND).unwrap().managed());
    assert_eq!(r.notes(), 0);
    // Sign out is the config's business.
    assert_eq!(
        r.h.ask(|done| Msg::Logout { done }).await,
        Err("not_keyring".into())
    );
    drop(fake);
}

async fn sign_in(r: &Rig, share: bool) -> Out {
    r.fake.data.lock().unwrap().login_pending = 2;
    r.h.ask(|done| Msg::Add {
        url: r.fake.base.clone(),
        share,
        done,
    })
    .await
    .unwrap();
    let o = r
        .out_where(|o| o.signin.as_ref().is_some_and(|s| s.step == "browser"))
        .await;
    assert_eq!(
        o.signin.unwrap().url.as_deref(),
        Some(format!("{}/login/v2/flow/abc", r.fake.base).as_str())
    );
    r.out_where(|o| o.creds.is_some() && o.info.as_ref().is_some_and(|i| i.view.status == "ok"))
        .await
}

#[spectra_rt::test]
async fn signing_in_keeps_the_shared_account() {
    let r = rig_with(Config::default(), FakeStore::default());
    let o = sign_in(&r, true).await;
    assert_eq!(o.signin.unwrap().step, "done");
    let i = o.info.unwrap();
    assert!(i.shared && i.view.login == "ok");
    assert_eq!(
        r.store.get("spectra/nextcloud").await.unwrap().as_deref(),
        Some(PASSWORD)
    );
    let sf = shared::read(&r.t.path().join("spectra/accounts.json")).unwrap();
    let a = sf.first(KIND).unwrap();
    assert_eq!(
        (a.url.as_str(), a.user.as_str()),
        (r.fake.base.as_str(), USER)
    );
    assert!(
        !std::fs::read_to_string(r.t.path().join("spectra/accounts.json"))
            .unwrap()
            .contains(PASSWORD)
    );

    // Sign out everywhere: revoked, out of the keyring and the file.
    r.h.ask(|done| Msg::Logout { done }).await.unwrap();
    assert!(r.fake.data.lock().unwrap().revoked);
    assert_eq!(r.store.get("spectra/nextcloud").await.unwrap(), None);
    let o = r.out_where(|o| o.info.is_none()).await;
    assert!(o.creds.is_none());
    assert_eq!(r.notes(), 1, "only the one at start (no account then)");
}

#[spectra_rt::test]
async fn a_sign_in_kept_to_this_app() {
    let r = rig_with(Config::default(), FakeStore::default());
    let o = sign_in(&r, false).await;
    assert!(!o.info.unwrap().shared);
    assert_eq!(
        r.store.get("nextcloud/nextcloud").await.unwrap().as_deref(),
        Some(PASSWORD)
    );
    let sf = shared::read(&r.t.path().join("spectra/accounts.json")).unwrap();
    assert!(sf.accounts.is_empty());
}

#[spectra_rt::test]
async fn a_refused_password_says_so_once() {
    let r = rig_with(Config::default(), FakeStore::default());
    sign_in(&r, true).await;
    let before = r.notes();
    r.h.send(Msg::Refused);
    r.h.send(Msg::Refused);
    let o = r
        .out_where(|o| o.info.as_ref().is_some_and(|i| i.view.login == "expired"))
        .await;
    assert!(o.creds.is_none());
    spectra_rt::time::sleep(Duration::from_millis(50)).await;
    assert_eq!(r.notes(), before + 1);
}

#[spectra_rt::test]
async fn a_locked_keyring_waits_without_asking() {
    let store = FakeStore::locked();
    store
        .items
        .lock()
        .unwrap()
        .insert("spectra/nextcloud".into(), PASSWORD.into());
    let t = tempfile::tempdir().unwrap();
    let r = rig_with(Config::default(), store);
    let sf = r.t.path().join("spectra/accounts.json");
    shared::edit(&sf, |s| {
        s.put(spectra_accounts::Shared::new(
            "nextcloud",
            KIND,
            &r.fake.base,
            USER,
        ))
    })
    .unwrap()
    .unwrap();
    r.h.send(Msg::Reload(Box::default()));
    let o = r
        .out_where(|o| o.info.as_ref().is_some_and(|i| i.view.status == "keyring"))
        .await;
    assert!(o.creds.is_none());
    r.store.unlock_now();
    r.out_where(|o| o.creds.is_some()).await;
    assert_eq!(r.store.prompts(), 0);
    drop(t);
}
