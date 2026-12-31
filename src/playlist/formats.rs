//! Playlist files: M3U, M3U8 and PLS.

use std::collections::BTreeMap;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use super::Entry;
use crate::audio::song;
use crate::audio::stream::is_address;
use crate::config::write_atomically;
use crate::link;

pub fn is_playlist(path: &Path) -> bool {
    path.extension()
        .and_then(|e| e.to_str())
        .is_some_and(|e| EXTENSIONS.contains(&e.to_lowercase().as_str()))
}

/// Extensions of playlists, in lower case.
pub const EXTENSIONS: [&str; 3] = ["m3u8", "m3u", "pls"];

/// An item of a playlist file.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Item {
    pub path: PathBuf,
    pub title: Option<String>,
    pub seconds: Option<u64>,
}

pub fn read(path: &Path) -> io::Result<Vec<Item>> {
    let mut items = parse(&decode(&fs::read(path)?));
    // Only here: a list from the Internet never leads to a file of this computer.
    for item in &mut items {
        item.path = link::opened(std::mem::take(&mut item.path).into()).into();
    }
    let folder = path.parent().unwrap_or(Path::new(""));
    // The other kinds of addresses cannot be played.
    items.retain(|item| is_address(&item.path) || !item.path.to_string_lossy().contains("://"));
    for item in items.iter_mut().filter(|item| !is_address(&item.path)) {
        item.path = resolve(folder, &item.path);
    }
    Ok(items)
}

/// The items as they are written: their paths may be relative.
pub(crate) fn parse(text: &str) -> Vec<Item> {
    if text.trim_start().to_lowercase().starts_with("[playlist]") {
        read_pls(text)
    } else {
        read_m3u(text)
    }
}

/// UTF-8, or else the Western encoding of the playlists of the time.
pub(crate) fn decode(bytes: &[u8]) -> String {
    let bytes = bytes.strip_prefix(b"\xef\xbb\xbf").unwrap_or(bytes);
    match str::from_utf8(bytes) {
        Ok(text) => text.to_owned(),
        Err(_) => bytes.iter().map(|&b| char::from(b)).collect(),
    }
}

/// Paths are relative to the playlist, and those written by Windows have backslashes.
fn resolve(folder: &Path, path: &Path) -> PathBuf {
    let path = path.strip_prefix(".").unwrap_or(path);
    let direct = folder.join(path);
    let text = path.to_string_lossy();
    if cfg!(not(windows)) && text.contains('\\') && !song::file(&direct).exists() {
        let unix = folder.join(text.replace('\\', "/"));
        if song::file(&unix).exists() {
            return unix;
        }
    }
    direct
}

fn read_m3u(text: &str) -> Vec<Item> {
    let mut items = Vec::new();
    let mut info = (None, None);
    for line in text.lines().map(str::trim).filter(|l| !l.is_empty()) {
        if let Some(rest) = line.strip_prefix("#EXTINF:") {
            let (seconds, title) = rest.split_once(',').unwrap_or((rest, ""));
            let title = title.trim();
            info = (
                (!title.is_empty()).then(|| title.to_owned()),
                // -1 when unknown. Attributes may follow the number.
                seconds
                    .split_whitespace()
                    .next()
                    .and_then(|s| s.parse().ok()),
            );
        } else if !line.starts_with('#') {
            let (title, seconds) = std::mem::take(&mut info);
            items.push(Item {
                path: line.into(),
                title,
                seconds,
            });
        }
    }
    items
}

fn read_pls(text: &str) -> Vec<Item> {
    #[derive(Default)]
    struct Line<'a> {
        file: Option<&'a str>,
        title: Option<&'a str>,
        length: Option<&'a str>,
    }
    // By number: some are missing.
    let mut lines = BTreeMap::<u32, Line>::new();
    for (key, value) in text.lines().filter_map(|line| line.split_once('=')) {
        let key = key.trim().to_ascii_lowercase();
        let Some(end) = key.find(|c: char| c.is_ascii_digit()) else {
            continue;
        };
        let (name, number) = key.split_at(end);
        let Ok(number) = number.parse() else { continue };
        let line = lines.entry(number).or_default();
        let place = match name {
            "file" => &mut line.file,
            "title" => &mut line.title,
            "length" => &mut line.length,
            _ => continue,
        };
        place.get_or_insert(value.trim());
    }
    let item = |line: Line| {
        Some(Item {
            path: line.file.filter(|file| !file.is_empty())?.into(),
            title: line
                .title
                .filter(|title| !title.is_empty())
                .map(str::to_owned),
            seconds: line.length.and_then(|length| length.parse().ok()),
        })
    };
    lines.into_values().filter_map(item).collect()
}

/// Writes the format that the extension of `path` asks for. Files next to the playlist are
/// written without their folder, so that both can move together.
pub fn write(path: &Path, entries: &[Entry]) -> io::Result<()> {
    let folder = path.parent().unwrap_or(Path::new(""));
    let name = |entry: &Entry| {
        let relative = entry.path.strip_prefix(folder).unwrap_or(&entry.path);
        let name = relative.to_string_lossy();
        // It would be a comment, or lose its spaces.
        let is_special = name.starts_with(|c: char| c == '#' || c.is_whitespace());
        if is_special {
            format!("./{name}")
        } else {
            name.into_owned()
        }
    };
    // Some tags have several lines.
    let title = |entry: &Entry| entry.title.replace(char::is_control, " ");
    let seconds = |entry: &Entry| entry.seconds.map_or(-1, |s| s as i64);
    let is_pls = path
        .extension()
        .is_some_and(|e| e.eq_ignore_ascii_case("pls"));
    let mut text = String::new();
    if is_pls {
        text += "[playlist]\n";
        for (i, entry) in entries.iter().enumerate() {
            let n = i + 1;
            text += &format!("File{n}={}\n", name(entry));
            text += &format!("Title{n}={}\n", title(entry));
            text += &format!("Length{n}={}\n", seconds(entry));
        }
        text += &format!("NumberOfEntries={}\nVersion=2\n", entries.len());
    } else {
        text += "#EXTM3U\n";
        for entry in entries {
            text += &format!("#EXTINF:{},{}\n", seconds(entry), title(entry));
            text += &format!("{}\n", name(entry));
        }
    }
    write_atomically(path, text)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_m3u() {
        let items = read_m3u("#EXTM3U\n#EXTINF:123,Artist - Title\nsong.mp3\n\nC:\\a.mp3\n");
        assert_eq!(items.len(), 2);
        assert_eq!(items[0].title.as_deref(), Some("Artist - Title"));
        assert_eq!(items[0].seconds, Some(123));
        assert_eq!(items[1].title, None);
    }

    #[test]
    fn reads_pls() {
        let items = read_pls("[playlist]\nFile1=a.mp3\nTitle1=A\nLength1=-1\nfile2=b.mp3\n");
        assert_eq!(items.len(), 2);
        assert_eq!(items[0].title.as_deref(), Some("A"));
        assert_eq!(items[0].seconds, None);
    }

    #[test]
    fn reads_a_pls_with_holes() {
        let items = read_pls(
            "[playlist]\nNumberOfEntries=3\nFile3=c.mp3\nTitle3=\nFile1=a.mp3\nTitle2=B\n",
        );
        let paths: Vec<_> = items
            .iter()
            .map(|item| item.path.to_str().unwrap())
            .collect();
        assert_eq!(paths, ["a.mp3", "c.mp3"]);
        assert_eq!(items[1].title, None);
        // Each line is only read once.
        let long: String = (0..100_000).map(|n| format!("File{n}=a.mp3\n")).collect();
        let start = std::time::Instant::now();
        assert_eq!(read_pls(&long).len(), 100_000);
        assert!(start.elapsed() < std::time::Duration::from_secs(10));
    }

    #[test]
    fn keeps_names_that_look_like_something_else() {
        let folder = std::env::temp_dir().join(format!("power-llama-names-{}", std::process::id()));
        fs::create_dir_all(&folder).unwrap();
        let names = ["#1 hit.mp3", " space.mp3", "plain.mp3"];
        let mut entries = names.map(|name| Entry {
            id: 1,
            path: folder.join(name),
            title: "A".to_owned(),
            album: None,
            seconds: None,
            read: false,
        });
        entries[1].id = 2;
        for list in ["list.m3u8", "list.pls"] {
            let path = folder.join(list);
            write(&path, &entries).unwrap();
            let read: Vec<_> = read(&path)
                .unwrap()
                .into_iter()
                .map(|item| item.path)
                .collect();
            // As texts: `./` is gone too.
            let texts = read.iter().map(|path| path.as_os_str());
            assert!(
                texts.eq(entries.iter().map(|entry| entry.path.as_os_str())),
                "{read:?}"
            );
        }
        fs::remove_dir_all(&folder).unwrap();
    }

    #[test]
    fn reads_old_encodings() {
        assert_eq!(decode(b"\xe9t\xe9.mp3"), "été.mp3");
        assert_eq!(decode("\u{feff}été.mp3".as_bytes()), "été.mp3");
    }

    #[test]
    fn keeps_addresses() {
        let folder = std::env::temp_dir().join(format!("power-llama-net-{}", std::process::id()));
        fs::create_dir_all(&folder).unwrap();
        let mut list = super::super::Playlist::default();
        assert_eq!(list.add(Path::new("https://radio.example/live.m3u")), 1);
        for name in ["list.m3u8", "list.pls"] {
            let path = folder.join(name);
            write(&path, list.entries()).unwrap();
            let read = read(&path).unwrap();
            assert_eq!(read[0].path, Path::new("https://radio.example/live.m3u"));
        }
        let path = folder.join("other.m3u");
        let (file, place) = match cfg!(windows) {
            true => ("file:///C:/music/c%20d.mp3", "C:/music/c d.mp3"),
            false => ("file:///music/c%20d.mp3", "/music/c d.mp3"),
        };
        fs::write(
            &path,
            format!("mms://radio.example/\nhttp://radio.example/a\nb.mp3\n{file}\n"),
        )
        .unwrap();
        let paths = read(&path).unwrap().into_iter().map(|item| item.path);
        let expected = [
            PathBuf::from("http://radio.example/a"),
            folder.join("b.mp3"),
            PathBuf::from(place),
        ];
        assert_eq!(paths.collect::<Vec<_>>(), expected);
        fs::remove_dir_all(&folder).unwrap();
    }

    #[test]
    fn writes_what_it_reads() {
        let folder = std::env::temp_dir().join(format!("power-llama-m3u-{}", std::process::id()));
        fs::create_dir_all(&folder).unwrap();
        let entries = [Entry {
            id: 1,
            path: folder.join("a.mp3"),
            title: "A\nB".to_owned(),
            album: None,
            seconds: Some(61),
            read: false,
        }];
        for name in ["list.m3u8", "list.pls"] {
            let path = folder.join(name);
            write(&path, &entries).unwrap();
            assert!(
                !fs::read_to_string(&path)
                    .unwrap()
                    .contains(folder.to_str().unwrap())
            );
            let read = read(&path).unwrap();
            assert_eq!(read[0].path, entries[0].path);
            assert_eq!(read[0].title.as_deref(), Some("A B"));
            assert_eq!(read[0].seconds, Some(61));
        }
        fs::remove_dir_all(&folder).unwrap();
    }
}
