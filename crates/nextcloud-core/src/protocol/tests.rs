use super::*;
use crate::model::{FolderState, PairState, PathState, SkippedFolder};

fn read(s: &str) -> ClientMsg {
    serde_json::from_str(s).unwrap()
}

#[test]
fn commands_read_with_defaults() {
    assert_eq!(
        read(r#"{"type":"hello"}"#),
        ClientMsg::Hello {
            client: String::new()
        }
    );
    let m = read(r#"{"type":"sync_now","seq":3}"#);
    assert_eq!(
        m,
        ClientMsg::SyncNow {
            seq: 3,
            folder: None
        }
    );
    assert_eq!(m.seq(), 3);
    assert_eq!(
        read(r#"{"type":"share_link","seq":1,"path":"/h/Documents/a.odt"}"#),
        ClientMsg::ShareLink {
            seq: 1,
            target: Target::local("/h/Documents/a.odt")
        }
    );
    assert_eq!(
        read(r#"{"type":"share_options","seq":2,"remote":"/Archive"}"#),
        ClientMsg::ShareOptions {
            seq: 2,
            target: Target::remote("/Archive"),
            action: ShareAction::List
        }
    );
    assert_eq!(
        read(
            r#"{"type":"share_options","seq":2,"path":"/x","action":{"do":"add_user","user":"bob","edit":true}}"#
        ),
        ClientMsg::ShareOptions {
            seq: 2,
            target: Target::local("/x"),
            action: ShareAction::AddUser {
                user: "bob".into(),
                edit: true
            }
        }
    );
    assert_eq!(
        read(r#"{"type":"versions","seq":5,"path":"/x","action":{"do":"restore","id":"1700"}}"#),
        ClientMsg::Versions {
            seq: 5,
            target: Target::local("/x"),
            action: VersionAction::Restore { id: "1700".into() }
        }
    );
    assert_eq!(
        read(r#"{"type":"resolve_conflict","seq":6,"path":"/x","keep":"both"}"#),
        ClientMsg::ResolveConflict {
            seq: 6,
            path: "/x".into(),
            keep: Keep::Both
        }
    );
    // The share box is on unless the form says otherwise.
    let ClientMsg::AccountAdd { form, .. } =
        read(r#"{"type":"account_add","form":{"url":"https://c.example"}}"#)
    else {
        panic!()
    };
    assert!(form.share);
}

#[test]
fn a_link_password_stays_out_of_debug() {
    let a = ShareAction::CreateLink {
        password: Some("hunter2".into()),
        expires: None,
    };
    assert!(!format!("{a:?}").contains("hunter2"));
}

#[test]
fn state_and_paths_on_the_wire() {
    let s = ServerMsg::State {
        state: NextcloudState {
            state: PairState::Syncing,
            enabled: true,
            folders: vec![FolderState {
                id: "/h/Documents".into(),
                state: PairState::Syncing,
                ..Default::default()
            }],
            ..Default::default()
        },
    };
    let j = serde_json::to_value(&s).unwrap();
    assert_eq!(j["type"], "state");
    assert_eq!(j["state"]["state"], "syncing");
    assert_eq!(j["state"]["folders"][0]["state"], "syncing");
    assert!(j["state"].get("account").is_none());
    assert_eq!(serde_json::from_value::<ServerMsg>(j).unwrap(), s);

    let p = ServerMsg::Paths {
        dir: "/h/Documents".into(),
        folder: "/h/Documents".into(),
        entries: vec![PathEntry {
            name: "Notes".into(),
            state: PathState::Syncing,
            shared: false,
        }],
    };
    let j = serde_json::to_string(&p).unwrap();
    assert_eq!(
        j,
        r#"{"type":"paths","dir":"/h/Documents","folder":"/h/Documents","entries":[{"name":"Notes","state":"syncing","shared":false}]}"#
    );
    assert_eq!(
        serde_json::to_string(&ServerMsg::done(4, Ok(()))).unwrap(),
        r#"{"type":"done","seq":4}"#
    );
}

#[test]
fn subfolders_on_the_wire() {
    let m = read(r#"{"type":"subfolders","seq":6,"remote":"/Photos"}"#);
    assert_eq!(
        m,
        ClientMsg::Subfolders {
            seq: 6,
            remote: "/Photos".into()
        }
    );
    assert_eq!(m.seq(), 6);
    // The root when none is given.
    assert_eq!(
        read(r#"{"type":"subfolders","seq":1}"#),
        ClientMsg::Subfolders {
            seq: 1,
            remote: String::new()
        }
    );
    let a = ServerMsg::Subfolders {
        seq: 6,
        remote: "/Photos".into(),
        names: vec!["2025".into(), "2026".into()],
        sizes: vec![38_100, 12_900],
    };
    assert_eq!(
        serde_json::to_string(&a).unwrap(),
        r#"{"type":"subfolders","seq":6,"remote":"/Photos","names":["2025","2026"],"sizes":[38100,12900]}"#
    );
    // An older service's answer, without sizes.
    let old: ServerMsg = serde_json::from_str(
        r#"{"type":"subfolders","seq":6,"remote":"/Photos","names":["2025"]}"#,
    )
    .unwrap();
    assert!(matches!(old, ServerMsg::Subfolders { sizes, .. } if sizes.is_empty()));
}

#[test]
fn skipped_folders_on_the_wire() {
    let m = read(r#"{"type":"skip_folder","seq":7,"folder":"/h/Pictures","path":"2025/Family"}"#);
    assert_eq!(
        m,
        ClientMsg::SkipFolder {
            seq: 7,
            folder: "/h/Pictures".into(),
            path: "2025/Family".into()
        }
    );
    assert_eq!(m.seq(), 7);
    let u = read(r#"{"type":"unskip_folder","seq":8,"folder":"/h/Pictures","path":"/Photos/W"}"#);
    assert_eq!(u.seq(), 8);
    let p = read(r#"{"type":"skip_preview","seq":9,"folder":"/h/Pictures","path":"Raw"}"#);
    assert_eq!(p.seq(), 9);
    let a = ServerMsg::SkipPreview {
        seq: 9,
        folder: "/h/Pictures".into(),
        path: "Raw".into(),
        files: 12,
        bytes: 4096,
        only_here: 3,
    };
    assert_eq!(
        serde_json::to_string(&a).unwrap(),
        r#"{"type":"skip_preview","seq":9,"folder":"/h/Pictures","path":"Raw","files":12,"bytes":4096,"only_here":3}"#
    );
    let f = FolderState {
        skipped_folders: vec![
            SkippedFolder {
                path: "Raw".into(),
                source: "config".into(),
            },
            SkippedFolder {
                path: "W".into(),
                source: "app".into(),
            },
        ],
        ..Default::default()
    };
    let j = serde_json::to_string(&f).unwrap();
    assert!(
        j.contains(
            r#""skipped_folders":[{"path":"Raw","source":"config"},{"path":"W","source":"app"}]"#
        ),
        "{j}"
    );
    // None skipped: left out.
    let none = serde_json::to_string(&FolderState::default()).unwrap();
    assert!(!none.contains("skipped_folders"));
}
