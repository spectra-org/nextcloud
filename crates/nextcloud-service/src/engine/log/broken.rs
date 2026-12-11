//! One file the server can't deliver (its file cache lists it, its storage
//! lacks the data: a 503 for that GET, then the propagator's FatalError
//! "file doesn't seem to exist" aborts the run). A per-file failure while
//! the server answers everything else: never `offline`.

use super::completed;
use super::fail::Failure;

/// The file, relative to the pair, when the run's log shows one the
/// server can't deliver: a FatalError that says the file doesn't seem to
/// exist, else a 5xx for one file's GET while other items went through.
pub fn broken_file(tail: &[String], remote: &str) -> Option<String> {
    let fatal = tail.iter().find_map(|l| {
        let lower = l.to_lowercase();
        if !lower.contains("fatalerror") || !lower.contains("doesn't seem to exist") {
            return None;
        }
        completed(l).filter(|(_, failed)| *failed).map(|(p, _)| p)
    });
    if fatal.is_some() {
        return fatal;
    }
    let mut urls: Vec<String> = tail
        .iter()
        .filter(|l| is_5xx(l))
        .filter_map(|l| get_url_path(l, remote))
        .collect();
    urls.sort();
    urls.dedup();
    let others_went = tail
        .iter()
        .any(|l| completed(l).is_some_and(|(_, failed)| !failed));
    match urls.as_slice() {
        [one] if others_went => Some(one.clone()),
        _ => None,
    }
}

/// The failure for a file the server can't deliver.
pub fn failure(file: String) -> Failure {
    let name = file.rsplit('/').next().unwrap_or(&file).to_string();
    Failure {
        kind: "server_file_broken",
        reason: format!(
            "The server can't deliver one file: {name} (it may be missing on the server)"
        ),
        file: Some(file),
    }
}

/// The admin's repair: rescan the file's folder on the server.
pub fn repair_hint(user: &str, remote: &str, file: &str) -> String {
    let base = remote.trim_end_matches('/');
    let dir = match file.rsplit_once('/') {
        Some((d, _)) => format!("{base}/{d}"),
        None => base.to_string(),
    };
    format!("occ files:scan {user} --path=\"{user}/files{dir}\"")
}

/// A 5xx answer: nextcloudcmd 35's `Network request error "Error
/// transferring <url> - server replied: Service Unavailable" HTTP status
/// 503`, or an older `Server replied "503 …"`.
fn is_5xx(line: &str) -> bool {
    let l = line.to_lowercase();
    l.contains("http status 5")
        || ["500 ", "502 ", "503 ", "504 "].iter().any(|c| {
            l.contains(&format!("replied \\\"{c}")) || l.contains(&format!("replied \"{c}"))
        })
}

/// The file a failed transfer names, relative to the pair's server folder:
/// `Error transferring https://…/remote.php/dav/files/<user>/<remote>/<rel>
/// - server replied: …` (the path unencoded, spaces and all), or a quoted
/// `GET https://…` (encoded).
fn get_url_path(line: &str, remote: &str) -> Option<String> {
    const DAV: &str = "/remote.php/dav/files/";
    let at = line
        .find("Error transferring ")
        .or_else(|| line.find("GET "))?;
    let rest = &line[at..];
    let dav = rest.find(DAV)? + DAV.len();
    let url = &rest[dav..];
    let end = url
        .find(" - server replied")
        .or_else(|| url.find(['"', '\\']))
        .unwrap_or(url.len());
    let (_, path) = url[..end].split_once('/')?;
    let path = format!("/{}", decode(path));
    let base = remote.trim_end_matches('/');
    let rel = if base.is_empty() {
        path.trim_start_matches('/')
    } else {
        path.strip_prefix(&format!("{base}/"))?
    };
    (!rel.is_empty()).then(|| rel.to_string())
}

/// Percent-decoding of a URL path (`%20` → space).
fn decode(s: &str) -> String {
    let b = s.as_bytes();
    let mut out = Vec::with_capacity(b.len());
    let mut i = 0;
    while i < b.len() {
        if b[i] == b'%'
            && i + 2 < b.len()
            && let Ok(h) = std::str::from_utf8(&b[i + 1..i + 3])
            && let Ok(v) = u8::from_str_radix(h, 16)
        {
            out.push(v);
            i += 3;
        } else {
            out.push(b[i]);
            i += 1;
        }
    }
    String::from_utf8_lossy(&out).into_owned()
}

#[cfg(test)]
mod tests;
