//! The Nextcloud account (174 NC1/NA1): this app owns the shared one
//! (`<state>/spectra/accounts.json`, the app password in the keyring at
//! `spectra/<name>` or a config's `password_file`). A sign-in the user
//! kept to this app ("Let my other apps use this account" off) lives in the
//! app's own `accounts.json` (keyring `nextcloud/<name>`).
//!
//! One task holds it: at start the config's declared account goes into
//! the shared file; the password is read, the server asked who we are
//! (that call tells a refused password from a network error) and what it
//! has (notify_push, activity). Sign-in is Login Flow v2: the login page
//! is only handed to the window (it opens it on the user's press); this
//! service never opens a browser or a window. Without a usable login the
//! state is `signin` with at most one notification per session.

mod signin;

use std::path::PathBuf;
use std::sync::Arc;

use spectra_accounts::flow::run::Run;
use spectra_accounts::flow::{FlowError, SignedIn, Step};
use spectra_accounts::shared::{self, Shared};
use spectra_accounts::wire::{AccountView, SignInView};
use spectra_accounts::{Login, store};
use spectra_nextcloud_core::config::{Config, KIND, MANAGED_BY};
use spectra_nextcloud_core::model::AccountInfo;
use spectra_rt::BoxFuture;
use spectra_rt::sync::mpsc::{self, UnboundedReceiver, UnboundedSender};
use spectra_rt::sync::{oneshot, watch};
use spectra_secret::{SecretError, SecretStore};

use crate::engine::Creds;
use crate::http::Transport;
use crate::nc::{CallError, Nc, ocs};

/// The other Spectra apps that may use the shared account ("Used by").
pub const APPS: &[&str] = &["calendar", "files", "contacts", "music", "home", "vault"];
/// This app's keyring prefix for a sign-in it keeps to itself.
pub const APP: &str = "nextcloud";

/// The one "Sign in" notification (a port: tests count, the service asks
/// the notification server).
pub trait Notifier: Send + Sync {
    fn signin(&self) -> BoxFuture<'static, ()>;
    /// Once per file: the server could not deliver `name`, it is skipped now.
    fn skipped(&self, name: String) -> BoxFuture<'static, ()> {
        let _ = name;
        Box::pin(async {})
    }
}

pub struct Ctx {
    /// The app's state dir (`<state>/spectra/nextcloud`).
    pub dir: PathBuf,
    /// `<state>/spectra/accounts.json`.
    pub shared_file: PathBuf,
    /// `<state>` (the other apps' files, for "Used by").
    pub state_home: PathBuf,
    pub secrets: Arc<dyn SecretStore>,
    pub http: Transport,
    pub notifier: Arc<dyn Notifier>,
    /// The server said a file changed (notify_push).
    pub remote: Arc<dyn Fn() + Send + Sync>,
    /// Login Flow v2's poll interval (tests: short).
    pub poll: std::time::Duration,
}

/// What the account part publishes.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Out {
    pub info: Option<AccountInfo>,
    pub signin: Option<SignInView>,
    pub creds: Option<Creds>,
}

pub type Reply = oneshot::Sender<Result<(), String>>;

pub enum Msg {
    Reload(Box<Config>),
    /// The engine's runs: the server refused the app password.
    Refused,
    Add {
        url: String,
        share: bool,
        done: Reply,
    },
    Again {
        done: Reply,
    },
    Cancel,
    Logout {
        done: Reply,
    },
    Step(u64, Step),
    Done(u64, Result<SignedIn, FlowError>),
    Server(Result<(ocs::User, ocs::Caps), CallError>),
    Push(bool),
    /// A call found the server's apps changed (activity): ask it again.
    Recheck,
}

#[derive(Clone)]
pub struct Handle {
    pub tx: UnboundedSender<Msg>,
    pub out: watch::Receiver<Out>,
}

impl Handle {
    pub fn send(&self, m: Msg) {
        let _ = self.tx.send(m);
    }

    /// Sends what `m` makes of a reply and waits for it.
    pub async fn ask(&self, m: impl FnOnce(Reply) -> Msg) -> Result<(), String> {
        let (tx, rx) = oneshot::channel();
        self.send(m(tx));
        rx.await.unwrap_or_else(|_| Err("stopped".into()))
    }
}

/// The account found: the shared one, else this app's own.
#[derive(Clone, Debug)]
pub(crate) struct Found {
    pub acc: Shared,
    pub shared: bool,
}

pub(crate) struct Actor {
    pub ctx: Ctx,
    pub tx: UnboundedSender<Msg>,
    pub cfg: Config,
    pub found: Option<Found>,
    pub login: Login,
    /// The keyring is locked: wait, no sign-in.
    pub keyring: bool,
    pub password: Option<String>,
    pub server: Option<(ocs::User, ocs::Caps)>,
    pub push_up: bool,
    pub push: Option<spectra_rt::JoinHandle<()>>,
    pub signin: Option<SignInView>,
    pub running: Option<(Run, bool)>,
    pub round: u64,
    pub notified: bool,
    pub out: watch::Sender<Out>,
}

pub fn spawn(ctx: Ctx, cfg: Config) -> Handle {
    let (tx, rx) = mpsc::unbounded_channel();
    let (out, out_rx) = watch::channel(Out::default());
    let a = Actor {
        ctx,
        tx: tx.clone(),
        cfg,
        found: None,
        login: Login::Needed,
        keyring: false,
        password: None,
        server: None,
        push_up: false,
        push: None,
        signin: None,
        running: None,
        round: 0,
        notified: false,
        out,
    };
    spectra_rt::spawn(a.serve(rx));
    Handle { tx, out: out_rx }
}

impl Actor {
    async fn serve(mut self, mut rx: UnboundedReceiver<Msg>) {
        self.reload().await;
        self.publish();
        while let Some(m) = rx.recv().await {
            match m {
                Msg::Reload(c) => {
                    self.cfg = *c;
                    self.reload().await;
                }
                Msg::Refused => self.refused(),
                Msg::Add { url, share, done } => {
                    let _ = done.send(self.add(&url, share));
                }
                Msg::Again { done } => {
                    let r = match self.found.clone() {
                        Some(f) if f.acc.external() => Err("not_keyring".into()),
                        Some(f) => self.add(&f.acc.url, f.shared),
                        None => Err("no_account".into()),
                    };
                    let _ = done.send(r);
                }
                Msg::Cancel => {
                    self.running = None;
                    self.signin = None;
                }
                Msg::Logout { done } => {
                    let r = self.logout().await;
                    let _ = done.send(r);
                }
                Msg::Step(r, s) => {
                    if r == self.round
                        && let Some(v) = &mut self.signin
                    {
                        v.apply(&s);
                    }
                }
                Msg::Done(r, out) => self.done(r, out).await,
                Msg::Server(r) => self.on_server(r),
                Msg::Push(up) => self.push_up = up,
                Msg::Recheck => self.check(),
            }
            self.publish();
        }
    }

    /// The config's account into the shared file, then the account and its
    /// password again.
    pub(crate) async fn reload(&mut self) {
        let declared = self.cfg.declared();
        let file = &self.ctx.shared_file;
        let mut sf = shared::load(file, APP);
        if sf.declare(&declared, MANAGED_BY)
            && let Err(e) = shared::edit(file, |s| s.declare(&declared, MANAGED_BY))
        {
            eprintln!("nextcloud: {}: {e}", file.display());
        }
        sf = shared::load(file, APP);
        let own = store::load(&self.ctx.dir.join(store::FILE), APP);
        let found = match sf.first(KIND) {
            Some(a) => Some(Found {
                acc: a.clone(),
                shared: true,
            }),
            None => own.added.iter().find(|a| a.kind == KIND).map(|a| {
                let s = |k: &str| a.fields.get(k).and_then(|v| v.as_str()).unwrap_or("");
                let mut acc = Shared::new(&a.name, KIND, s("url"), s("username"));
                acc.secret = spectra_accounts::secret::key(APP, &a.name);
                Found { acc, shared: false }
            }),
        };
        let same = |a: &Option<Found>, b: &Option<Found>| match (a, b) {
            (Some(a), Some(b)) => a.acc == b.acc,
            (None, None) => true,
            _ => false,
        };
        let changed = !same(&self.found, &found);
        self.found = found;
        self.keyring = false;
        let pw = match &self.found {
            Some(f) => f.acc.secret_ref().resolve(&self.ctx.secrets).await,
            None => Err(spectra_secret::PasswordError::Missing),
        };
        let before = self.password.clone();
        self.password = match pw {
            Ok(p) if !p.is_empty() => Some(p),
            Err(spectra_secret::PasswordError::Keyring(SecretError::Locked)) => {
                self.keyring = true;
                let (tx, secrets) = (self.tx.clone(), self.ctx.secrets.clone());
                let cfg = Box::new(self.cfg.clone());
                spectra_rt::spawn(async move {
                    secrets.wait_unlocked().await;
                    let _ = tx.send(Msg::Reload(cfg));
                });
                None
            }
            _ => None,
        };
        if changed || before != self.password {
            self.login = if self.password.is_some() {
                Login::Ok
            } else {
                Login::Needed
            };
            self.server = None;
            self.check();
        }
        if self.login != Login::Ok && !self.keyring && self.cfg.sync.enable {
            self.notify();
        }
    }

    /// Who we are on the server and what it has; then notify_push.
    fn check(&mut self) {
        if let Some(p) = self.push.take() {
            p.abort();
        }
        self.push_up = false;
        let Some(nc) = self.nc() else { return };
        let tx = self.tx.clone();
        spectra_rt::spawn(async move {
            let r = match ocs::user(&nc).await {
                Ok(u) => ocs::capabilities(&nc).await.map(|c| (u, c)),
                Err(e) => Err(e),
            };
            let _ = tx.send(Msg::Server(r));
        });
    }

    pub(crate) fn nc(&self) -> Option<Nc> {
        let f = self.found.as_ref()?;
        let p = self.password.as_ref()?;
        Some(Nc::new(&f.acc.url, &f.acc.user, p, self.ctx.http.clone()))
    }

    fn on_server(&mut self, r: Result<(ocs::User, ocs::Caps), CallError>) {
        match r {
            Ok((u, c)) => {
                if let (Some(url), Some(nc)) = (c.push.clone(), self.nc()) {
                    let tx = self.tx.clone();
                    let up: Arc<dyn Fn(bool) + Send + Sync> = Arc::new(move |b| {
                        let _ = tx.send(Msg::Push(b));
                    });
                    let remote = self.ctx.remote.clone();
                    self.push = Some(spectra_rt::spawn(crate::push::run(
                        url,
                        nc.auth.user.clone(),
                        nc.auth.password.clone(),
                        up,
                        remote,
                    )));
                }
                self.server = Some((u, c));
            }
            Err(CallError::Auth) => self.refused(),
            // Offline: the runs say so; asked again on the next reload.
            Err(_) => {}
        }
    }

    fn refused(&mut self) {
        if self.login == Login::Expired || self.found.is_none() {
            return;
        }
        self.login = Login::Expired;
        if let Some(p) = self.push.take() {
            p.abort();
        }
        self.notify();
    }

    fn notify(&mut self) {
        if self.notified {
            return;
        }
        self.notified = true;
        spectra_rt::spawn(self.ctx.notifier.signin());
    }

    fn publish(&self) {
        let creds = match (&self.found, &self.password, self.login) {
            (Some(f), Some(p), Login::Ok) => Some(Creds {
                base: f.acc.url.clone(),
                user: f.acc.user.clone(),
                password: p.clone(),
            }),
            _ => None,
        };
        let info = self.found.as_ref().map(|f| self.info(f));
        let out = Out {
            info,
            signin: self.signin.clone(),
            creds,
        };
        self.out.send_if_modified(|o| {
            let changed = *o != out;
            if changed {
                *o = out;
            }
            changed
        });
    }

    fn info(&self, f: &Found) -> AccountInfo {
        let a = &f.acc;
        let (user, caps) = match &self.server {
            Some((u, c)) => (Some(u), Some(c)),
            None => (None, None),
        };
        AccountInfo {
            view: AccountView {
                name: a.name.clone(),
                kind: KIND.into(),
                url: a.url.clone(),
                host: spectra_accounts::wire::host(&a.url),
                source: if a.managed() { "config" } else { "app" }.into(),
                locked: a.locked.clone(),
                managed_by: a.managed_by.clone(),
                login: self.login.as_str().into(),
                status: if self.keyring {
                    "keyring"
                } else if self.server.is_some() {
                    "ok"
                } else {
                    "connecting"
                }
                .into(),
                error: None,
                auth: if a.external() { "file" } else { "device" }.into(),
                shared: String::new(),
            },
            user: a.user.clone(),
            display_name: user
                .map(|u| u.display_name.clone())
                .filter(|d| !d.is_empty())
                .unwrap_or_else(|| a.display_name.clone()),
            used_by: if f.shared {
                shared::used_by(&self.ctx.state_home, &a.name, APPS)
            } else {
                Vec::new()
            },
            shared: f.shared,
            push: self.push_up,
            activity: caps.is_some_and(|c| c.activity),
            version: caps.map(|c| c.version.clone()).unwrap_or_default(),
            quota_used: user.and_then(|u| u.quota_used),
            quota_total: user.and_then(|u| u.quota_total),
        }
    }
}

#[cfg(test)]
mod tests;
