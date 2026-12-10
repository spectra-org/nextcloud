//! A WebDAV multistatus, read loosely: per `response` its `href` and every
//! property's text by local name (namespaces ignored); repeated
//! `share-type`s are kept as a list.

use std::collections::BTreeMap;

use quick_xml::events::Event;
use quick_xml::reader::Reader;

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Entry {
    pub href: String,
    pub props: BTreeMap<String, String>,
    pub share_types: Vec<u32>,
}

impl Entry {
    pub fn prop(&self, k: &str) -> Option<&str> {
        self.props
            .get(k)
            .map(String::as_str)
            .filter(|s| !s.is_empty())
    }
}

/// The `response`s of a multistatus; `None` when it is not one.
pub fn multistatus(body: &str) -> Option<Vec<Entry>> {
    let mut r = Reader::from_str(body);
    r.config_mut().trim_text(true);
    let mut out = Vec::new();
    let mut cur: Option<Entry> = None;
    let mut tag = String::new();
    let mut seen_root = false;
    loop {
        match r.read_event().ok()? {
            Event::Start(e) => {
                let name = String::from_utf8_lossy(e.local_name().as_ref()).into_owned();
                if name == "multistatus" {
                    seen_root = true;
                } else if name == "response" {
                    cur = Some(Entry::default());
                }
                tag = name;
            }
            Event::Empty(e) => {
                let name = String::from_utf8_lossy(e.local_name().as_ref()).into_owned();
                if let Some(c) = &mut cur {
                    c.props.entry(name).or_default();
                }
            }
            Event::Text(t) => {
                let text = t.xml_content().ok()?.into_owned();
                if let Some(c) = &mut cur {
                    match tag.as_str() {
                        "href" => c.href = text,
                        "share-type" => c.share_types.extend(text.trim().parse::<u32>().ok()),
                        k => {
                            c.props.insert(k.to_string(), text);
                        }
                    }
                }
            }
            Event::End(e) => {
                if e.local_name().as_ref() == b"response"
                    && let Some(c) = cur.take()
                {
                    out.push(c);
                }
                tag.clear();
            }
            Event::Eof => break,
            _ => {}
        }
    }
    seen_root.then_some(out)
}

/// `Thu, 10 Dec 2026 09:40:00 GMT` (RFC 1123) as Unix seconds.
pub fn http_date(s: &str) -> Option<u64> {
    let p: Vec<&str> = s.split_whitespace().collect();
    if p.len() < 5 {
        return None;
    }
    let day: i64 = p[1].parse().ok()?;
    let month = [
        "Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec",
    ]
    .iter()
    .position(|m| *m == p[2])? as i64
        + 1;
    let year: i64 = p[3].parse().ok()?;
    let t: Vec<i64> = p[4].split(':').filter_map(|x| x.parse().ok()).collect();
    if t.len() != 3 {
        return None;
    }
    // Days from 1970-01-01 (Howard Hinnant's days_from_civil).
    let y = if month <= 2 { year - 1 } else { year };
    let era = y.div_euclid(400);
    let yoe = y - era * 400;
    let mp = (month + 9) % 12;
    let doy = (153 * mp + 2) / 5 + day - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    let days = era * 146097 + doe - 719468;
    u64::try_from(days * 86400 + t[0] * 3600 + t[1] * 60 + t[2]).ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_a_propfind() {
        let body = r#"<?xml version="1.0"?>
<d:multistatus xmlns:d="DAV:" xmlns:oc="http://owncloud.org/ns" xmlns:nc="http://nextcloud.org/ns">
 <d:response><d:href>/remote.php/dav/files/alice/Documents/</d:href>
  <d:propstat><d:prop><oc:fileid>12</oc:fileid>
   <oc:share-types><oc:share-type>3</oc:share-type><oc:share-type>0</oc:share-type></oc:share-types>
   <d:getlastmodified>Thu, 10 Dec 2026 09:40:00 GMT</d:getlastmodified>
  </d:prop><d:status>HTTP/1.1 200 OK</d:status></d:propstat></d:response>
 <d:response><d:href>/remote.php/dav/files/alice/Documents/a%20b.odt</d:href>
  <d:propstat><d:prop><oc:fileid>13</oc:fileid><oc:share-types/></d:prop></d:propstat></d:response>
</d:multistatus>"#;
        let e = multistatus(body).unwrap();
        assert_eq!(e.len(), 2);
        assert_eq!(e[0].prop("fileid"), Some("12"));
        assert_eq!(e[0].share_types, vec![3, 0]);
        assert_eq!(
            http_date(e[0].prop("getlastmodified").unwrap()),
            Some(1796895600)
        );
        assert_eq!(e[1].href, "/remote.php/dav/files/alice/Documents/a%20b.odt");
        assert!(e[1].share_types.is_empty());
        assert_eq!(multistatus("<html>nope</html>"), None);
    }
}
