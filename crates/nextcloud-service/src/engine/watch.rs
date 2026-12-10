//! The local side's changes: inotify on every folder of every pair (a new
//! folder is watched as it appears, and what is already in it counts as
//! changed). Each change goes out as a path relative to its pair; a lost
//! queue (overflow) as a change of the whole pair.

use std::collections::HashMap;
use std::mem::MaybeUninit;
use std::path::{Path, PathBuf};

use rustix::fs::inotify::{self, CreateFlags, ReadFlags, WatchFlags};
use rustix::io::Errno;
use spectra_rt::io::Async;
use spectra_rt::sync::mpsc::UnboundedSender;

use super::files::ignored;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Seen {
    Changed { pair: String, rel: String },
    Overflow { pair: String },
}

struct Dirs {
    fd: Async<rustix::fd::OwnedFd>,
    /// wd → (pair id, the folder relative to the pair's root).
    wds: HashMap<i32, (String, String)>,
    roots: HashMap<String, PathBuf>,
    hidden: bool,
}

fn flags() -> WatchFlags {
    WatchFlags::CLOSE_WRITE
        | WatchFlags::CREATE
        | WatchFlags::DELETE
        | WatchFlags::MOVED_FROM
        | WatchFlags::MOVED_TO
        | WatchFlags::DONT_FOLLOW
        | WatchFlags::ONLYDIR
}

fn join(dir: &str, name: &str) -> String {
    if dir.is_empty() {
        name.into()
    } else {
        format!("{dir}/{name}")
    }
}

impl Dirs {
    /// Watches `rel` in `pair` and every folder below; the files found in
    /// them go to `found` (for a folder that just appeared).
    fn add(&mut self, pair: &str, rel: &str, found: &mut Vec<String>) {
        let Some(root) = self.roots.get(pair) else {
            return;
        };
        let path = if rel.is_empty() {
            root.clone()
        } else {
            root.join(rel)
        };
        let Ok(wd) = inotify::add_watch(self.fd.get_ref(), &path, flags()) else {
            return;
        };
        self.wds.insert(wd, (pair.to_string(), rel.to_string()));
        let Ok(rd) = std::fs::read_dir(&path) else {
            return;
        };
        for e in rd.flatten() {
            let name = e.file_name().to_string_lossy().into_owned();
            if ignored(&name, self.hidden) {
                continue;
            }
            let child = join(rel, &name);
            match e.file_type() {
                Ok(t) if t.is_dir() => self.add(pair, &child, found),
                Ok(t) if t.is_file() => found.push(child),
                _ => {}
            }
        }
    }
}

/// Watches `roots` (pair id → local folder) until the task is dropped.
pub async fn run(roots: Vec<(String, PathBuf)>, hidden: bool, tx: UnboundedSender<Seen>) {
    let fd = match inotify::init(CreateFlags::NONBLOCK | CreateFlags::CLOEXEC)
        .map_err(std::io::Error::from)
        .and_then(Async::new)
    {
        Ok(fd) => fd,
        Err(e) => {
            eprintln!("nextcloud: no inotify ({e}); changes are found by the timer only");
            return;
        }
    };
    let mut d = Dirs {
        fd,
        wds: HashMap::new(),
        roots: roots.iter().cloned().collect(),
        hidden,
    };
    for (id, _) in &roots {
        // What is there at start is not a change.
        d.add(id, "", &mut Vec::new());
    }
    let mut buf = vec![MaybeUninit::<u8>::uninit(); 64 * 1024];
    loop {
        if d.fd.readable().await.is_err() {
            return;
        }
        let mut seen = Vec::new();
        let mut new_dirs = Vec::new();
        {
            let mut r = inotify::Reader::new(d.fd.get_ref(), &mut buf);
            loop {
                let ev = match r.next() {
                    Ok(ev) => ev,
                    Err(Errno::AGAIN) => break,
                    Err(_) => return,
                };
                let f = ev.events();
                if f.contains(ReadFlags::QUEUE_OVERFLOW) {
                    for id in d.roots.keys() {
                        seen.push(Seen::Overflow { pair: id.clone() });
                    }
                    continue;
                }
                if f.contains(ReadFlags::IGNORED) {
                    d.wds.remove(&ev.wd());
                    continue;
                }
                let (Some((pair, dir)), Some(name)) = (d.wds.get(&ev.wd()), ev.file_name()) else {
                    continue;
                };
                let name = name.to_string_lossy().into_owned();
                if ignored(&name, d.hidden) {
                    continue;
                }
                let rel = join(dir, &name);
                if f.contains(ReadFlags::ISDIR)
                    && (f.contains(ReadFlags::CREATE) || f.contains(ReadFlags::MOVED_TO))
                {
                    new_dirs.push((pair.clone(), rel.clone()));
                }
                seen.push(Seen::Changed {
                    pair: pair.clone(),
                    rel,
                });
            }
        }
        for (pair, rel) in new_dirs {
            let mut found = Vec::new();
            d.add(&pair, &rel, &mut found);
            seen.extend(found.into_iter().map(|rel| Seen::Changed {
                pair: pair.clone(),
                rel,
            }));
        }
        for s in seen {
            if tx.send(s).is_err() {
                return;
            }
        }
    }
}

/// The folder a pair id names, for tests and logs.
pub fn root_of<'a>(roots: &'a [(String, PathBuf)], id: &str) -> Option<&'a Path> {
    roots
        .iter()
        .find(|(i, _)| i == id)
        .map(|(_, p)| p.as_path())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    #[spectra_rt::test]
    async fn changes_come_relative_to_their_pair() {
        let t = tempfile::tempdir().unwrap();
        let root = t.path().join("Documents");
        std::fs::create_dir_all(root.join("old")).unwrap();
        std::fs::write(root.join("there.txt"), "x").unwrap();
        let (tx, mut rx) = spectra_rt::sync::mpsc::unbounded_channel();
        let roots = vec![("docs".to_string(), root.clone())];
        assert_eq!(root_of(&roots, "docs"), Some(root.as_path()));
        let task = spectra_rt::spawn(run(roots, false, tx));
        spectra_rt::time::sleep(Duration::from_millis(100)).await;
        std::fs::write(root.join("old/a.md"), "1").unwrap();
        std::fs::write(root.join(".hidden"), "1").unwrap();
        std::fs::create_dir(root.join("new")).unwrap();
        std::fs::write(root.join("new/b.md"), "1").unwrap();
        let mut got = std::collections::BTreeSet::new();
        while let Ok(Some(s)) =
            spectra_rt::time::timeout(Duration::from_millis(500), rx.recv()).await
        {
            if let Seen::Changed { pair, rel } = s {
                assert_eq!(pair, "docs");
                got.insert(rel);
            }
        }
        task.abort();
        assert!(got.contains("old/a.md"), "{got:?}");
        assert!(got.contains("new"), "{got:?}");
        assert!(got.contains("new/b.md"), "{got:?}");
        assert!(!got.iter().any(|p| p.contains("hidden") || p == "there.txt"));
    }
}
