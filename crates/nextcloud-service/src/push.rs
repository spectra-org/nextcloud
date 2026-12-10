//! notify_push (an optional server app): its WebSocket from the server's
//! capabilities; the client sends the user, then the app password, and
//! gets `authenticated`; then `notify_file` (or, after `listen
//! notify_file_id`, `notify_file_id [ids]`) whenever a file changed. Each
//! one is a server change for the engine. Reconnects with a back-off; the
//! timer covers the gaps.

use std::io;
use std::pin::Pin;
use std::sync::Arc;
use std::task::{Context, Poll};
use std::time::Duration;

use async_tungstenite::tungstenite::Message;
use futures_rustls::TlsConnector;
use futures_rustls::client::TlsStream;
use futures_rustls::rustls::pki_types::ServerName;
use futures_rustls::rustls::{self, ClientConfig, RootCertStore};
use spectra_rt::io::{AsyncRead, AsyncWrite};
use spectra_rt::stream::StreamExt;
use spectra_rt::tcp::TcpStream;
use spectra_rt::time::timeout;

const WAIT: Duration = Duration::from_secs(15);

enum Stream {
    Plain(TcpStream),
    Tls(Box<TlsStream<TcpStream>>),
}

/// `ws(s)://host[:port]/path` → (tls, host, port).
fn parse(url: &str) -> Option<(bool, String, u16)> {
    let (tls, rest) = match url.split_once("://")? {
        ("wss", r) => (true, r),
        ("ws", r) => (false, r),
        _ => return None,
    };
    let auth = rest.split('/').next()?;
    let (host, port) = match auth.rsplit_once(':') {
        Some((h, p)) if !h.ends_with(']') || auth.starts_with('[') => {
            (h.trim_matches(['[', ']']).to_string(), p.parse().ok()?)
        }
        _ => (auth.to_string(), if tls { 443 } else { 80 }),
    };
    (!host.is_empty()).then_some((tls, host, port))
}

// ring is the provider this build has (as home's WebSocket); its post-quantum
// key exchange is aws-lc's only.
/// The system's CAs (`tls`), Mozilla's when it has none.
pub fn root_store(system: &[ureq::tls::Certificate<'static>]) -> RootCertStore {
    if system.is_empty() {
        return RootCertStore {
            roots: webpki_roots::TLS_SERVER_ROOTS.to_vec(),
        };
    }
    let mut roots = RootCertStore::empty();
    let ders = system
        .iter()
        .map(|c| rustls::pki_types::CertificateDer::from(c.der().to_vec()));
    roots.add_parsable_certificates(ders);
    roots
}

#[allow(deprecated)]
fn tls_config() -> Arc<ClientConfig> {
    let roots = root_store(crate::tls::system_roots());
    let provider = Arc::new(rustls::crypto::ring::default_provider());
    let config = ClientConfig::builder_with_provider(provider)
        .with_safe_default_protocol_versions()
        .expect("ring supports the default TLS versions")
        .with_root_certificates(roots)
        .with_no_client_auth();
    Arc::new(config)
}

async fn connect(url: &str) -> io::Result<Stream> {
    let (tls, host, port) = parse(url).ok_or_else(|| io::Error::other("bad push address"))?;
    let tcp = TcpStream::connect((host.as_str(), port)).await?;
    if !tls {
        return Ok(Stream::Plain(tcp));
    }
    let name = ServerName::try_from(host).map_err(io::Error::other)?;
    let s = TlsConnector::from(tls_config()).connect(name, tcp).await?;
    Ok(Stream::Tls(Box::new(s)))
}

/// Why a connection ended.
#[derive(Debug, PartialEq, Eq)]
pub enum End {
    /// The server refused the login: don't retry soon.
    Refused,
    Lost,
}

/// One connection: authenticates, then calls `changed` for every file
/// change and `up` once listening. Ends when the connection does.
pub async fn session(
    url: &str,
    user: &str,
    password: &str,
    up: &(dyn Fn(bool) + Send + Sync),
    changed: &(dyn Fn() + Send + Sync),
) -> End {
    let Ok(Ok(stream)) = timeout(WAIT, connect(url)).await else {
        return End::Lost;
    };
    let Ok(Ok((mut ws, _))) = timeout(WAIT, async_tungstenite::client_async(url, stream)).await
    else {
        return End::Lost;
    };
    for m in [user, password] {
        if ws.send(Message::text(m)).await.is_err() {
            return End::Lost;
        }
    }
    let mut authed = false;
    loop {
        let next = if authed {
            ws.next().await
        } else {
            match timeout(WAIT, ws.next()).await {
                Ok(n) => n,
                Err(_) => return End::Lost,
            }
        };
        let text = match next {
            Some(Ok(Message::Text(t))) => t.to_string(),
            Some(Ok(Message::Close(_))) | Some(Err(_)) | None => break,
            Some(Ok(_)) => continue,
        };
        if !authed {
            if text != "authenticated" {
                return End::Refused;
            }
            authed = true;
            up(true);
            let _ = ws.send(Message::text("listen notify_file_id")).await;
            continue;
        }
        if text == "notify_file" || text.starts_with("notify_file_id") {
            changed();
        }
    }
    if authed {
        up(false);
    }
    End::Lost
}

/// Keeps a connection up until the task is dropped.
pub async fn run(
    url: String,
    user: String,
    password: String,
    up: Arc<dyn Fn(bool) + Send + Sync>,
    changed: Arc<dyn Fn() + Send + Sync>,
) {
    let mut wait = Duration::from_secs(5);
    loop {
        match session(&url, &user, &password, up.as_ref(), changed.as_ref()).await {
            End::Refused => {
                eprintln!(
                    "nextcloud: notify_push refused the login; the timer finds server changes"
                );
                wait = Duration::from_secs(30 * 60);
            }
            End::Lost => wait = (wait * 2).min(Duration::from_secs(5 * 60)),
        }
        spectra_rt::time::sleep(wait).await;
    }
}

impl AsyncRead for Stream {
    fn poll_read(
        self: Pin<&mut Self>,
        cx: &mut Context<'_>,
        buf: &mut [u8],
    ) -> Poll<io::Result<usize>> {
        match self.get_mut() {
            Stream::Plain(s) => Pin::new(s).poll_read(cx, buf),
            Stream::Tls(s) => Pin::new(&mut **s).poll_read(cx, buf),
        }
    }
}

impl AsyncWrite for Stream {
    fn poll_write(
        self: Pin<&mut Self>,
        cx: &mut Context<'_>,
        buf: &[u8],
    ) -> Poll<io::Result<usize>> {
        match self.get_mut() {
            Stream::Plain(s) => Pin::new(s).poll_write(cx, buf),
            Stream::Tls(s) => Pin::new(&mut **s).poll_write(cx, buf),
        }
    }

    fn poll_flush(self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<io::Result<()>> {
        match self.get_mut() {
            Stream::Plain(s) => Pin::new(s).poll_flush(cx),
            Stream::Tls(s) => Pin::new(&mut **s).poll_flush(cx),
        }
    }

    fn poll_close(self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<io::Result<()>> {
        match self.get_mut() {
            Stream::Plain(s) => Pin::new(s).poll_close(cx),
            Stream::Tls(s) => Pin::new(&mut **s).poll_close(cx),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicU32, Ordering};

    #[test]
    fn addresses() {
        assert_eq!(
            parse("wss://cloud.example.org/push/ws"),
            Some((true, "cloud.example.org".into(), 443))
        );
        assert_eq!(
            parse("ws://127.0.0.1:7867/ws"),
            Some((false, "127.0.0.1".into(), 7867))
        );
        assert_eq!(parse("https://x/ws"), None);
    }

    /// A fake notify_push: checks the login, then sends two changes.
    async fn fake(password: &'static str) -> String {
        let l = spectra_rt::tcp::TcpListener::bind("127.0.0.1:0")
            .await
            .unwrap();
        let url = format!("ws://{}/push/ws", l.local_addr().unwrap());
        spectra_rt::spawn(async move {
            let (s, _) = l.accept().await.unwrap();
            let mut ws = async_tungstenite::accept_async(s).await.unwrap();
            let mut got = Vec::new();
            while got.len() < 2 {
                if let Some(Ok(Message::Text(t))) = ws.next().await {
                    got.push(t.to_string());
                }
            }
            if got != ["alice", password] {
                let _ = ws.send(Message::text("err: Invalid credentials")).await;
                return;
            }
            ws.send(Message::text("authenticated")).await.unwrap();
            let listen = ws.next().await;
            assert!(
                matches!(listen, Some(Ok(Message::Text(t))) if t.as_str() == "listen notify_file_id")
            );
            ws.send(Message::text("notify_file")).await.unwrap();
            ws.send(Message::text("notify_activity")).await.unwrap();
            ws.send(Message::text("notify_file_id [12,13]"))
                .await
                .unwrap();
            let _ = ws.close(None).await;
        });
        url
    }

    #[spectra_rt::test]
    async fn changes_come_after_the_login() {
        let url = fake("pw").await;
        let n = AtomicU32::new(0);
        let ups = AtomicU32::new(0);
        let end = session(
            &url,
            "alice",
            "pw",
            &|u| {
                if u {
                    ups.fetch_add(1, Ordering::SeqCst);
                }
            },
            &|| {
                n.fetch_add(1, Ordering::SeqCst);
            },
        )
        .await;
        assert_eq!(end, End::Lost);
        assert_eq!(
            (ups.load(Ordering::SeqCst), n.load(Ordering::SeqCst)),
            (1, 2)
        );

        let url = fake("pw").await;
        let end = session(&url, "alice", "wrong", &|_| {}, &|| {}).await;
        assert_eq!(end, End::Refused);
    }
}
