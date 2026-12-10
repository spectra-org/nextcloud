//! HTTP as a port: every server call goes through a [`Transport`]; the
//! service passes [`system_transport`] (ureq), tests a local fake server
//! (`tests::fake`). Redirects are never followed (the password must not go
//! to another host). Errors are kinds, never the URL or the server's text.

use std::fmt;
use std::io::ErrorKind;
use std::sync::Arc;
use std::time::Duration;

use base64::Engine;
use spectra_rt::BoxFuture;

/// Login name and app password; `Debug` never shows the password.
#[derive(Clone, PartialEq, Eq)]
pub struct Auth {
    pub user: String,
    pub password: String,
}

impl fmt::Debug for Auth {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "Auth({:?}, <hidden>)", self.user)
    }
}

impl Auth {
    pub fn header(&self) -> String {
        let raw = format!("{}:{}", self.user, self.password);
        format!(
            "Basic {}",
            base64::engine::general_purpose::STANDARD.encode(raw)
        )
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Request {
    pub method: &'static str,
    pub url: String,
    pub headers: Vec<(&'static str, String)>,
    pub body: Option<String>,
    pub auth: Option<Auth>,
}

impl Request {
    pub fn new(method: &'static str, url: impl Into<String>) -> Self {
        Self {
            method,
            url: url.into(),
            headers: Vec::new(),
            body: None,
            auth: None,
        }
    }

    pub fn header(mut self, k: &'static str, v: impl Into<String>) -> Self {
        self.headers.push((k, v.into()));
        self
    }

    pub fn body(mut self, content_type: &'static str, body: impl Into<String>) -> Self {
        self.headers.push(("Content-Type", content_type.into()));
        self.body = Some(body.into());
        self
    }

    pub fn auth(mut self, a: &Auth) -> Self {
        self.auth = Some(a.clone());
        self
    }

    /// An OCS call: `OCS-APIRequest: true`, JSON back.
    pub fn ocs(self) -> Self {
        self.header("OCS-APIRequest", "true")
            .header("Accept", "application/json")
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Default)]
pub struct Response {
    pub status: u16,
    pub body: Vec<u8>,
}

impl Response {
    pub fn text(&self) -> String {
        String::from_utf8_lossy(&self.body).into_owned()
    }

    pub fn ok(&self) -> bool {
        (200..300).contains(&self.status)
    }
}

/// Why no answer came: our own words for the kind.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum NetError {
    Timeout,
    Network(&'static str),
}

impl fmt::Display for NetError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Timeout => f.write_str("timeout"),
            Self::Network(k) => f.write_str(k),
        }
    }
}

pub type Transport =
    Arc<dyn Fn(Request) -> BoxFuture<'static, Result<Response, NetError>> + Send + Sync>;

const USER_AGENT: &str = "Spectra nextcloud";
const BODY_LIMIT: u64 = 512 * 1024 * 1024;

/// The system's CAs (`tls`), Mozilla's when it has none.
pub fn root_certs(system: &[ureq::tls::Certificate<'static>]) -> ureq::tls::RootCerts {
    if system.is_empty() {
        ureq::tls::RootCerts::WebPki
    } else {
        ureq::tls::RootCerts::new_with_certs(system)
    }
}

/// Blocking ureq on the blocking pool, 60 s per request; any status is a
/// response (the caller decides).
pub fn system_transport() -> Transport {
    let config = ureq::Agent::config_builder()
        .timeout_global(Some(Duration::from_secs(60)))
        .max_redirects(0)
        .http_status_as_error(false)
        .allow_non_standard_methods(true)
        .user_agent(USER_AGENT)
        .tls_config(
            ureq::tls::TlsConfig::builder()
                .root_certs(root_certs(crate::tls::system_roots()))
                .build(),
        )
        .build();
    let agent = ureq::Agent::from(config);
    Arc::new(move |req: Request| {
        let agent = agent.clone();
        Box::pin(async move {
            spectra_rt::spawn_blocking(move || send(&agent, req))
                .await
                .map_err(|_| NetError::Network("request task failed"))?
        })
    })
}

fn send(agent: &ureq::Agent, req: Request) -> Result<Response, NetError> {
    let method =
        http::Method::from_bytes(req.method.as_bytes()).map_err(|_| NetError::Network("error"))?;
    let mut b = http::Request::builder().method(method).uri(&req.url);
    for (k, v) in &req.headers {
        b = b.header(*k, v.as_str());
    }
    if let Some(a) = &req.auth {
        b = b.header("Authorization", a.header());
    }
    let request = b
        .body(req.body.unwrap_or_default())
        .map_err(|_| NetError::Network("error"))?;
    let mut resp = agent.run(request).map_err(|e| error_kind(&e))?;
    let status = resp.status().as_u16();
    let body = resp
        .body_mut()
        .with_config()
        .limit(BODY_LIMIT)
        .read_to_vec()
        .map_err(|e| error_kind(&e))?;
    Ok(Response { status, body })
}

fn error_kind(e: &ureq::Error) -> NetError {
    match e {
        ureq::Error::Timeout(_) => NetError::Timeout,
        ureq::Error::Io(io) => NetError::Network(io_kind(io)),
        ureq::Error::HostNotFound => NetError::Network("DNS error"),
        ureq::Error::ConnectionFailed => NetError::Network("connection error"),
        ureq::Error::Tls(_) => NetError::Network("TLS error"),
        _ => NetError::Network("network error"),
    }
}

fn io_kind(e: &std::io::Error) -> &'static str {
    match e.kind() {
        ErrorKind::TimedOut => "timeout",
        ErrorKind::ConnectionRefused
        | ErrorKind::ConnectionReset
        | ErrorKind::ConnectionAborted
        | ErrorKind::NotConnected
        | ErrorKind::BrokenPipe
        | ErrorKind::UnexpectedEof
        | ErrorKind::HostUnreachable
        | ErrorKind::NetworkUnreachable
        | ErrorKind::NetworkDown => "connection error",
        _ => "network error",
    }
}

/// `application/x-www-form-urlencoded` (and query) encoding.
pub fn encode(s: &str) -> String {
    s.bytes()
        .map(|b| match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                (b as char).to_string()
            }
            _ => format!("%{b:02X}"),
        })
        .collect()
}

/// Percent-decoding (a WebDAV href); a broken escape is kept as typed.
pub fn decode(s: &str) -> String {
    let b = s.as_bytes();
    let mut out = Vec::with_capacity(b.len());
    let mut i = 0;
    while i < b.len() {
        let hex = (b[i] == b'%')
            .then(|| b.get(i + 1..i + 3))
            .flatten()
            .and_then(|h| u8::from_str_radix(std::str::from_utf8(h).ok()?, 16).ok());
        match hex {
            Some(v) => {
                out.push(v);
                i += 3;
            }
            None => {
                out.push(b[i]);
                i += 1;
            }
        }
    }
    String::from_utf8_lossy(&out).into_owned()
}

/// A path's segments encoded, the slashes kept (`/My Docs/a.odt`).
pub fn encode_path(p: &str) -> String {
    p.split('/').map(encode).collect::<Vec<_>>().join("/")
}

/// The form body of `pairs`.
pub fn form(pairs: &[(&str, &str)]) -> String {
    pairs
        .iter()
        .map(|(k, v)| format!("{}={}", encode(k), encode(v)))
        .collect::<Vec<_>>()
        .join("&")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn encodings() {
        assert_eq!(encode_path("/My Docs/ä.odt"), "/My%20Docs/%C3%A4.odt");
        assert_eq!(decode("/My%20Docs/%C3%A4.odt"), "/My Docs/ä.odt");
        assert_eq!(decode("100%"), "100%");
        assert_eq!(
            form(&[("path", "/a b"), ("shareType", "3")]),
            "path=%2Fa%20b&shareType=3"
        );
        let a = Auth {
            user: "alice".into(),
            password: "secret".into(),
        };
        assert!(!format!("{a:?}").contains("secret"));
        assert_eq!(a.header(), "Basic YWxpY2U6c2VjcmV0");
    }
}
