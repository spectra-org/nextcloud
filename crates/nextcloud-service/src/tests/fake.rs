//! A fake Nextcloud on 127.0.0.1: real HTTP, so the calls go through
//! ureq (`system_transport`) as against a server. One user and app
//! password; files with ids, shares, versions, activity, Login Flow v2,
//! and notify_push on a second port. Never a real server.

use std::collections::BTreeMap;
use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};
use std::sync::{Arc, Mutex};

use serde_json::{Value, json};

use crate::http::Auth;

pub const USER: &str = "alice";
pub const PASSWORD: &str = "fake-app-password";

#[derive(Default)]
pub struct Data {
    pub password: String,
    pub revoked: bool,
    /// Remote path → file id.
    pub files: BTreeMap<String, u64>,
    /// Server folders (paths from `/`) besides the root.
    pub dirs: std::collections::BTreeSet<String>,
    /// Remote path → size in bytes (a folder's `oc:size` sums its files').
    pub sizes: BTreeMap<String, u64>,
    /// (id, path, share_type, with, token, permissions, expiration, password)
    pub shares: Vec<Value>,
    pub next_share: u64,
    /// File id → [(version id, mtime, size, content)].
    pub versions: BTreeMap<u64, Vec<(String, String, u64, String)>>,
    pub restored: Vec<String>,
    pub activity_app: bool,
    pub push_url: Option<String>,
    /// Login Flow v2: polls answered 404 before it is approved.
    pub login_pending: u32,
    /// Every request answered with this status (a proxy before a stopped PHP).
    pub down: Option<u16>,
    /// "METHOD path" of every request.
    pub log: Vec<String>,
}

#[derive(Clone)]
pub struct Fake {
    pub base: String,
    pub data: Arc<Mutex<Data>>,
}

pub struct Req {
    pub method: String,
    pub path: String,
    pub query: BTreeMap<String, String>,
    pub headers: BTreeMap<String, String>,
    pub body: String,
}

fn decode(s: &str) -> String {
    let b = s.as_bytes();
    let mut out = Vec::new();
    let mut i = 0;
    while i < b.len() {
        match b[i] {
            b'%' if i + 2 < b.len() => {
                let h = std::str::from_utf8(&b[i + 1..i + 3]).unwrap_or("");
                out.push(u8::from_str_radix(h, 16).unwrap_or(b'?'));
                i += 3;
            }
            b'+' => {
                out.push(b' ');
                i += 1;
            }
            c => {
                out.push(c);
                i += 1;
            }
        }
    }
    String::from_utf8_lossy(&out).into_owned()
}

pub fn pairs(s: &str) -> BTreeMap<String, String> {
    s.split('&')
        .filter(|p| !p.is_empty())
        .map(|p| {
            let (k, v) = p.split_once('=').unwrap_or((p, ""));
            (decode(k), decode(v))
        })
        .collect()
}

fn read_req(s: &mut TcpStream) -> Option<Req> {
    let mut raw = Vec::new();
    let mut buf = [0; 8192];
    let (head, body_start, len) = loop {
        let n = s.read(&mut buf).ok()?;
        if n == 0 {
            return None;
        }
        raw.extend_from_slice(&buf[..n]);
        let t = String::from_utf8_lossy(&raw).to_string();
        if let Some(end) = t.find("\r\n\r\n") {
            let len = t[..end]
                .lines()
                .find_map(|l| {
                    l.to_ascii_lowercase()
                        .strip_prefix("content-length: ")
                        .map(|v| v.trim().parse::<usize>().unwrap_or(0))
                })
                .unwrap_or(0);
            break (t[..end].to_string(), end + 4, len);
        }
    };
    while raw.len() < body_start + len {
        let n = s.read(&mut buf).ok()?;
        if n == 0 {
            break;
        }
        raw.extend_from_slice(&buf[..n]);
    }
    let mut lines = head.lines();
    let mut first = lines.next()?.split_whitespace();
    let method = first.next()?.to_string();
    let target = first.next()?.to_string();
    let (path, q) = target.split_once('?').unwrap_or((&target, ""));
    let headers = lines
        .filter_map(|l| l.split_once(':'))
        .map(|(k, v)| (k.trim().to_ascii_lowercase(), v.trim().to_string()))
        .collect();
    Some(Req {
        method,
        path: decode(path),
        query: pairs(q),
        headers,
        body: String::from_utf8_lossy(&raw[body_start..]).into_owned(),
    })
}

pub fn reply(s: &mut TcpStream, status: u16, ctype: &str, body: &[u8]) {
    let head = format!(
        "HTTP/1.1 {status} X\r\nContent-Type: {ctype}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
        body.len()
    );
    let _ = s.write_all(head.as_bytes());
    let _ = s.write_all(body);
}

impl Fake {
    pub fn start() -> Fake {
        let l = TcpListener::bind("127.0.0.1:0").unwrap();
        let base = format!("http://127.0.0.1:{}", l.local_addr().unwrap().port());
        let data = Arc::new(Mutex::new(Data {
            password: PASSWORD.into(),
            activity_app: true,
            next_share: 10,
            ..Default::default()
        }));
        let f = Fake { base, data };
        let me = f.clone();
        std::thread::spawn(move || {
            for s in l.incoming() {
                let Ok(mut s) = s else { continue };
                let me = me.clone();
                std::thread::spawn(move || {
                    if let Some(r) = read_req(&mut s) {
                        let (status, ctype, body) = me.handle(&r);
                        reply(&mut s, status, ctype, &body);
                    }
                });
            }
        });
        f
    }

    pub fn file(&self, path: &str, id: u64) {
        self.data.lock().unwrap().files.insert(path.into(), id);
    }

    pub fn sized(&self, path: &str, bytes: u64) {
        self.data.lock().unwrap().sizes.insert(path.into(), bytes);
    }

    pub fn dir(&self, path: &str) {
        self.data.lock().unwrap().dirs.insert(path.into());
    }

    pub fn log(&self) -> Vec<String> {
        self.data.lock().unwrap().log.clone()
    }

    fn authed(&self, r: &Req) -> bool {
        let d = self.data.lock().unwrap();
        let want = Auth {
            user: USER.into(),
            password: d.password.clone(),
        };
        !d.revoked && r.headers.get("authorization") == Some(&want.header())
    }

    fn handle(&self, r: &Req) -> (u16, &'static str, Vec<u8>) {
        self.data
            .lock()
            .unwrap()
            .log
            .push(format!("{} {}", r.method, r.path));
        if let Some(s) = self.data.lock().unwrap().down {
            return (s, "text/html", b"Bad Gateway".to_vec());
        }
        if r.path.starts_with("/index.php/login/v2") || r.path.starts_with("/login/v2") {
            return super::fake_routes::login(self, r);
        }
        if !self.authed(r) {
            return (401, "application/json", b"{}".to_vec());
        }
        super::fake_routes::route(self, r)
    }
}

/// `{"ocs":{"meta":…,"data":data}}`.
pub fn ocs(status: u16, data: Value) -> (u16, &'static str, Vec<u8>) {
    let body = json!({"ocs": {"meta": {"status": "ok", "statuscode": status}, "data": data}});
    (status, "application/json", body.to_string().into_bytes())
}
