//! `spectra-nextcloud serve`: one service per session on the socket. It
//! runs the engine and the account part, puts their parts together into
//! the state every client gets, reloads the config when it changes, and
//! answers its clients (`client`, `commands`, `calls`).

mod calls;
mod client;
mod commands;
pub mod notify;
mod skip;

use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use spectra_nextcloud_core::config::{self, Config};
use spectra_nextcloud_core::model::NextcloudState;
use spectra_nextcloud_core::paths::{self, env};
use spectra_nextcloud_core::protocol::{ServerMsg, VERSION};
use spectra_rt::sync::{Notify, watch};
use spectra_secret::SecretStore;

use crate::account::{self, Notifier};
use crate::engine::cmd::Engine;
use crate::engine::{self, Setup, SyncCfg};
use crate::http::Transport;
use crate::nc::Nc;
use crate::store;

/// Where the service keeps and finds things (tests: temp dirs).
#[derive(Clone, Debug)]
pub struct Dirs {
    /// `<state>/spectra/nextcloud`.
    pub state: PathBuf,
    /// `<state>/spectra/accounts.json`.
    pub shared_file: PathBuf,
    /// `<state>` (the other apps' accounts, for "Used by").
    pub state_home: PathBuf,
    /// Copies of versions opened.
    pub cache: PathBuf,
    pub home: PathBuf,
    /// The trash (`$XDG_DATA_HOME/Trash`).
    pub trash: PathBuf,
}

impl Dirs {
    pub fn from_env() -> anyhow::Result<Self> {
        use anyhow::Context;
        let state = paths::state_dir(&env).context("no state dir (HOME unset)")?;
        let home = paths::home(&env).context("HOME is unset")?;
        let data = std::env::var_os("XDG_DATA_HOME")
            .filter(|d| !d.is_empty())
            .map(PathBuf::from)
            .unwrap_or_else(|| home.join(".local/share"));
        Ok(Self {
            shared_file: spectra_accounts::shared::beside(&state),
            state_home: state
                .parent()
                .and_then(|p| p.parent())
                .map(PathBuf::from)
                .unwrap_or_else(|| state.clone()),
            cache: paths::cache_dir(&env).context("no cache dir")?,
            trash: data.join("Trash"),
            home,
            state,
        })
    }
}

pub struct Opts {
    pub socket: PathBuf,
    pub dirs: Dirs,
    /// A fixed config (tests); `None`: as the user set it, reloaded on change.
    pub config: Option<Config>,
    pub engine: Arc<dyn Engine>,
    pub http: Transport,
    pub secrets: Arc<dyn SecretStore>,
    pub notifier: Arc<dyn Notifier>,
    /// Login Flow v2's poll interval.
    pub poll: Duration,
}

pub struct Hub {
    pub engine: engine::Handle,
    pub account: account::Handle,
    pub state: watch::Sender<NextcloudState>,
    pub hello: ServerMsg,
    pub stop: Notify,
    /// True once the service stops: clients get `bye`.
    pub bye: watch::Sender<bool>,
    pub dirs: Dirs,
    pub http: Transport,
    cfg: Mutex<Config>,
    fixed: bool,
}

impl Hub {
    pub fn config(&self) -> Config {
        self.cfg.lock().unwrap().clone()
    }

    /// The account's server calls; `signin` without a usable login.
    pub fn nc(&self) -> Result<Nc, String> {
        let c = self.account.out.borrow().creds.clone().ok_or("signin")?;
        Ok(Nc::new(&c.base, &c.user, &c.password, self.http.clone()))
    }

    /// The engine's setup from the config, the app's state and the login.
    pub fn setup(&self) -> Setup {
        let cfg = self.config();
        let st = store::load(&self.dirs.state);
        Setup {
            pairs: store::pairs(&cfg, &st, &self.dirs.home),
            sync: SyncCfg {
                enable: cfg.sync.enable,
                poll: Duration::from_secs(cfg.sync.poll_secs),
                debounce: Duration::from_secs(cfg.sync.debounce_secs),
                hidden: cfg.sync.hidden,
                exclude: cfg.sync.exclude.clone(),
            },
            creds: self.account.out.borrow().creds.clone(),
        }
    }

    /// The pairs, the config or the login changed.
    pub fn reload(&self) {
        self.engine.send(engine::Msg::Setup(self.setup()));
    }

    fn read_config(&self) -> Option<Config> {
        if self.fixed {
            return None;
        }
        match config::load(&config::source(&env)) {
            Ok(c) => Some(c),
            Err(e) => {
                eprintln!("nextcloud: {e:#}; the config before stays");
                None
            }
        }
    }
}

fn load_config() -> Config {
    config::load(&config::source(&env)).unwrap_or_else(|e| {
        eprintln!("nextcloud: {e:#}; the defaults instead");
        Config::default()
    })
}

pub async fn serve(o: Opts) -> anyhow::Result<()> {
    let Some(bound) = spectra_servicekit::socket::claim(&o.socket, Duration::from_secs(2)).await?
    else {
        eprintln!("nextcloud: one is already running ({})", o.socket.display());
        return Ok(());
    };
    std::fs::create_dir_all(&o.dirs.state)?;
    let fixed = o.config.is_some();
    let cfg = o.config.unwrap_or_else(load_config);
    let (etx, erx) = spectra_rt::sync::mpsc::unbounded_channel::<engine::Msg>();
    let to_engine = etx.clone();
    let notifier = o.notifier.clone();
    let (skip_tx, skip_rx) = spectra_rt::sync::mpsc::unbounded_channel::<(String, String)>();
    let state_dir = o.dirs.state.clone();
    let acc = account::spawn(
        account::Ctx {
            dir: o.dirs.state.clone(),
            shared_file: o.dirs.shared_file.clone(),
            state_home: o.dirs.state_home.clone(),
            secrets: o.secrets,
            http: o.http.clone(),
            notifier: o.notifier,
            remote: Arc::new(move || {
                let _ = to_engine.send(engine::Msg::Remote);
            }),
            poll: o.poll,
        },
        cfg.clone(),
    );
    let refused = acc.tx.clone();
    let eng = engine::spawn(
        engine::Ctx {
            engine: o.engine,
            http: o.http.clone(),
            dir: o.dirs.state.clone(),
            refused: Box::new(move || {
                let _ = refused.send(account::Msg::Refused);
            }),
            skip: Box::new(move |id, file| {
                let _ = skip_tx.send((id.to_string(), file.to_string()));
            }),
            trash: o.dirs.trash.clone(),
            // Only the marker changes: the pairs' lists stay, no reload.
            trashed: Box::new(move |id, rels| {
                if let Err(e) = store::trashed(&state_dir, id, &rels) {
                    eprintln!("nextcloud: could not save the state: {e}");
                }
            }),
        },
        Setup {
            pairs: Vec::new(),
            sync: SyncCfg {
                enable: false,
                poll: Duration::from_secs(cfg.sync.poll_secs),
                debounce: Duration::from_secs(cfg.sync.debounce_secs),
                hidden: cfg.sync.hidden,
                exclude: Vec::new(),
            },
            creds: None,
        },
    );
    // The account's notify_push goes to the engine's own queue.
    spectra_rt::spawn(forward(erx, eng.tx.clone()));
    let me = spectra_nextcloud_core::launch::Build::running();
    let (state, _) = watch::channel(NextcloudState::default());
    let hub = Arc::new(Hub {
        engine: eng,
        account: acc,
        state,
        hello: ServerMsg::Hello {
            version: VERSION,
            pid: std::process::id(),
            build: me.id,
        },
        stop: Notify::new(),
        bye: watch::channel(false).0,
        dirs: o.dirs,
        http: o.http,
        cfg: Mutex::new(cfg),
        fixed,
    });
    hub.reload();
    eprintln!(
        "nextcloud: service {} on {}",
        std::process::id(),
        o.socket.display()
    );
    let composer = spectra_rt::spawn(compose(hub.clone()));
    let skipper = spectra_rt::spawn(auto_skip(hub.clone(), skip_rx, notifier));
    let watcher = spectra_rt::spawn(watch_config(hub.clone()));
    let (listener, release) = bound.into_parts();
    let server = spectra_rt::spawn(client::accept(listener, hub.clone()));
    let shutdown = spectra_servicekit::signal::shutdown()?;
    spectra_rt::future::or(shutdown, hub.stop.notified()).await;
    let _ = hub.state.send_replace(NextcloudState::default());
    hub.bye.send_replace(true);
    spectra_rt::time::sleep(Duration::from_millis(100)).await;
    release.release();
    server.abort();
    composer.abort();
    skipper.abort();
    watcher.abort();
    eprintln!("nextcloud: stopped");
    Ok(())
}

async fn forward(
    mut rx: spectra_rt::sync::mpsc::UnboundedReceiver<engine::Msg>,
    tx: spectra_rt::sync::mpsc::UnboundedSender<engine::Msg>,
) {
    while let Some(m) = rx.recv().await {
        let _ = tx.send(m);
    }
}

/// The state from the engine's folders and the account's part; a new login
/// goes to the engine.
async fn compose(hub: Arc<Hub>) {
    let mut folders = hub.engine.folders.clone();
    let mut acc = hub.account.out.clone();
    let mut creds = None;
    loop {
        let a = acc.borrow_and_update().clone();
        if a.creds != creds {
            creds = a.creds.clone();
            hub.reload();
        }
        let mut s = NextcloudState {
            enabled: hub.config().sync.enable,
            account: a.info,
            signin: a.signin,
            folders: folders.borrow_and_update().clone(),
            decorations: hub.config().window.decorations.as_str().into(),
            ..Default::default()
        };
        s.state = s.overall();
        hub.state.send_if_modified(|o| {
            let changed = *o != s;
            if changed {
                *o = s;
            }
            changed
        });
        spectra_rt::select! {
            r = folders.changed() => if r.is_err() { return },
            r = acc.changed() => if r.is_err() { return },
        }
    }
}

/// A file the server could not deliver twice in a row: skipped here for
/// its pair (the rest syncs), one notification; the window un-skips it.
async fn auto_skip(
    hub: Arc<Hub>,
    mut rx: spectra_rt::sync::mpsc::UnboundedReceiver<(String, String)>,
    notifier: Arc<dyn Notifier>,
) {
    while let Some((id, file)) = rx.recv().await {
        if let Err(e) = store::skip_file(&hub.dirs.state, &id, &file, true) {
            eprintln!("nextcloud: could not skip a file: {e}");
            continue;
        }
        eprintln!("nextcloud: {id}: skipping a file the server can't deliver");
        hub.reload();
        let name = file.rsplit('/').next().unwrap_or(&file).to_string();
        spectra_rt::spawn(notifier.skipped(name));
    }
}

/// The config file changed: the engine and the account take it.
async fn watch_config(hub: Arc<Hub>) {
    if hub.fixed {
        return;
    }
    let mut w = spectra_servicekit::watch::Watch::new(config::source(&env), None);
    loop {
        spectra_rt::time::sleep(Duration::from_secs(2)).await;
        if w.tick(config::source(&env)).is_none() {
            continue;
        }
        let Some(c) = hub.read_config() else { continue };
        eprintln!("nextcloud: config changed");
        *hub.cfg.lock().unwrap() = c.clone();
        hub.account.send(account::Msg::Reload(Box::new(c)));
        hub.reload();
    }
}
