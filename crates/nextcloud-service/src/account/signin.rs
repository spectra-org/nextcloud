//! Signing in (Login Flow v2, the kit's `LoginV2`), keeping the sign-in
//! (as the shared account, or this app's own), and signing out everywhere.

use std::sync::Arc;

use spectra_accounts::flow::login_v2::{LoginV2, Post, Reply};
use spectra_accounts::flow::share::keep_shared;
use spectra_accounts::flow::{FlowError, Form, Purpose, SignedIn, run};
use spectra_accounts::shared;
use spectra_accounts::store::{self, Stored};
use spectra_accounts::wire::SignInView;
use spectra_nextcloud_core::config::KIND;

use super::{APP, Actor, Msg};
use crate::http::{NetError, Request, Transport};
use crate::nc::ocs;

/// The login flow's POSTs through the service's HTTP port.
fn post(http: Transport) -> Post {
    Arc::new(move |url: String, body: String| {
        let http = http.clone();
        Box::pin(async move {
            let r = http(Request::new("POST", url).body("application/x-www-form-urlencoded", body))
                .await
                .map_err(|e| match e {
                    NetError::Timeout => "timeout",
                    NetError::Network(k) => k,
                })?;
            Ok(Reply {
                status: r.status,
                body: r.text(),
            })
        })
    })
}

impl Actor {
    /// Starts a sign-in at `url`; the one before is cancelled. The login
    /// page comes back in `signin.url` for the window to open.
    pub(super) fn add(&mut self, url: &str, share: bool) -> Result<(), String> {
        if url.trim().is_empty() {
            return Err("bad_url".into());
        }
        self.round += 1;
        let round = self.round;
        let name = self
            .found
            .as_ref()
            .map(|f| f.acc.name.clone())
            .unwrap_or_else(|| KIND.into());
        let mut form = Form {
            kind: KIND.into(),
            name: name.clone(),
            purpose: Purpose::Login,
            ..Default::default()
        };
        form.fields.insert("url".into(), url.trim().into());
        let poll = self.ctx.poll;
        let flow = Arc::new(LoginV2 {
            post: post(self.ctx.http.clone()),
            sleep: Arc::new(move |_| Box::pin(spectra_rt::time::sleep(poll))),
        });
        let (a, b) = (self.tx.clone(), self.tx.clone());
        let r = run::start(
            flow,
            form,
            round,
            move |r, s| {
                let _ = a.send(Msg::Step(r, s));
            },
            move |r, out| {
                let _ = b.send(Msg::Done(r, out));
            },
        );
        self.signin = Some(r.view.clone());
        self.running = Some((r, share));
        Ok(())
    }

    pub(super) async fn done(&mut self, round: u64, out: Result<SignedIn, FlowError>) {
        if round != self.round {
            return;
        }
        let Some((r, share)) = self.running.take() else {
            return;
        };
        let mut form = Form {
            kind: KIND.into(),
            name: r.view.account.clone(),
            ..Default::default()
        };
        let kept = match out {
            Err(e) => Err(e.0),
            Ok(signed) => {
                if let Some(u) = signed.fields.get("url").and_then(|v| v.as_str()) {
                    form.fields.insert("url".into(), u.into());
                }
                self.keep(&form, &signed, share).await
            }
        };
        let step = match kept {
            Ok(()) => {
                eprintln!("nextcloud: signed in");
                spectra_accounts::flow::Step::Done {
                    server: Some("Nextcloud".into()),
                }
            }
            Err(kind) => {
                eprintln!("nextcloud: sign-in failed: {kind}");
                spectra_accounts::flow::Step::Error { kind: kind.into() }
            }
        };
        let mut v = r.view.clone();
        v.apply(&step);
        self.signin = Some(v);
        // A new login: say it again if it ever stops working.
        self.notified = false;
        self.reload().await;
    }

    async fn keep(&self, form: &Form, signed: &SignedIn, share: bool) -> Result<(), &'static str> {
        let app_file = self.ctx.dir.join(store::FILE);
        if share {
            return keep_shared(
                &app_file,
                &self.ctx.shared_file,
                &self.ctx.secrets,
                form,
                signed,
                None,
            )
            .await
            .map(|_| ());
        }
        let exists = store::load(&app_file, APP).find(&form.name).is_some();
        let add = (!exists).then(|| Stored {
            name: form.name.clone(),
            kind: KIND.into(),
            ..Default::default()
        });
        run::keep(APP, &app_file, &self.ctx.secrets, form, signed, add).await
    }

    /// Sign out everywhere: the app password revoked on the server and out
    /// of the keyring; the account out of the file it is in (a config one
    /// stays, signed out). The other apps using it are signed out too.
    pub(super) async fn logout(&mut self) -> Result<(), String> {
        let Some(f) = self.found.clone() else {
            return Err("no_account".into());
        };
        if f.acc.external() {
            return Err("not_keyring".into());
        }
        if let Some(nc) = self.nc()
            && let Err(e) = ocs::revoke(&nc).await
        {
            // Offline: the app password stays valid on the server; the
            // user can remove it there (Settings › Security).
            eprintln!("nextcloud: could not revoke the app password ({e})");
        }
        self.ctx
            .secrets
            .delete(&f.acc.secret_ref().key)
            .await
            .map_err(|_| "keyring")?;
        if f.shared {
            if !f.acc.managed() {
                shared::edit(&self.ctx.shared_file, |s| s.remove(&f.acc.name))
                    .map_err(|_| "store")?
                    .map_err(|e| e.to_string())?;
            }
        } else {
            store::edit(&self.ctx.dir.join(store::FILE), |s| s.remove(&f.acc.name))
                .map_err(|_| "store")?;
        }
        self.signin = None::<SignInView>;
        // Signed out on purpose: no "sign in" notification for it.
        self.notified = true;
        self.reload().await;
        Ok(())
    }
}
