//! Durations of the songs that never end by themselves. A list knows them, that the user may have: that of the High
//! Voltage SID Collection. The others play for the time that the user chose.

use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, SystemTime};

use md5::{Digest as _, Md5};

/// Where the list is in the collection.
const LIST: &str = "DOCUMENTS/Songlengths.md5";
/// Larger ones are something else, in bytes.
const LARGEST: u64 = 64 << 20;
/// Without a choice, in seconds.
pub const USUAL: u32 = 180;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Settings {
    /// Of the songs that no list knows.
    pub seconds: u32,
    /// The file chosen by the user. `None`: that of the collection where a file is.
    pub list: Option<PathBuf>,
}

static CHOSEN: Mutex<Settings> = Mutex::new(Settings {
    seconds: USUAL,
    list: None,
});

/// In milliseconds, for each song of a file, by MD5 of the file.
type List = HashMap<[u8; 16], Vec<u32>>;

/// The last one that was read.
struct Kept {
    path: PathBuf,
    date: Option<SystemTime>,
    list: Arc<List>,
}

static KEPT: Mutex<Option<Kept>> = Mutex::new(None);

pub fn choose(settings: Settings) {
    *CHOSEN.lock().unwrap_or_else(PoisonError::into_inner) = settings;
}

/// `song`: from 1.
pub fn of(path: &Path, data: &[u8], song: u32) -> Duration {
    let settings = CHOSEN
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .clone();
    let around = path.ancestors().skip(1).map(|folder| folder.join(LIST));
    let mut lists = settings.list.into_iter().chain(around);
    let sum: [u8; 16] = Md5::digest(data).into();
    let known = lists.find_map(|path| {
        let list = read(&path)?;
        let length = *list.get(&sum)?.get(song as usize - 1)?;
        (length > 0).then(|| Duration::from_millis(length.into()))
    });
    known.unwrap_or(Duration::from_secs(settings.seconds.into()))
}

/// `None` when there is none.
fn read(path: &Path) -> Option<Arc<List>> {
    let file = path.metadata().ok().filter(|file| file.is_file())?;
    if file.len() > LARGEST {
        return None;
    }
    let date = file.modified().ok();
    let mut kept = KEPT.lock().unwrap_or_else(PoisonError::into_inner);
    if let Some(kept) = &*kept
        && kept.path == path
        && kept.date == date
    {
        return Some(kept.list.clone());
    }
    let list = Arc::new(parse(&String::from_utf8_lossy(&fs::read(path).ok()?)));
    *kept = Some(Kept {
        path: path.to_owned(),
        date,
        list: list.clone(),
    });
    Some(list)
}

/// Lines such as `0123456789abcdef0123456789abcdef=1:02 0:03.456`.
fn parse(text: &str) -> List {
    let line = |line: &str| {
        let (sum, lengths) = line.split_once('=')?;
        let sum = u128::from_str_radix(sum.trim(), 16).ok()?.to_be_bytes();
        // One that cannot be read keeps the place of those after it.
        let lengths = lengths.split_whitespace();
        let lengths = lengths.map(|length| milliseconds(length).unwrap_or(0));
        Some((sum, lengths.collect()))
    };
    text.lines().filter_map(line).collect()
}

fn milliseconds(text: &str) -> Option<u32> {
    // Older lists have a letter after some of them: `0:05(G)`.
    let text = text.split('(').next()?;
    let (minutes, seconds) = text.split_once(':')?;
    let (seconds, part) = seconds.split_once('.').unwrap_or((seconds, "0"));
    let part: u32 = format!("{part:0<3}").get(..3)?.parse().ok()?;
    let minutes: u32 = minutes.parse().ok()?;
    let seconds: u32 = seconds.parse().ok()?;
    let seconds = minutes.checked_mul(60)?.checked_add(seconds)?;
    seconds.checked_mul(1000)?.checked_add(part)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_durations() {
        for (text, wanted) in [
            ("3:05", Some(185_000)),
            ("0:03.4", Some(3400)),
            ("12:00.0567", Some(720_056)),
            ("0:05(G)", Some(5000)),
            ("99999999:00", None),
            ("5", None),
            ("a:b", None),
        ] {
            assert_eq!(milliseconds(text), wanted, "{text}");
        }
    }

    #[test]
    fn finds_the_list_of_the_collection() {
        let folder = crate::plugins::tests::folder("lengths");
        let place = folder.join("MUSICIANS/L/tune.sid");
        assert_eq!(of(&place, b"llama", 1).as_secs(), u64::from(USUAL));
        fs::create_dir_all(folder.join("DOCUMENTS")).unwrap();
        let text = "[Database]\n; /MUSICIANS/L/tune.sid\nSUM=0:02 ? 0:07.5\n";
        let sum: [u8; 16] = Md5::digest(b"llama").into();
        let sum: String = sum.iter().map(|byte| format!("{byte:02x}")).collect();
        fs::write(folder.join(LIST), text.replace("SUM", &sum)).unwrap();
        let length = |song| of(&place, b"llama", song).as_millis();
        assert_eq!((length(1), length(3)), (2000, 7500));
        // Not known, or not there.
        assert_eq!((length(2), length(4)), (180_000, 180_000));
        assert_eq!(of(&place, b"another", 1).as_secs(), u64::from(USUAL));
        let _ = fs::remove_dir_all(folder);
    }
}
