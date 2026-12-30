//! Playlists on the Internet: the addresses that radios give lead to them, more often than to the sound.

use std::io::Read as _;

use ureq::http::Uri;

use super::http::Connection;
use super::{EMPTY, HLS, is_address};
use crate::playlist::formats::{Item, decode, parse};

/// The largest one, in bytes.
const LARGEST: u64 = 1 << 20;

/// How they start, in lower case.
const STARTS: [&str; 4] = ["[playlist]", "#extm3u", "http://", "https://"];

/// `None` when it is something else, of which nothing is lost.
pub fn read(connection: &mut Connection) -> Result<Option<Vec<Item>>, String> {
    let mut start = Vec::new();
    let mut taken = connection.by_ref().take(16);
    taken.read_to_end(&mut start).map_err(|e| e.to_string())?;
    connection.give_back(&start);
    if !is_playlist(&start, &connection.kind, &connection.place) {
        return Ok(None);
    }
    let mut data = Vec::new();
    let mut taken = connection.by_ref().take(LARGEST);
    taken.read_to_end(&mut data).map_err(|e| e.to_string())?;
    let text = decode(&data);
    // Pieces of sound of a few seconds, in a list that changes all the time.
    if text.contains("#EXT-X-") {
        return Err(HLS.to_owned());
    }
    let mut items = parse(&text);
    items.retain_mut(
        |item| match resolve(&connection.place, &item.path.to_string_lossy()) {
            Some(address) => {
                item.path = address.into();
                true
            }
            None => false,
        },
    );
    if items.is_empty() {
        return Err(EMPTY.to_owned());
    }
    Ok(Some(items))
}

fn is_playlist(start: &[u8], kind: &str, address: &str) -> bool {
    let text = decode(start).trim_start().to_lowercase();
    if STARTS.iter().any(|known| text.starts_with(known)) {
        return true;
    }
    // Sound has such bytes from the start.
    let is_text =
        !start.is_empty() && !text.contains(|c: char| c.is_control() && !c.is_whitespace());
    let path = address.split(['?', '#']).next().unwrap_or(address);
    let path = path.to_lowercase();
    is_text
        && start.is_ascii()
        && (kind.contains("mpegurl")
            || kind.contains("scpls")
            || [".m3u", ".m3u8", ".pls"]
                .iter()
                .any(|end| path.ends_with(end)))
}

/// The address of an item. Never a file of this computer: another one wrote the list.
fn resolve(list: &str, item: &str) -> Option<String> {
    if is_address(item.as_ref()) {
        return Some(item.to_owned());
    }
    if item.contains("://") || item.contains('\\') {
        return None;
    }
    let base: Uri = list.parse().ok()?;
    let (scheme, host) = (base.scheme_str()?, base.authority()?);
    if let Some(rest) = item.strip_prefix("//") {
        return Some(format!("{scheme}://{rest}"));
    }
    let folder = match item.starts_with('/') {
        true => "",
        false => &base.path()[..=base.path().rfind('/')?],
    };
    Some(format!("{scheme}://{host}{folder}{item}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn knows_playlists() {
        for (start, kind, address) in [
            ("[Playlist]\nFile1", "", "http://a/"),
            ("\u{feff}#EXTM3U\n", "text/plain", "http://a/"),
            ("http://a/b\n", "", "http://a/"),
            ("live.mp3\n", "audio/x-mpegurl", "http://a/"),
            ("live.mp3\n", "", "http://a/B.M3U?x=1"),
        ] {
            assert!(is_playlist(start.as_bytes(), kind, address), "{start}");
        }
        for (start, kind, address) in [
            (&b"\xff\xfb\x90\x64"[..], "audio/mpeg", "http://a/b.m3u"),
            (b"ID3\x03\0", "audio/x-mpegurl", "http://a/"),
            (b"OggS\0", "", "http://a/b.pls"),
            (b"<html>", "text/html", "http://a/b"),
            (b"", "audio/x-scpls", "http://a/"),
        ] {
            assert!(!is_playlist(start, kind, address), "{start:?}");
        }
    }

    #[test]
    fn only_leads_to_the_internet() {
        let resolve = |item| resolve("https://a:81/b/list.m3u?x=/y", item);
        let some = |text: &str| Some(text.to_owned());
        assert_eq!(resolve("http://c/d"), some("http://c/d"));
        assert_eq!(resolve("live"), some("https://a:81/b/live"));
        assert_eq!(resolve("/etc/live"), some("https://a:81/etc/live"));
        assert_eq!(resolve("//c/d"), some("https://c/d"));
        assert_eq!(resolve("file:///etc/passwd"), None);
        assert_eq!(resolve("C:\\a.mp3"), None);
    }
}
