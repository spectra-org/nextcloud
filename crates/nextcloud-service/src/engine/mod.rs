//! The sync engine (SE1): one task that keeps every folder pair and runs
//! nextcloudcmd for them, one run at a time per pair. A run starts when a
//! local change settled (`watch`, debounced), on the timer (`poll`), when the
//! server said something changed (notify_push), or on Sync now; never
//! without a login. After each run: the conflicts by name (`scan`), the
//! errors and progress from the log as a best effort (`log`), the shares
//! from the server, and on a failure one authenticated call that tells a
//! refused login from a network error.

pub mod cmd;
pub mod files;
pub mod log;
pub mod pair;
mod run;
pub use run::log_path;
pub mod scan;
pub mod skip;
pub mod watch;

use std::collections::BTreeMap;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

use spectra_nextcloud_core::model::FolderState;
use spectra_rt::sync::mpsc::{self, UnboundedReceiver, UnboundedSender};
use spectra_rt::sync::watch as w;
use spectra_rt::time::{Instant, sleep_until};

use crate::http::Transport;
use crate::nc::CallError;
use cmd::{Engine, Outcome};
use files::Files;
use pair::{Pair, PairCfg};
use watch::Seen;

/// `[sync]` as the engine takes it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SyncCfg {
    pub enable: bool,
    pub poll: Duration,
    pub debounce: Duration,
    pub hidden: bool,
    pub exclude: Vec<String>,
}

/// The account's login; `Debug` leaves the password out.
#[derive(Clone, PartialEq, Eq)]
pub struct Creds {
    pub base: String,
    pub user: String,
    pub password: String,
}

impl std::fmt::Debug for Creds {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "Creds({:?}, {:?}, <hidden>)", self.base, self.user)
    }
}

/// Everything the engine runs with; sent again on any change.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Setup {
    pub pairs: Vec<PairCfg>,
    pub sync: SyncCfg,
    pub creds: Option<Creds>,
}

pub enum Msg {
    Setup(Setup),
    Seen(Seen),
    /// The server said a file changed (notify_push).
    Remote,
    SyncNow(Option<String>),
    Progress {
        id: String,
        generation: u64,
        done: u32,
    },
    /// The run's log says the sync journal is held.
    Held {
        id: String,
        generation: u64,
    },
    Finished {
        id: String,
        generation: u64,
        result: std::io::Result<Outcome>,
        failed: Vec<String>,
        /// Skipped folders this run linked into the trash first.
        trashed: Vec<String>,
        /// Its log said the sync journal is held.
        held: bool,
    },
    Checked {
        id: String,
        result: Result<(), CallError>,
    },
    Scanned {
        id: String,
        conflicts: std::collections::BTreeSet<String>,
    },
    /// The server's shared paths (the user's own and shared with them).
    Shared(Vec<String>),
}

/// Skips a file of a pair (pair id, file relative to it).
pub type SkipFile = Box<dyn Fn(&str, &str) + Send + Sync>;
/// Skipped folders whose local copy is in the trash (pair id, folders).
pub type Trashed = Box<dyn Fn(&str, Vec<String>) + Send + Sync>;

pub struct Ctx {
    pub engine: Arc<dyn Engine>,
    pub http: Transport,
    /// The state dir: each pair's confdir, the exclude list, the run logs.
    pub dir: PathBuf,
    /// The server refused the app password.
    pub refused: Box<dyn Fn() + Send + Sync>,
    /// Skip this file of this pair from now on (pair id, file relative to
    /// it): the server could not deliver it twice in a row.
    pub skip: SkipFile,
    /// The home trash (`$XDG_DATA_HOME/Trash`).
    pub trash: PathBuf,
    /// A good run applied these folders' skip: their local copy is in the
    /// trash, not to be put there again.
    pub trashed: Trashed,
}

#[derive(Clone)]
pub struct Handle {
    pub tx: UnboundedSender<Msg>,
    pub folders: w::Receiver<Vec<FolderState>>,
    pub files: w::Receiver<Arc<Vec<Files>>>,
}

impl Handle {
    pub fn send(&self, m: Msg) {
        let _ = self.tx.send(m);
    }
}

struct Actor {
    ctx: Ctx,
    tx: UnboundedSender<Msg>,
    setup: Setup,
    pairs: BTreeMap<String, Pair>,
    /// The server refused the login: nothing runs until a new one.
    refused: bool,
    watcher: Option<spectra_rt::JoinHandle<()>>,
    /// notify_push is quiet until then (our own uploads come back as changes).
    quiet_until: Instant,
    folders: w::Sender<Vec<FolderState>>,
    files: w::Sender<Arc<Vec<Files>>>,
}

pub fn spawn(ctx: Ctx, setup: Setup) -> Handle {
    let (tx, rx) = mpsc::unbounded_channel();
    let (folders, folders_rx) = w::channel(Vec::new());
    let (files, files_rx) = w::channel(Arc::new(Vec::new()));
    let mut a = Actor {
        ctx,
        tx: tx.clone(),
        setup: Setup {
            pairs: Vec::new(),
            sync: setup.sync.clone(),
            creds: None,
        },
        pairs: BTreeMap::new(),
        refused: false,
        watcher: None,
        quiet_until: Instant::now(),
        folders,
        files,
    };
    a.apply(setup);
    spectra_rt::spawn(a.serve(rx));
    Handle {
        tx,
        folders: folders_rx,
        files: files_rx,
    }
}

impl Actor {
    fn signed_in(&self) -> bool {
        self.setup.creds.is_some() && !self.refused
    }

    async fn serve(mut self, mut rx: UnboundedReceiver<Msg>) {
        loop {
            self.schedule();
            self.publish();
            let wake = self.next_wake();
            let m = match wake {
                Some(t) => spectra_rt::select! {
                    m = rx.recv() => Some(m),
                    () = sleep_until(t) => None,
                },
                None => Some(rx.recv().await),
            };
            match m {
                None => continue,
                Some(None) => break,
                Some(Some(m)) => self.on(m),
            }
        }
        for p in self.pairs.values_mut() {
            p.stop();
        }
        if let Some(w) = self.watcher.take() {
            w.abort();
        }
    }

    fn on(&mut self, m: Msg) {
        let now = Instant::now();
        match m {
            Msg::Setup(s) => self.apply(s),
            Msg::Seen(Seen::Changed { pair, rel }) => {
                let debounce = self.setup.sync.debounce;
                if let Some(p) = self.pairs.get_mut(&pair) {
                    if p.running.is_some() {
                        p.during.insert(rel);
                    } else {
                        p.files.pending.insert(rel);
                        p.due = Some(now + debounce);
                    }
                }
            }
            Msg::Seen(Seen::Overflow { pair }) => {
                if let Some(p) = self.pairs.get_mut(&pair) {
                    p.remote_changed = true;
                    p.due = Some(now + self.setup.sync.debounce);
                }
            }
            Msg::Remote => {
                // During a run or just after it this may be our own upload's
                // echo, or a real change: one run after the quiet time (a
                // running pair runs again when it ends), never dropped.
                let at = now.max(self.quiet_until);
                for p in self.pairs.values_mut() {
                    p.remote_changed = true;
                    p.due = Some(p.due.map_or(at, |d| d.min(at)));
                }
            }
            Msg::SyncNow(id) => {
                for p in self.pairs.values_mut() {
                    if id.as_ref().is_none_or(|i| *i == p.cfg.id) {
                        p.due = Some(now);
                    }
                }
            }
            Msg::Progress {
                id,
                generation,
                done,
            } => {
                if let Some(p) = self.pairs.get_mut(&id)
                    && p.generation == generation
                    && let Some(pr) = &mut p.progress
                {
                    pr.files_done = done;
                }
            }
            Msg::Held { id, generation } => {
                if let Some(p) = self.pairs.get_mut(&id)
                    && p.generation == generation
                    && p.running.is_some()
                {
                    p.warning = Some(log::fail::other_client_warning());
                }
            }
            Msg::Finished {
                id,
                generation,
                result,
                failed,
                trashed,
                held,
            } => self.finished(&id, generation, result, failed, trashed, held),
            Msg::Checked { id, result } => self.checked(&id, result),
            Msg::Scanned { id, conflicts } => {
                if let Some(p) = self.pairs.get_mut(&id) {
                    p.files.conflicts = conflicts;
                }
            }
            Msg::Shared(paths) => {
                for p in self.pairs.values_mut() {
                    p.files.shared = run::shared_in(&p.cfg.remote, &paths);
                }
            }
        }
    }

    /// A new setup: pairs added, kept or dropped by id; a new login lets
    /// everything run again.
    fn apply(&mut self, s: Setup) {
        let now = Instant::now();
        if s.creds != self.setup.creds {
            self.refused = false;
            for p in self.pairs.values_mut() {
                p.stop();
                p.due = Some(now);
            }
        }
        let roots_before: Vec<_> = self.pairs.keys().cloned().collect();
        let mut next = BTreeMap::new();
        for cfg in &s.pairs {
            let p = match self.pairs.remove(&cfg.id) {
                Some(mut p) => {
                    if cfg.paused && !p.cfg.paused {
                        p.stop();
                    }
                    // A new skip list takes effect on a run.
                    let list = run::unsynced_list;
                    if !cfg.paused && (p.cfg.paused || list(cfg) != list(&p.cfg)) {
                        p.due = Some(now);
                    }
                    p.cfg = cfg.clone();
                    p
                }
                None => Pair::new(cfg.clone(), now),
            };
            next.insert(cfg.id.clone(), p);
        }
        for p in self.pairs.values_mut() {
            p.stop();
        }
        self.pairs = next;
        let roots_now: Vec<_> = self.pairs.keys().cloned().collect();
        let watch_again = roots_now != roots_before
            || s.sync.hidden != self.setup.sync.hidden
            || s.sync.enable != self.setup.sync.enable
            || self.watcher.is_none();
        self.setup = s;
        if !self.setup.sync.enable {
            for p in self.pairs.values_mut() {
                p.stop();
            }
        }
        if watch_again {
            self.watch();
        }
    }

    fn watch(&mut self) {
        if let Some(w) = self.watcher.take() {
            w.abort();
        }
        if !self.setup.sync.enable || self.pairs.is_empty() {
            return;
        }
        let roots: Vec<_> = self
            .pairs
            .values()
            .map(|p| (p.cfg.id.clone(), p.cfg.root.clone()))
            .collect();
        // A run makes the folder anyway; watching needs it now.
        for (_, root) in &roots {
            let _ = std::fs::create_dir_all(root);
        }
        let (stx, mut srx) = mpsc::unbounded_channel();
        let tx = self.tx.clone();
        let hidden = self.setup.sync.hidden;
        self.watcher = Some(spectra_rt::spawn(async move {
            let fwd = async move {
                while let Some(s) = srx.recv().await {
                    if tx.send(Msg::Seen(s)).is_err() {
                        return;
                    }
                }
            };
            spectra_rt::future::zip(watch::run(roots, hidden, stx), fwd).await;
        }));
    }

    fn next_wake(&self) -> Option<Instant> {
        if !self.setup.sync.enable || !self.signed_in() {
            return None;
        }
        self.pairs
            .values()
            .filter(|p| p.running.is_none() && !p.cfg.paused)
            .map(|p| p.due.map_or(p.next_poll, |d| d.min(p.next_poll)))
            .min()
    }

    fn schedule(&mut self) {
        if !self.setup.sync.enable || !self.signed_in() {
            return;
        }
        let now = Instant::now();
        let ids: Vec<String> = self
            .pairs
            .values()
            .filter(|p| p.running.is_none() && !p.cfg.paused)
            .filter(|p| p.due.is_some_and(|d| d <= now) || p.next_poll <= now)
            .map(|p| p.cfg.id.clone())
            .collect();
        for id in ids {
            self.start(&id);
        }
    }

    fn publish(&self) {
        let signed = self.signed_in();
        let folders: Vec<_> = self.pairs.values().map(|p| p.view(signed)).collect();
        self.folders.send_if_modified(|f| {
            let changed = *f != folders;
            if changed {
                *f = folders;
            }
            changed
        });
        let files: Vec<_> = self.pairs.values().map(|p| p.files.clone()).collect();
        self.files.send_if_modified(|f| {
            let changed = **f != files;
            if changed {
                *f = Arc::new(files);
            }
            changed
        });
    }
}

#[cfg(test)]
mod tests;
