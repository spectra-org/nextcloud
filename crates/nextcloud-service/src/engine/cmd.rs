//! The sync engine port: one nextcloudcmd run per folder pair. The real
//! one ([`Nextcloudcmd`]) runs
//! `nextcloudcmd --non-interactive --confdir <dir> [--unsyncedfolders f]
//! [--exclude-anchored f] [-h] --path <remote> <local> <server>` with the login in
//! `NC_USER`/`NC_PASSWORD` (never in argv) and its log on stderr; tests
//! point it at a fake script.

use std::path::PathBuf;
use std::process::Stdio;
use std::sync::Arc;

use spectra_rt::BoxFuture;
use spectra_rt::io::{AsyncBufReadExt, BufReader, NextLine};
use spectra_rt::process::Command;

/// One run. `Debug` leaves the password out.
#[derive(Clone)]
pub struct Job {
    pub local: PathBuf,
    pub remote: String,
    /// The server's base address.
    pub server: String,
    pub user: String,
    pub password: String,
    pub confdir: PathBuf,
    pub unsynced: Option<PathBuf>,
    /// `[sync] exclude`, given as `--exclude-anchored`: plain `--exclude`
    /// keys a list to its own file's folder, outside the pair, so nextcloudcmd
    /// never applies it (checked in vm-sync).
    pub exclude: Option<PathBuf>,
    pub hidden: bool,
}

impl std::fmt::Debug for Job {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Job")
            .field("local", &self.local)
            .field("remote", &self.remote)
            .field("server", &self.server)
            .field("user", &self.user)
            .finish_non_exhaustive()
    }
}

impl Job {
    /// The arguments, never a secret.
    pub fn args(&self) -> Vec<String> {
        let mut a = vec![
            "--non-interactive".to_string(),
            "--confdir".into(),
            self.confdir.display().to_string(),
        ];
        if let Some(f) = &self.unsynced {
            a.extend(["--unsyncedfolders".into(), f.display().to_string()]);
        }
        if let Some(f) = &self.exclude {
            a.extend(["--exclude-anchored".into(), f.display().to_string()]);
        }
        if self.hidden {
            a.push("-h".into());
        }
        a.extend([
            "--path".into(),
            self.remote.clone(),
            self.local.display().to_string(),
            self.server.clone(),
        ]);
        a
    }

    /// The environment: the login (never in argv), and Qt's log on
    /// stderr: under systemd it goes to the journal otherwise, and the
    /// run's log (progress, per-file errors) never reaches us.
    pub fn env(&self) -> Vec<(&'static str, String)> {
        vec![
            ("NC_USER", self.user.clone()),
            ("NC_PASSWORD", self.password.clone()),
            ("QT_FORCE_STDERR_LOGGING", "1".into()),
            // Never the GUI client's settings or a desktop's wallet.
            ("QT_QPA_PLATFORM", "offscreen".into()),
        ]
    }
}

/// How a run ended: its exit code (`None`: killed) and its last log lines.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Outcome {
    pub code: Option<i32>,
    pub tail: Vec<String>,
}

/// Each log line as it comes (progress).
pub type OnLine = Box<dyn Fn(&str) + Send + Sync>;

pub trait Engine: Send + Sync {
    fn run(&self, job: Job, line: OnLine) -> BoxFuture<'static, std::io::Result<Outcome>>;
}

/// nextcloudcmd (the package puts it on PATH).
pub struct Nextcloudcmd {
    pub program: PathBuf,
}

const TAIL: usize = 400;

impl Engine for Nextcloudcmd {
    fn run(&self, job: Job, line: OnLine) -> BoxFuture<'static, std::io::Result<Outcome>> {
        let program = self.program.clone();
        Box::pin(async move {
            let mut child = Command::new(&program)
                .args(job.args())
                .envs(job.env())
                .stdin(Stdio::null())
                .stdout(Stdio::piped())
                .stderr(Stdio::piped())
                .kill_on_drop(true)
                .spawn()?;
            let out = child.stdout.take();
            let err = child.stderr.take();
            let line = Arc::new(line);
            let read = |s: Option<Box<dyn spectra_rt::io::AsyncRead + Unpin + Send>>| {
                let line = line.clone();
                async move {
                    let mut tail = Vec::new();
                    let Some(s) = s else { return tail };
                    let mut lines = BufReader::new(s).lines();
                    while let Ok(Some(l)) = lines.next_line().await {
                        line(&l);
                        tail.push(l);
                        if tail.len() > TAIL {
                            tail.remove(0);
                        }
                    }
                    tail
                }
            };
            let a = spectra_rt::spawn(read(out.map(|s| Box::new(s) as _)));
            let b = spectra_rt::spawn(read(err.map(|s| Box::new(s) as _)));
            let status = child.status().await?;
            let mut tail = a.await.unwrap_or_default();
            tail.extend(b.await.unwrap_or_default());
            Ok(Outcome {
                code: status.code(),
                tail,
            })
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_password_is_never_an_argument() {
        let j = Job {
            local: "/h/Documents".into(),
            remote: "/Documents".into(),
            server: "https://c.example".into(),
            user: "alice".into(),
            password: "app-pw-secret".into(),
            confdir: "/s/conf".into(),
            unsynced: Some("/s/unsynced".into()),
            exclude: None,
            hidden: true,
        };
        let a = j.args();
        assert!(!a.iter().any(|x| x.contains("app-pw-secret")));
        assert!(!format!("{j:?}").contains("app-pw-secret"));
        assert_eq!(
            a,
            [
                "--non-interactive",
                "--confdir",
                "/s/conf",
                "--unsyncedfolders",
                "/s/unsynced",
                "-h",
                "--path",
                "/Documents",
                "/h/Documents",
                "https://c.example"
            ]
        );
    }

    #[test]
    fn the_log_comes_back_on_stderr() {
        let j = Job {
            local: "/h/D".into(),
            remote: "/D".into(),
            server: "https://c.example".into(),
            user: "alice".into(),
            password: "pw".into(),
            confdir: "/s/conf".into(),
            unsynced: None,
            exclude: None,
            hidden: false,
        };
        let env = j.env();
        let get = |k: &str| env.iter().find(|(n, _)| *n == k).map(|(_, v)| v.as_str());
        assert_eq!(get("NC_USER"), Some("alice"));
        assert_eq!(get("NC_PASSWORD"), Some("pw"));
        // Under systemd Qt logs to the journal, not to our pipe.
        assert_eq!(get("QT_FORCE_STDERR_LOGGING"), Some("1"));
    }
}
