//! The "Sign in" notification and the one for a file skipped (the server
//! can't deliver it; org.freedesktop.Notifications). Their
//! action opens this app's window, because the user clicked it; nothing
//! opens otherwise. The window opens the login page only on the user's
//! press there.

use std::collections::HashMap;
use std::num::NonZeroUsize;
use std::sync::Arc;

use spectra_rt::BoxFuture;
use spectra_rt::stream::StreamExt;
use zbus::message::Type as MsgType;
use zbus::{Connection, MatchRule, MessageStream};

use crate::account::Notifier;

const NAME: &str = "org.freedesktop.Notifications";
const PATH: &str = "/org/freedesktop/Notifications";

pub struct Desktop {
    /// Opens the window (the action's click).
    pub open: Arc<dyn Fn() + Send + Sync>,
}

/// One notification; its action (`key`, `label`) opens the window.
async fn show(
    open: Arc<dyn Fn() + Send + Sync>,
    summary: &str,
    body: &str,
    (key, label): (&str, &str),
) -> zbus::Result<()> {
    let conn = Connection::session().await?;
    let rule = MatchRule::builder()
        .msg_type(MsgType::Signal)
        .interface(NAME)
        .path(PATH)
        .build()?;
    let mut signals = MessageStream::for_match_rule(rule, &conn, NonZeroUsize::new(16)).await?;
    let hints: HashMap<&str, zbus::Variant<'_>> =
        HashMap::from([("desktop-entry", zbus::Variant::from("spectra-nextcloud"))]);
    let reply = conn
        .call_method(
            Some(NAME),
            PATH,
            Some(NAME),
            "Notify",
            &(
                "Nextcloud",
                0u32,
                "cloud",
                summary,
                body,
                vec![key, label],
                hints,
                0i32,
            ),
        )
        .await?;
    let id: u32 = reply.body().deserialize()?;
    while let Some(Ok(m)) = signals.next().await {
        let member = m.header().member().map(|n| n.as_str().to_owned());
        match member.as_deref() {
            Some("ActionInvoked") => {
                if let Ok((n, action)) = m.body().deserialize::<(u32, String)>()
                    && n == id
                    && action == key
                {
                    open();
                    return Ok(());
                }
            }
            Some("NotificationClosed")
                if m.body()
                    .deserialize::<(u32, u32)>()
                    .is_ok_and(|(n, _)| n == id) =>
            {
                return Ok(());
            }
            _ => {}
        }
    }
    Ok(())
}

impl Notifier for Desktop {
    fn signin(&self) -> BoxFuture<'static, ()> {
        let open = self.open.clone();
        Box::pin(async move {
            let r = show(
                open,
                "Nextcloud needs you to sign in",
                "Nothing syncs until you sign in again. Your files stay as they are.",
                ("signin", "Sign in"),
            )
            .await;
            if let Err(e) = r {
                eprintln!("nextcloud: no notification ({e})");
            }
        })
    }

    fn skipped(&self, name: String) -> BoxFuture<'static, ()> {
        let open = self.open.clone();
        Box::pin(async move {
            let r = show(
                open,
                &format!("Skipping {name}: the server can't deliver it"),
                "The rest of the folder syncs. Un-skip it in the Nextcloud window once the server is repaired.",
                ("open", "Open"),
            )
            .await;
            if let Err(e) = r {
                eprintln!("nextcloud: no notification ({e})");
            }
        })
    }
}

/// Opens the window: `<this binary> app open`, detached.
pub fn open_window() {
    let Ok(me) = std::env::current_exe() else {
        return;
    };
    let r = std::process::Command::new(me)
        .args(["app", "open"])
        .stdin(std::process::Stdio::null())
        .spawn();
    match r {
        // `app open` returns at once; reaped on a thread.
        Ok(mut c) => drop(std::thread::spawn(move || c.wait())),
        Err(e) => eprintln!("nextcloud: could not open the window ({e})"),
    }
}
