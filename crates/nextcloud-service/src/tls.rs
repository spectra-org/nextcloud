//! The CAs a TLS connection trusts (HTTP and notify_push): the system's
//! bundle, so a server signed by its own CA that the system trusts works
//! as it does for nextcloudcmd; Mozilla's roots only where there is none.

use std::path::{Path, PathBuf};
use std::sync::OnceLock;

use ureq::tls::{Certificate, PemItem, parse_pem};

/// Where distributions keep the bundle (`SSL_CERT_FILE` first).
const BUNDLES: [&str; 5] = [
    "/etc/ssl/certs/ca-certificates.crt",
    "/etc/pki/tls/certs/ca-bundle.crt",
    "/etc/pki/ca-trust/extracted/pem/tls-ca-bundle.pem",
    "/etc/ssl/ca-bundle.pem",
    "/etc/ssl/cert.pem",
];

/// The certificates of the first readable bundle that has any.
pub fn roots_from<'a>(paths: impl IntoIterator<Item = &'a Path>) -> Vec<Certificate<'static>> {
    for p in paths {
        let Ok(bytes) = std::fs::read(p) else {
            continue;
        };
        let certs: Vec<_> = parse_pem(&bytes)
            .filter_map(|i| match i {
                Ok(PemItem::Certificate(c)) => Some(c.to_owned()),
                _ => None,
            })
            .collect();
        if !certs.is_empty() {
            return certs;
        }
    }
    Vec::new()
}

/// The system's CAs, read once; empty: use Mozilla's.
pub fn system_roots() -> &'static [Certificate<'static>] {
    static ROOTS: OnceLock<Vec<Certificate<'static>>> = OnceLock::new();
    ROOTS.get_or_init(|| {
        let env = std::env::var_os("SSL_CERT_FILE")
            .filter(|v| !v.is_empty())
            .map(PathBuf::from);
        let paths = env.iter().map(PathBuf::as_path);
        roots_from(paths.chain(BUNDLES.iter().map(Path::new)))
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    const CA: &str = "-----BEGIN CERTIFICATE-----
MIIBizCCATGgAwIBAgIUIAYRAeXt5MaEgcwOfX5Fg2s1C+kwCgYIKoZIzj0EAwIw
GjEYMBYGA1UEAwwPc3BlY3RyYS10ZXN0LWNhMCAXDTI2MTIxMDExNTgxOVoYDzIx
MjYxMTE2MTE1ODE5WjAaMRgwFgYDVQQDDA9zcGVjdHJhLXRlc3QtY2EwWTATBgcq
hkjOPQIBBggqhkjOPQMBBwNCAATS2ppFq17bR7VPFe7i0FRUWllmOIZmGNRQN1ba
Gbn8zRv6YdgxJVz5Rm8MoHBU41YBCFkI8nQr1GzieE03k4BOo1MwUTAdBgNVHQ4E
FgQUZrYGTl6MZtd4fSHejkEf6er6z9MwHwYDVR0jBBgwFoAUZrYGTl6MZtd4fSHe
jkEf6er6z9MwDwYDVR0TAQH/BAUwAwEB/zAKBggqhkjOPQQDAgNIADBFAiEA1fYG
nqDMGgCkL+UTezi8fRyYEJ3DL+BtzyqlowC5jDgCIGW1RUkqDW0yH6nxkju4HEL2
u7dkVJ21kug07vKKGPp8
-----END CERTIFICATE-----
";

    #[test]
    fn the_first_bundle_with_certificates() {
        let t = tempfile::tempdir().unwrap();
        let empty = t.path().join("empty.pem");
        let bundle = t.path().join("bundle.pem");
        std::fs::write(&empty, "no certificates here\n").unwrap();
        std::fs::write(&bundle, format!("# a comment\n{CA}{CA}")).unwrap();
        let missing = t.path().join("missing.pem");
        let got = roots_from([missing.as_path(), empty.as_path(), bundle.as_path()]);
        assert_eq!(got.len(), 2);
        assert!(roots_from([missing.as_path()]).is_empty());
    }

    #[test]
    fn the_transports_take_the_system_cas() {
        let certs = roots_from([Path::new("/nonexistent")]);
        assert!(certs.is_empty());
        let t = tempfile::tempdir().unwrap();
        let bundle = t.path().join("bundle.pem");
        std::fs::write(&bundle, CA).unwrap();
        let ours = roots_from([bundle.as_path()]);
        // notify_push: only the system's CAs when there are any.
        assert_eq!(crate::push::root_store(&ours).roots.len(), 1);
        assert_eq!(
            crate::push::root_store(&certs).roots.len(),
            webpki_roots::TLS_SERVER_ROOTS.len()
        );
        // HTTP: the same.
        assert!(
            matches!(crate::http::root_certs(&ours), ureq::tls::RootCerts::Specific(c) if c.len() == 1)
        );
        assert!(matches!(
            crate::http::root_certs(&certs),
            ureq::tls::RootCerts::WebPki
        ));
    }
}
