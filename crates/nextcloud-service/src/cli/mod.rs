//! The CLI: a client of the service like the window, the shell and Files
//! (it starts the service when none runs). `login` opens the browser, as
//! the user ran it; the service itself never does.

pub mod app;
mod print;

use std::path::PathBuf;
use std::time::Duration;

use anyhow::{Context, bail};
use spectra_nextcloud_core::launch;
use spectra_nextcloud_core::model::NextcloudState;
use spectra_nextcloud_core::paths::{self, env, expand};
use spectra_nextcloud_core::protocol::{AccountForm, ClientMsg, ServerMsg};
use spectra_servicekit::link::{Link, connect_or_start};

pub use print::{folders_text, status_text};

const WAIT: Duration = Duration::from_secs(30);
/// Login Flow v2 gives up after 20 minutes.
const LOGIN: Duration = Duration::from_secs(21 * 60);

pub fn socket() -> anyhow::Result<PathBuf> {
    paths::socket(&env).context("no XDG_RUNTIME_DIR (or SPECTRA_SOCKET)")
}

/// The service, started when none answers; the first state read.
pub async fn connect() -> anyhow::Result<(Link, NextcloudState)> {
    let sock = socket()?;
    let mut link = connect_or_start(&sock, || {
        let bin = launch::service_binary(&env, launch::own_dir().as_deref());
        let log = paths::state_dir(&env)
            .context("no state dir")?
            .join("service.log");
        launch::start_service(&env, &bin, &["serve"], &log)?;
        Ok(())
    })
    .await?;
    link.send(&ClientMsg::Hello {
        client: "cli".into(),
    })
    .await?;
    let state = link
        .until(|m: ServerMsg| match m {
            ServerMsg::State { state } => Some(state),
            _ => None,
        })
        .await?;
    Ok((link, state))
}

/// Sends `m` (seq 1) and waits for its `done`.
async fn command(link: &mut Link, m: ClientMsg) -> anyhow::Result<()> {
    link.send(&m).await?;
    let err = link
        .within(WAIT, |r: ServerMsg| match r {
            ServerMsg::Done { seq: 1, error } => Some(error),
            _ => None,
        })
        .await
        .context("no answer from the service")?;
    if !err.is_empty() {
        bail!("{err}");
    }
    Ok(())
}

/// A folder pair's id from what was typed (a path, `~/…`, or its name).
fn folder(arg: Option<&String>, s: &NextcloudState) -> anyhow::Result<Option<String>> {
    let Some(a) = arg.filter(|a| a.as_str() != "-") else {
        return Ok(None);
    };
    if let Some(f) = s.folders.iter().find(|f| f.name == *a || f.local == *a) {
        return Ok(Some(f.id.clone()));
    }
    let home = paths::home(&env).unwrap_or_default();
    let p = expand(a, &home);
    let p = std::path::absolute(&p).unwrap_or(p);
    let id = p.display().to_string();
    match s.folders.iter().find(|f| f.id == id) {
        Some(f) => Ok(Some(f.id.clone())),
        None => bail!("no folder pair {a} (spectra-nextcloud folders)"),
    }
}

pub async fn run(cmd: &str, args: &[String]) -> anyhow::Result<()> {
    let (mut link, state) = connect().await?;
    let seq = 1;
    let msg = match cmd {
        "status" => {
            if args.first().is_some_and(|a| a == "--json") {
                println!("{}", serde_json::to_string(&state)?);
            } else {
                print!("{}", status_text(&state));
            }
            return Ok(());
        }
        "folders" => {
            print!("{}", folders_text(&state));
            return Ok(());
        }
        "watch" => loop {
            let m: ServerMsg = link.until(Some).await?;
            println!("{}", serde_json::to_string(&m)?);
            if m == ServerMsg::Bye {
                return Ok(());
            }
        },
        "quit" => return link.send(&ClientMsg::Quit).await,
        "sync" => ClientMsg::SyncNow {
            seq,
            folder: folder(args.first(), &state)?,
        },
        "pause" => ClientMsg::Pause {
            seq,
            folder: folder(args.first(), &state)?,
        },
        "resume" => ClientMsg::Resume {
            seq,
            folder: folder(args.first(), &state)?,
        },
        "add" => ClientMsg::AddFolder {
            seq,
            remote: args.first().context("add <remote> [local]")?.clone(),
            local: args.get(1).cloned(),
        },
        "remove" => ClientMsg::RemoveFolder {
            seq,
            folder: folder(args.first(), &state)?.context("remove <folder>")?,
        },
        "log" => {
            let folder = folder(args.first(), &state)?.context("log <folder>")?;
            link.send(&ClientMsg::Log { seq, folder }).await?;
            let lines = link
                .within(WAIT, |r: ServerMsg| match r {
                    ServerMsg::Log { seq: 1, lines, .. } => Some(Ok(lines)),
                    ServerMsg::Done { seq: 1, error } => Some(Err(error)),
                    _ => None,
                })
                .await
                .context("no answer from the service")?
                .map_err(|e| anyhow::anyhow!("{e}"))?;
            if lines.is_empty() {
                println!("No run yet.");
            }
            for l in lines {
                println!("{l}");
            }
            return Ok(());
        }
        "skip" | "unskip" => {
            let folder = folder(args.first(), &state)?.context("skip <folder> <path>")?;
            let path = args.get(1).context("skip <folder> <path>")?.clone();
            let is_dir = is_folder(&mut link, &state, &folder, &path, cmd == "skip").await;
            match (cmd == "skip", is_dir) {
                (true, true) => ClientMsg::SkipFolder { seq, folder, path },
                (false, true) => ClientMsg::UnskipFolder { seq, folder, path },
                (true, false) => ClientMsg::SkipFile { seq, folder, path },
                (false, false) => ClientMsg::UnskipFile { seq, folder, path },
            }
        }
        "logout" => ClientMsg::AccountLogout {
            seq,
            account: String::new(),
        },
        "login" => return login(&mut link, &state, args).await,
        _ => bail!("unknown command {cmd} (spectra-nextcloud help)"),
    };
    command(&mut link, msg).await
}

/// Whether `skip`/`unskip` names a folder: one skipped already, a folder
/// here, or (to skip) one the server lists; else a file.
async fn is_folder(link: &mut Link, s: &NextcloudState, id: &str, path: &str, skip: bool) -> bool {
    let Some(f) = s.folders.iter().find(|f| f.id == id) else {
        return false;
    };
    let Some(rel) = crate::engine::pair::relative(&f.remote, path) else {
        return false;
    };
    if f.skipped_folders.iter().any(|d| d.path == rel) {
        return true;
    }
    if !skip {
        return false;
    }
    if std::path::Path::new(id).join(&rel).is_dir() {
        return true;
    }
    let (parent, name) = rel.rsplit_once('/').unwrap_or(("", &rel));
    let remote = format!("{}/{parent}", f.remote.trim_end_matches('/'));
    let m = ClientMsg::Subfolders { seq: 2, remote };
    if link.send(&m).await.is_err() {
        return false;
    }
    link.within(WAIT, |r: ServerMsg| match r {
        ServerMsg::Subfolders { seq: 2, names, .. } => Some(names.iter().any(|n| n == name)),
        ServerMsg::Done { seq: 2, .. } => Some(false),
        _ => None,
    })
    .await
    .unwrap_or(false)
}

/// Login Flow v2: the service starts it, this prints the page and opens it
/// in the browser (the user ran this), then waits for the approval.
async fn login(link: &mut Link, s: &NextcloudState, args: &[String]) -> anyhow::Result<()> {
    let keep_here = args.iter().any(|a| a == "--this-app-only");
    let url = args
        .iter()
        .find(|a| !a.starts_with("--"))
        .cloned()
        .or_else(|| s.account.as_ref().map(|a| a.view.url.clone()))
        .context("login <server address>")?;
    command(
        link,
        ClientMsg::AccountAdd {
            seq: 1,
            form: AccountForm {
                url,
                share: !keep_here,
            },
        },
    )
    .await?;
    let mut opened = false;
    let end = link
        .within(LOGIN, |m: ServerMsg| {
            let ServerMsg::State { state } = m else {
                return None;
            };
            let v = state.signin?;
            match v.step.as_str() {
                "browser" if !opened => {
                    let page = v.url.unwrap_or_default();
                    println!(
                        "Sign in on your server's page (opening it in your browser):\n  {page}"
                    );
                    let _ = std::process::Command::new("xdg-open")
                        .arg(&page)
                        .stdin(std::process::Stdio::null())
                        .stdout(std::process::Stdio::null())
                        .stderr(std::process::Stdio::null())
                        .status();
                    opened = true;
                    None
                }
                "done" => Some(Ok(())),
                "error" => Some(Err(v.error.unwrap_or_default())),
                _ => None,
            }
        })
        .await
        .context("no sign-in within 20 minutes")?;
    match end {
        Ok(()) => {
            println!("Signed in.");
            Ok(())
        }
        Err(e) => bail!("sign-in failed: {e}"),
    }
}
