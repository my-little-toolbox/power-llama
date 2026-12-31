//! Songs of a same file: `tune.sid#3` is the third one of `tune.sid`. A path says it all, for playlists, bookmarks
//! and the command line to keep it.

use std::path::{Path, PathBuf};

/// More digits are something else.
const DIGITS: usize = 3;

/// The file, and the number of a song from 1. `None`: the whole file.
pub fn split(path: &Path) -> (&Path, Option<u32>) {
    let song = path.to_str().and_then(|text| {
        let (file, number) = text.rsplit_once('#')?;
        // `Song #3` is a name.
        let extension = Path::new(file).extension()?.to_str()?;
        let is_extension = extension.bytes().all(|b| b.is_ascii_alphanumeric());
        let is_number = (1..=DIGITS).contains(&number.len())
            && !number.starts_with('0')
            && number.bytes().all(|b| b.is_ascii_digit());
        (is_extension && is_number).then_some((Path::new(file), number.parse().ok()?))
    });
    song.map_or((path, None), |(file, number)| (file, Some(number)))
}

/// The path of the file, without the song.
pub fn file(path: &Path) -> &Path {
    split(path).0
}

/// `None` when the path of the file cannot be written as text.
pub fn of(file: &Path, number: u32) -> Option<PathBuf> {
    let file = file.to_str()?;
    Some(format!("{file}#{number}").into())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_the_song_in_a_path() {
        let path = of(Path::new("/a#1/tune.sid"), 12).unwrap();
        assert_eq!(path, Path::new("/a#1/tune.sid#12"));
        assert_eq!(split(&path), (Path::new("/a#1/tune.sid"), Some(12)));
        for path in [
            "tune.sid",
            "/a.b#1/tune",
            "Song #3",
            "Vol. 2 #3",
            "tune.sid#",
            "tune.sid#0",
            "tune.sid#03",
            "tune.sid#1234",
            "tune.sid#a",
            "http://radio.example/a.sid#x",
        ] {
            let path = Path::new(path);
            assert_eq!(split(path), (path, None));
        }
    }
}
