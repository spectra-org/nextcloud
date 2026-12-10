//! The engine against a fake nextcloudcmd (a shell script) and the fake
//! Nextcloud: triggers, one run at a time, conflicts, a refused login.

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicU32, Ordering};
use std::time::Duration;

use spectra_nextcloud_core::model::{FolderState, PairState};

use super::cmd::Nextcloudcmd;
use super::pair::PairCfg;
use super::{Creds, Ctx, Handle, Msg, Setup, SyncCfg, spawn};
use crate::http::system_transport;
use crate::tests::fake::{Fake, PASSWORD, USER};

/// A nextcloudcmd that logs its arguments and whether it got the password,
/// then does what files in its dir say: `fail` (exit 1), `slow` (2 s),
/// `conflict` (makes a conflict copy), else syncs one file and exits 0.
fn fake_cmd(dir: &Path) -> PathBuf {
    let d = dir.display();
    let script = format!(
        r#"#!/bin/sh
for a; do local_dir="$server"; server="$a"; done
echo "$*" >> "{d}/args"
[ "$NC_PASSWORD" = "{PASSWORD}" ] && [ "$NC_USER" = "{USER}" ] && echo yes >> "{d}/env"
[ -e "{d}/slow" ] && sleep 2
echo '[ info nextcloud.sync.propagator ]: Completed propagation of "a.md" by OCC::PropagateUploadFileNG(0x1) with status OCC::SyncFileItem::Success result: ""' >&2
if [ -e "{d}/conflict" ]; then
  echo mine > "$local_dir/budget (conflicted copy 2026-12-10 101512).ods"
  echo theirs > "$local_dir/budget.ods"
fi
[ -e "{d}/fail" ] && exit 1
exit 0
"#
    );
    let p = dir.join("nextcloudcmd");
    std::fs::write(&p, script).unwrap();
    std::fs::set_permissions(&p, std::os::unix::fs::PermissionsExt::from_mode(0o755)).unwrap();
    p
}

struct Rig {
    t: tempfile::TempDir,
    fake: Fake,
    h: Handle,
    refused: Arc<AtomicU32>,
}

fn pair(root: &Path, paused: bool) -> PairCfg {
    PairCfg {
        id: root.display().to_string(),
        local: root.display().to_string(),
        root: root.to_path_buf(),
        remote: "/Documents".into(),
        skip: vec![],
        source: "config",
        paused,
    }
}

fn setup(t: &Path, fake: &Fake, pairs: Vec<PairCfg>) -> Setup {
    let _ = t;
    Setup {
        pairs,
        sync: SyncCfg {
            enable: true,
            poll: Duration::from_secs(3600),
            debounce: Duration::from_millis(100),
            hidden: false,
            exclude: vec!["*.tmp".into()],
        },
        creds: Some(Creds {
            base: fake.base.clone(),
            user: USER.into(),
            password: PASSWORD.into(),
        }),
    }
}

fn rig(paused: bool) -> Rig {
    let t = tempfile::tempdir().unwrap();
    std::fs::create_dir_all(t.path().join("bin")).unwrap();
    let fake = Fake::start();
    let refused = Arc::new(AtomicU32::new(0));
    let r = refused.clone();
    let ctx = Ctx {
        engine: Arc::new(Nextcloudcmd {
            program: fake_cmd(&t.path().join("bin")),
        }),
        http: system_transport(),
        dir: t.path().join("state"),
        refused: Box::new(move || {
            r.fetch_add(1, Ordering::SeqCst);
        }),
    };
    let root = t.path().join("Documents");
    let h = spawn(ctx, setup(t.path(), &fake, vec![pair(&root, paused)]));
    Rig {
        t,
        fake,
        h,
        refused,
    }
}

impl Rig {
    fn bin(&self, f: &str) -> PathBuf {
        self.t.path().join("bin").join(f)
    }
    fn root(&self) -> PathBuf {
        self.t.path().join("Documents")
    }
    fn runs(&self) -> usize {
        std::fs::read_to_string(self.bin("args"))
            .map(|s| s.lines().count())
            .unwrap_or(0)
    }
    async fn folder_where(&self, ok: impl Fn(&FolderState) -> bool) -> FolderState {
        let mut rx = self.h.folders.clone();
        let wait = async {
            loop {
                if let Some(f) = rx.borrow_and_update().first().filter(|f| ok(f)) {
                    return f.clone();
                }
                rx.changed().await.unwrap();
            }
        };
        let r = spectra_rt::time::timeout(Duration::from_secs(5), wait).await;
        r.unwrap_or_else(|_| panic!("no such state; now {:?}", rx.borrow().first()))
    }
}

#[spectra_rt::test]
async fn a_run_at_start_with_the_password_in_the_environment() {
    let r = rig(false);
    let f = r.folder_where(|f| f.last_sync.is_some()).await;
    assert_eq!(f.state, PairState::Idle);
    assert_eq!(r.runs(), 1);
    let args = std::fs::read_to_string(r.bin("args")).unwrap();
    assert!(!args.contains(PASSWORD), "{args}");
    assert!(args.starts_with("--non-interactive --confdir "), "{args}");
    assert!(args.contains("--exclude ") && args.contains("--path /Documents "));
    assert!(args.trim_end().ends_with(&r.fake.base));
    assert_eq!(std::fs::read_to_string(r.bin("env")).unwrap(), "yes\n");
    assert!(r.root().is_dir(), "the local folder is made");
}

#[spectra_rt::test]
async fn a_local_change_settles_then_runs() {
    let r = rig(false);
    r.folder_where(|f| f.last_sync.is_some()).await;
    spectra_rt::time::sleep(Duration::from_millis(200)).await;
    std::fs::write(r.root().join("note.md"), "x").unwrap();
    r.folder_where(|f| f.state == PairState::Pending && f.pending == 1)
        .await;
    let files = r.h.files.borrow().clone();
    assert_eq!(files[0].entries("")[0].name, "note.md");
    r.folder_where(|f| f.state == PairState::Idle && f.pending == 0)
        .await;
    assert_eq!(r.runs(), 2);
}

#[spectra_rt::test]
async fn one_run_at_a_time() {
    let r = rig(false);
    std::fs::write(r.bin("slow"), "").unwrap();
    r.h.send(Msg::SyncNow(None));
    r.folder_where(|f| f.state == PairState::Syncing).await;
    for _ in 0..3 {
        r.h.send(Msg::SyncNow(None));
        r.h.send(Msg::Remote);
    }
    spectra_rt::time::sleep(Duration::from_millis(300)).await;
    assert_eq!(r.runs(), 1);
}

#[spectra_rt::test]
async fn conflicts_are_found_by_name() {
    let r = rig(false);
    std::fs::write(r.bin("conflict"), "").unwrap();
    let f = r.folder_where(|f| f.state == PairState::Conflict).await;
    assert_eq!(
        f.conflicts,
        ["budget (conflicted copy 2026-12-10 101512).ods"]
    );
}

#[spectra_rt::test]
async fn a_refused_login_stops_everything_and_says_so_once() {
    let r = rig(false);
    r.folder_where(|f| f.last_sync.is_some()).await;
    std::fs::write(r.bin("fail"), "").unwrap();
    r.fake.data.lock().unwrap().password = "revoked-elsewhere".into();
    r.h.send(Msg::SyncNow(None));
    r.folder_where(|f| f.state == PairState::Signin).await;
    assert_eq!(r.refused.load(Ordering::SeqCst), 1);
    let n = r.runs();
    r.h.send(Msg::SyncNow(None));
    spectra_rt::time::sleep(Duration::from_millis(300)).await;
    assert_eq!(r.runs(), n, "no run without a login");
}

#[spectra_rt::test]
async fn a_failed_run_keeps_the_changes_pending() {
    let r = rig(false);
    r.folder_where(|f| f.last_sync.is_some()).await;
    std::fs::write(r.bin("fail"), "").unwrap();
    std::fs::write(r.root().join("draft.md"), "x").unwrap();
    let f = r
        .folder_where(|f| f.state == PairState::Error && f.pending == 1)
        .await;
    assert_eq!(f.error.as_deref(), Some("failed"));
    assert_eq!(r.refused.load(Ordering::SeqCst), 0);
}

#[spectra_rt::test]
async fn a_paused_pair_never_runs() {
    let r = rig(true);
    r.folder_where(|f| f.state == PairState::Paused).await;
    r.h.send(Msg::SyncNow(None));
    spectra_rt::time::sleep(Duration::from_millis(300)).await;
    assert_eq!(r.runs(), 0);
    // Resumed: it runs.
    let mut s = setup(r.t.path(), &r.fake, vec![pair(&r.root(), false)]);
    s.sync.debounce = Duration::from_millis(100);
    r.h.send(Msg::Setup(s));
    r.folder_where(|f| f.last_sync.is_some()).await;
}

#[spectra_rt::test]
async fn the_server_says_what_is_shared() {
    let r = rig(false);
    {
        let mut d = r.fake.data.lock().unwrap();
        d.shares
            .push(serde_json::json!({"id": "1", "share_type": 3, "path": "/Documents/report.odt"}));
    }
    r.folder_where(|f| f.last_sync.is_some()).await;
    let mut rx = r.h.files.clone();
    let wait = async {
        loop {
            if rx.borrow_and_update()[0].shared.contains("report.odt") {
                return;
            }
            rx.changed().await.unwrap();
        }
    };
    spectra_rt::time::timeout(Duration::from_secs(5), wait)
        .await
        .expect("shared from the server");
    let e = r.h.files.borrow()[0].entries("");
    assert!(e.iter().any(|x| x.name == "report.odt" && x.shared));
}

/// The skip list nextcloudcmd got on its last run (`None`: no list).
fn last_unsynced(r: &Rig) -> Option<String> {
    let args = std::fs::read_to_string(r.bin("args")).unwrap();
    let last = args.lines().last().unwrap().to_string();
    let f = last.split("--unsyncedfolders ").nth(1)?.split(' ').next()?;
    Some(std::fs::read_to_string(f).unwrap())
}

// nextcloudcmd keeps the journal's selective-sync list when it gets none or
// an empty one (cmd.cpp's selectiveSyncFixup runs only for a non-empty
// list): un-skipping must still hand it a list, without the folder.
#[spectra_rt::test]
async fn a_skip_change_runs_and_unskipping_clears_the_list() {
    let r = rig(false);
    r.folder_where(|f| f.last_sync.is_some()).await;
    let mut cfg = pair(&r.root(), false);
    cfg.skip = vec!["/Documents/Raw".into()];
    let s = setup(r.t.path(), &r.fake, vec![cfg.clone()]);
    r.h.send(Msg::Setup(s));
    r.folder_where(|f| f.last_sync.is_some() && f.state == PairState::Idle)
        .await;
    let wait = async {
        while r.runs() < 2 {
            spectra_rt::time::sleep(Duration::from_millis(50)).await;
        }
    };
    spectra_rt::time::timeout(Duration::from_secs(5), wait)
        .await
        .expect("a skip change starts a run");
    assert_eq!(last_unsynced(&r).as_deref(), Some("Raw/\n"));
    cfg.skip.clear();
    r.h.send(Msg::Setup(setup(r.t.path(), &r.fake, vec![cfg])));
    let wait = async {
        while r.runs() < 3 {
            spectra_rt::time::sleep(Duration::from_millis(50)).await;
        }
    };
    spectra_rt::time::timeout(Duration::from_secs(5), wait)
        .await
        .expect("un-skipping starts a run");
    let list = last_unsynced(&r).expect("a list, so the old one is replaced");
    assert!(!list.contains("Raw/"), "{list}");
    assert!(!list.trim().is_empty() && !list.trim_start().starts_with('#'));
}

// A proxy before a stopped PHP (or maintenance mode) answers 502/503/504:
// the server is unreachable, as when the host is down.
#[spectra_rt::test]
async fn a_gateway_error_is_offline() {
    let r = rig(false);
    r.folder_where(|f| f.last_sync.is_some()).await;
    std::fs::write(r.bin("fail"), "").unwrap();
    for status in [502, 503, 504] {
        r.fake.data.lock().unwrap().down = Some(status);
        r.h.send(Msg::SyncNow(None));
        let f = r
            .folder_where(|f| f.error.as_deref() == Some("offline"))
            .await;
        assert_eq!(f.state, PairState::Error, "{status}");
        r.fake.data.lock().unwrap().down = None;
        std::fs::remove_file(r.bin("fail")).unwrap();
        r.h.send(Msg::SyncNow(None));
        r.folder_where(|f| f.state == PairState::Idle).await;
        std::fs::write(r.bin("fail"), "").unwrap();
    }
    assert_eq!(r.refused.load(Ordering::SeqCst), 0);
}

// notify_push right after a run (or during one) may be our own upload's
// echo or a real change on the server: it must not be dropped, else the
// change waits for the poll (minutes).
#[spectra_rt::test]
async fn a_server_change_right_after_a_run_still_runs() {
    let r = rig(false);
    r.folder_where(|f| f.last_sync.is_some()).await;
    r.h.send(Msg::Remote);
    let wait = async {
        while r.runs() < 2 {
            spectra_rt::time::sleep(Duration::from_millis(50)).await;
        }
    };
    spectra_rt::time::timeout(Duration::from_secs(8), wait)
        .await
        .expect("a run after the quiet time");
    // And once: no loop.
    spectra_rt::time::sleep(Duration::from_secs(1)).await;
    assert_eq!(r.runs(), 2);
}
