//! The server's public APIs, one HTTP call each through the [`Transport`]
//! port, with the account's app password: OCS (the user, capabilities,
//! shares, revoking the app password), WebDAV (file ids, share types,
//! versions) and the activity app. Errors are kinds ([`CallError::kind`]).

pub mod activity;
pub mod dav;
pub mod ocs;
mod xml;

use serde_json::Value;

use crate::http::{Auth, NetError, Request, Response, Transport, encode, encode_path};

/// One account on one server.
#[derive(Clone)]
pub struct Nc {
    /// `https://cloud.example.org` (no trailing slash).
    pub base: String,
    pub auth: Auth,
    pub http: Transport,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum CallError {
    /// 401: the server refused the app password.
    Auth,
    Net(NetError),
    NotFound,
    /// Another status, or an answer we could not read.
    Server(u16),
}

impl CallError {
    /// The kind a `done` carries.
    pub fn kind(&self) -> &'static str {
        match self {
            Self::Auth => "auth",
            Self::Net(_) => "offline",
            Self::NotFound => "not_found",
            Self::Server(_) => "server",
        }
    }
}

impl std::fmt::Display for CallError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Net(e) => write!(f, "offline ({e})"),
            Self::Server(s) => write!(f, "server answered HTTP {s}"),
            e => f.write_str(e.kind()),
        }
    }
}

pub type Res<T> = Result<T, CallError>;

impl Nc {
    pub fn new(base: &str, user: &str, password: &str, http: Transport) -> Self {
        Self {
            base: base.trim().trim_end_matches('/').to_string(),
            auth: Auth {
                user: user.into(),
                password: password.into(),
            },
            http,
        }
    }

    pub fn url(&self, path: &str) -> String {
        format!("{}{path}", self.base)
    }

    /// `remote.php/dav/files/<user><remote>`.
    pub fn files_url(&self, remote: &str) -> String {
        self.url(&format!(
            "/remote.php/dav/files/{}{}",
            encode(&self.auth.user),
            encode_path(&norm(remote))
        ))
    }

    /// Sends `r` with the account's login; 401 is [`CallError::Auth`].
    pub async fn send(&self, r: Request) -> Res<Response> {
        let resp = (self.http)(r.auth(&self.auth))
            .await
            .map_err(CallError::Net)?;
        match resp.status {
            401 => Err(CallError::Auth),
            404 => Err(CallError::NotFound),
            _ => Ok(resp),
        }
    }

    /// An OCS call's `ocs.data` (2xx only).
    pub async fn ocs(&self, r: Request) -> Res<Value> {
        let resp = self.send(r.ocs()).await?;
        if !resp.ok() {
            return Err(CallError::Server(resp.status));
        }
        let v: Value =
            serde_json::from_slice(&resp.body).map_err(|_| CallError::Server(resp.status))?;
        Ok(v["ocs"]["data"].clone())
    }
}

/// A server path from `/`, no trailing slash (the root is `/`).
pub fn norm(remote: &str) -> String {
    let t = remote.trim().trim_matches('/');
    format!("/{t}")
}

/// `davs://user@host[:port]/remote.php/dav/files/user/` (`dav://` for http).
pub fn browse_url(base: &str, user: &str) -> String {
    let (scheme, rest) = match base.split_once("://") {
        Some(("http", r)) => ("dav", r),
        Some((_, r)) => ("davs", r),
        None => ("davs", base),
    };
    let rest = rest.trim_end_matches('/');
    format!(
        "{scheme}://{}@{rest}/remote.php/dav/files/{}/",
        encode(user),
        encode(user)
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn urls() {
        assert_eq!(norm("Documents/"), "/Documents");
        assert_eq!(norm("/"), "/");
        assert_eq!(
            browse_url("https://cloud.example.org", "alice"),
            "davs://alice@cloud.example.org/remote.php/dav/files/alice/"
        );
        assert_eq!(
            browse_url("http://127.0.0.1:8080/nc", "a b"),
            "dav://a%20b@127.0.0.1:8080/nc/remote.php/dav/files/a%20b/"
        );
    }
}
