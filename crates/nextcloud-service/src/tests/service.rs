//! The service end to end: the fake Nextcloud, a fake nextcloudcmd, the
//! kit's FakeStore, the service on a temp socket, clients on the socket.

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicU32, Ordering};
use std::time::Duration;

use spectra_nextcloud_core::config::file::parse_nextcloud_toml;
use spectra_nextcloud_core::model::{NextcloudState, PairState, PathState};
use spectra_nextcloud_core::protocol::{
    AccountForm, ClientMsg, Keep, ServerMsg, ShareAction, Target, VERSION, VersionAction,
};
use spectra_rt::BoxFuture;
use spectra_secret::FakeStore;
use spectra_servicekit::link::Link;

use super::fake::{Fake, PASSWORD, USER};
use crate::account::Notifier;
use crate::engine::cmd::Nextcloudcmd;
use crate::http::system_transport;
use crate::service::{Dirs, Opts, serve};

const WAIT: Duration = Duration::from_secs(30);

#[derive(Default)]
struct Count(AtomicU32);

impl Notifier for Count {
    fn signin(&self) -> BoxFuture<'static, ()> {
        self.0.fetch_add(1, Ordering::SeqCst);
        Box::pin(async {})
    }
}

struct Running {
    t: tempfile::TempDir,
    fake: Fake,
    notes: Arc<Count>,
}

fn script(dir: &Path) -> PathBuf {
    let p = dir.join("nextcloudcmd");
    let log = dir.join("args");
    std::fs::write(
        &p,
        format!(
            "#!/bin/sh\necho \"$*\" >> \"{}\"\necho '#### Discovery end' >&2\n[ -n \"$NC_PASSWORD\" ] || exit 1\nexit 0\n",
            log.display()
        ),
    )
    .unwrap();
    std::fs::set_permissions(&p, std::os::unix::fs::PermissionsExt::from_mode(0o755)).unwrap();
    p
}

fn start() -> Running {
    let t = tempfile::tempdir().unwrap();
    let fake = Fake::start();
    fake.file("/Documents/report.odt", 42);
    let home = t.path().join("home");
    std::fs::create_dir_all(&home).unwrap();
    let cfg = parse_nextcloud_toml(&format!(
        "[sync]\ndebounce_secs = 0\n[[sync.folders]]\nlocal = \"{}\"\nremote = \"/Documents\"\nskip = [\"/Documents/Raw\"]\n",
        home.join("Documents").display()
    ))
    .unwrap();
    let notes = Arc::new(Count::default());
    let opts = Opts {
        socket: t.path().join("s"),
        dirs: Dirs {
            state: t.path().join("state/spectra/nextcloud"),
            shared_file: t.path().join("state/spectra/accounts.json"),
            state_home: t.path().join("state"),
            cache: t.path().join("cache"),
            home,
            trash: t.path().join("Trash"),
        },
        config: Some(cfg),
        engine: Arc::new(Nextcloudcmd {
            program: script(t.path()),
        }),
        http: system_transport(),
        secrets: Arc::new(FakeStore::default()),
        notifier: notes.clone(),
        poll: Duration::from_millis(20),
    };
    // Its own thread: serve waits on signals, which is not Send.
    std::thread::spawn(move || spectra_rt::block_on(serve(opts)));
    Running { t, fake, notes }
}

impl Running {
    fn docs(&self) -> PathBuf {
        self.t.path().join("home/Documents")
    }
}

async fn client(r: &Running) -> (Link, NextcloudState) {
    let sock = r.t.path().join("s");
    let mut link = None;
    for _ in 0..100 {
        if let Ok(l) = Link::connect(&sock).await {
            link = Some(l);
            break;
        }
        spectra_rt::time::sleep(Duration::from_millis(30)).await;
    }
    let mut link = link.expect("the service listens");
    let v = link
        .within(WAIT, |m: ServerMsg| match m {
            ServerMsg::Hello { version, .. } => Some(version),
            _ => None,
        })
        .await;
    assert_eq!(v, Some(VERSION));
    link.send(&ClientMsg::Hello {
        client: "test".into(),
    })
    .await
    .unwrap();
    let s = state_where(&mut link, |_| true).await;
    (link, s)
}

async fn state_where(l: &mut Link, ok: impl Fn(&NextcloudState) -> bool) -> NextcloudState {
    l.within(WAIT, |m: ServerMsg| match m {
        ServerMsg::State { state } if ok(&state) => Some(state),
        _ => None,
    })
    .await
    .expect("that state within WAIT")
}

/// Sends `m` and takes the first answer with its seq.
async fn ask(l: &mut Link, m: ClientMsg) -> ServerMsg {
    let seq = m.seq();
    l.send(&m).await.unwrap();
    l.within(WAIT, |r: ServerMsg| {
        let s = match &r {
            ServerMsg::Done { seq, .. }
            | ServerMsg::Link { seq, .. }
            | ServerMsg::Shares { seq, .. }
            | ServerMsg::Versions { seq, .. }
            | ServerMsg::Activity { seq, .. }
            | ServerMsg::Subfolders { seq, .. }
            | ServerMsg::SkipPreview { seq, .. }
            | ServerMsg::File { seq, .. }
            | ServerMsg::Log { seq, .. } => *seq,
            _ => return None,
        };
        (s == seq).then_some(r)
    })
    .await
    .expect("an answer")
}

fn ok(r: ServerMsg) {
    assert!(
        matches!(&r, ServerMsg::Done { error, .. } if error.is_empty()),
        "{r:?}"
    );
}

async fn signed_in(r: &Running) -> Link {
    let (mut l, s) = client(r).await;
    assert_eq!(s.state, PairState::Signin);
    r.fake.data.lock().unwrap().login_pending = 1;
    let m = ClientMsg::AccountAdd {
        seq: 1,
        form: AccountForm {
            url: r.fake.base.clone(),
            share: true,
        },
    };
    ok(ask(&mut l, m).await);
    let s = state_where(&mut l, |s| {
        s.signin.as_ref().is_some_and(|v| v.step == "browser")
    })
    .await;
    assert!(s.signin.unwrap().url.unwrap().contains("/login/v2/flow/"));
    let s = state_where(&mut l, |s| {
        s.folders.first().is_some_and(|f| f.last_sync.is_some())
    })
    .await;
    assert_eq!(s.account.unwrap().user, USER);
    l
}

#[spectra_rt::test]
async fn signs_in_then_syncs_and_follows_paths() {
    let r = start();
    let mut l = signed_in(&r).await;
    assert_eq!(
        r.notes.0.load(Ordering::SeqCst),
        1,
        "one at start (no account)"
    );
    let args = std::fs::read_to_string(r.t.path().join("args")).unwrap();
    assert!(!args.contains(PASSWORD));
    let docs = r.docs().display().to_string();
    let m = ClientMsg::Paths {
        seq: 2,
        dirs: vec![docs.clone(), "/elsewhere".into()],
    };
    l.send(&m).await.unwrap();
    std::fs::create_dir_all(r.docs().join("Notes")).unwrap();
    std::fs::write(r.docs().join("Notes/a.md"), "x").unwrap();
    let e = l
        .within(WAIT, |m: ServerMsg| match m {
            ServerMsg::Paths { dir, entries, .. } if dir == docs && !entries.is_empty() => {
                Some(entries)
            }
            _ => None,
        })
        .await
        .expect("a pushed paths");
    assert_eq!(e[0].name, "Notes");
    assert!(matches!(
        e[0].state,
        PathState::Pending | PathState::Syncing
    ));
}

#[spectra_rt::test]
async fn the_menus_calls() {
    let r = start();
    let mut l = signed_in(&r).await;
    let file = r.docs().join("report.odt").display().to_string();
    let t = || Target::local(file.clone());
    let ServerMsg::Link { url, .. } = ask(
        &mut l,
        ClientMsg::ShareLink {
            seq: 3,
            target: t(),
        },
    )
    .await
    else {
        panic!()
    };
    assert!(url.starts_with(&format!("{}/s/", r.fake.base)));
    // The existing link again, not a second one.
    let ServerMsg::Link { url: again, .. } = ask(
        &mut l,
        ClientMsg::ShareLink {
            seq: 4,
            target: t(),
        },
    )
    .await
    else {
        panic!()
    };
    assert_eq!(url, again);
    let m = ClientMsg::ShareOptions {
        seq: 5,
        target: t(),
        action: ShareAction::AddUser {
            user: "bob".into(),
            edit: false,
        },
    };
    let ServerMsg::Shares { shares, .. } = ask(&mut l, m).await else {
        panic!()
    };
    assert_eq!(shares.len(), 2);
    assert!(shares.iter().any(|s| s.with == "bob" && !s.can_edit()));
    let ServerMsg::Link { url, .. } = ask(
        &mut l,
        ClientMsg::InternalLink {
            seq: 6,
            target: t(),
        },
    )
    .await
    else {
        panic!()
    };
    assert_eq!(url, format!("{}/f/42", r.fake.base));
    r.fake.data.lock().unwrap().versions.insert(
        42,
        vec![(
            "1700".into(),
            "Wed, 09 Dec 2026 17:55:00 GMT".into(),
            3,
            "old".into(),
        )],
    );
    let m = ClientMsg::Versions {
        seq: 7,
        target: t(),
        action: VersionAction::Open { id: "1700".into() },
    };
    let ServerMsg::File { path, .. } = ask(&mut l, m).await else {
        panic!()
    };
    assert_eq!(std::fs::read_to_string(&path).unwrap(), "old");
    assert!(path.ends_with("report (1700).odt"));
    let m = ClientMsg::Activity {
        seq: 8,
        target: t(),
    };
    let ServerMsg::Activity {
        available, items, ..
    } = ask(&mut l, m).await
    else {
        panic!()
    };
    assert!(available && items.len() == 1);
    let ServerMsg::Link { url, .. } = ask(&mut l, ClientMsg::BrowseUrl { seq: 9 }).await else {
        panic!()
    };
    assert!(url.starts_with("dav://alice@127.0.0.1:"));
    // The add form browses the server.
    r.fake.dir("/Documents");
    r.fake.dir("/Documents/Notes");
    let m = ClientMsg::Subfolders {
        seq: 11,
        remote: "/Documents".into(),
    };
    let ServerMsg::Subfolders { remote, names, .. } = ask(&mut l, m).await else {
        panic!()
    };
    assert_eq!(
        (remote.as_str(), names),
        ("/Documents", vec!["Notes".to_string()])
    );
    let m = ClientMsg::ShareLink {
        seq: 10,
        target: Target::local("/not/synced"),
    };
    assert!(matches!(ask(&mut l, m).await, ServerMsg::Done { error, .. } if error == "not_synced"));
}

// The admin disabled the activity app: the call says so, and the account
// stops offering it (the menu hides "Activity…") without a restart.
#[spectra_rt::test]
async fn activity_gone_from_the_server_is_hidden() {
    let r = start();
    let mut l = signed_in(&r).await;
    l.send(&ClientMsg::Status { seq: 2 }).await.unwrap();
    state_where(&mut l, |s| s.account.as_ref().is_some_and(|a| a.activity)).await;
    r.fake.data.lock().unwrap().activity_app = false;
    let file = r.docs().join("report.odt").display().to_string();
    let m = ClientMsg::Activity {
        seq: 3,
        target: Target::local(file),
    };
    let ServerMsg::Activity { available, .. } = ask(&mut l, m).await else {
        panic!()
    };
    assert!(!available);
    state_where(&mut l, |s| s.account.as_ref().is_some_and(|a| !a.activity)).await;
}

#[spectra_rt::test]
async fn folders_added_paused_and_conflicts_kept() {
    let r = start();
    let mut l = signed_in(&r).await;
    let m = ClientMsg::AddFolder {
        seq: 2,
        remote: "/Archive".into(),
        local: None,
    };
    ok(ask(&mut l, m).await);
    let s = state_where(&mut l, |s| s.folders.len() == 2).await;
    let added = s.folders.iter().find(|f| f.source == "app").unwrap();
    assert!(added.id.ends_with("home/Nextcloud/Archive"));
    let id = added.id.clone();
    ok(ask(
        &mut l,
        ClientMsg::Pause {
            seq: 3,
            folder: Some(id.clone()),
        },
    )
    .await);
    state_where(&mut l, |s| s.folders.iter().any(|f| f.id == id && f.paused)).await;
    ok(ask(&mut l, ClientMsg::RemoveFolder { seq: 4, folder: id }).await);
    state_where(&mut l, |s| s.folders.len() == 1).await;

    let d = r.docs();
    std::fs::write(d.join("budget.ods"), "theirs").unwrap();
    let copy = d.join("budget (conflicted copy 2026-12-10 101512).ods");
    std::fs::write(&copy, "mine").unwrap();
    let m = ClientMsg::ResolveConflict {
        seq: 5,
        path: d.join("budget.ods").display().to_string(),
        keep: Keep::Mine,
    };
    ok(ask(&mut l, m).await);
    assert_eq!(
        std::fs::read_to_string(d.join("budget.ods")).unwrap(),
        "mine"
    );
    assert!(!copy.exists());
    assert!(r.t.path().join("Trash/files/budget.ods").exists());
    std::fs::write(&copy, "mine again").unwrap();
    let m = ClientMsg::ResolveConflict {
        seq: 6,
        path: copy.display().to_string(),
        keep: Keep::Both,
    };
    ok(ask(&mut l, m).await);
    assert!(d.join("budget (alice, 2026-12-10).ods").exists());
}

// "Show log" and `spectra-nextcloud log`: the last run's lines, only for
// a folder pair.
#[spectra_rt::test]
async fn a_folders_last_run_log() {
    let r = start();
    let mut l = signed_in(&r).await;
    let folder = r.docs().display().to_string();
    let m = ClientMsg::Log {
        seq: 2,
        folder: folder.clone(),
    };
    match ask(&mut l, m).await {
        ServerMsg::Log {
            folder: f, lines, ..
        } => {
            assert_eq!(f, folder);
            assert_eq!(lines, ["#### Discovery end"]);
        }
        other => panic!("{other:?}"),
    }
    let m = ClientMsg::Log {
        seq: 3,
        folder: "/elsewhere".into(),
    };
    assert!(matches!(ask(&mut l, m).await, ServerMsg::Done { error, .. } if error == "no_folder"));
}

// "Skip this file" and "Un-skip": kept in the app's state, shown on the
// folder; never a path outside the pair.
#[spectra_rt::test]
async fn a_file_skipped_here_and_back() {
    let r = start();
    let mut l = signed_in(&r).await;
    let folder = r.docs().display().to_string();
    let m = ClientMsg::SkipFile {
        seq: 2,
        folder: folder.clone(),
        path: "games/a.vx2".into(),
    };
    ok(ask(&mut l, m).await);
    state_where(&mut l, |s| s.folders[0].skipped == ["games/a.vx2"]).await;
    let bad = ClientMsg::SkipFile {
        seq: 3,
        folder: folder.clone(),
        path: "../x".into(),
    };
    assert!(matches!(ask(&mut l, bad).await, ServerMsg::Done { error, .. } if error == "bad_path"));
    let m = ClientMsg::UnskipFile {
        seq: 4,
        folder,
        path: "games/a.vx2".into(),
    };
    ok(ask(&mut l, m).await);
    state_where(&mut l, |s| s.folders[0].skipped.is_empty()).await;
}

// "Choose what to sync": a subfolder skipped here beside the config's
// (locked), what its local copy holds, and synced again.
#[spectra_rt::test]
async fn a_folder_skipped_here_and_back() {
    let r = start();
    let mut l = signed_in(&r).await;
    let folder = r.docs().display().to_string();
    let fam = r.docs().join("Family");
    std::fs::create_dir_all(fam.join("2019")).unwrap();
    let old = std::time::SystemTime::UNIX_EPOCH + Duration::from_secs(1_700_000_000);
    let new = std::time::SystemTime::now() + Duration::from_secs(60);
    for (p, t) in [("a.jpg", old), ("2019/b.jpg", old), ("new.txt", new)] {
        let f = std::fs::File::create(fam.join(p)).unwrap();
        f.set_len(100).unwrap();
        f.set_modified(t).unwrap();
    }
    state_where(&mut l, |s| s.folders[0].last_sync.is_some()).await;
    let m = ClientMsg::SkipPreview {
        seq: 2,
        folder: folder.clone(),
        path: "/Documents/Family".into(),
    };
    match ask(&mut l, m).await {
        ServerMsg::SkipPreview {
            path,
            files,
            bytes,
            only_here,
            ..
        } => assert_eq!(
            (path.as_str(), files, bytes, only_here),
            ("Family", 3, 300, 1)
        ),
        other => panic!("{other:?}"),
    }
    let m = ClientMsg::SkipFolder {
        seq: 3,
        folder: folder.clone(),
        path: "Family".into(),
    };
    ok(ask(&mut l, m).await);
    let s = state_where(&mut l, |s| s.folders[0].skipped_folders.len() == 2).await;
    let v: Vec<_> = (s.folders[0].skipped_folders.iter())
        .map(|f| (f.path.as_str(), f.source.as_str()))
        .collect();
    assert_eq!(v, [("Raw", "config"), ("Family", "app")]);
    for (path, err) in [
        ("/Other/x", "bad_path"),
        ("../x", "bad_path"),
        ("Raw", "in_config"),
    ] {
        let m = ClientMsg::UnskipFolder {
            seq: 4,
            folder: folder.clone(),
            path: path.into(),
        };
        assert!(
            matches!(ask(&mut l, m).await, ServerMsg::Done { error, .. } if error == err),
            "{path}"
        );
    }
    let m = ClientMsg::UnskipFolder {
        seq: 5,
        folder,
        path: "Family".into(),
    };
    ok(ask(&mut l, m).await);
    state_where(&mut l, |s| s.folders[0].skipped_folders.len() == 1).await;
}
