//! Changes the tags of a file: ID3, Vorbis comments, MP4 and the others that lofty writes.

use std::fs;
use std::io::{self, Read as _};
use std::path::Path;
use std::str::FromStr as _;

use lofty::config::WriteOptions;
use lofty::file::{AudioFile as _, TaggedFile, TaggedFileExt as _};
use lofty::probe::Probe;
use lofty::tag::items::Timestamp;
use lofty::tag::{ItemKey, Tag};

use crate::audio::replay::guard;

/// The fields that can be changed, in the order of the window.
pub const FIELDS: [ItemKey; 7] = [
    ItemKey::TrackArtist,
    ItemKey::TrackTitle,
    ItemKey::AlbumTitle,
    ItemKey::RecordingDate,
    ItemKey::Genre,
    ItemKey::TrackNumber,
    ItemKey::Comment,
];
const DATE: usize = 3;
const TRACK: usize = 5;

/// A text for each of `FIELDS`. Empty when the file does not say.
pub type Texts = [String; FIELDS.len()];

/// `None` when the file has no tags to change, as modules and MIDI files.
pub fn read(path: &Path) -> Option<Texts> {
    let file = guard(|| open(path).ok())??;
    let tag = file.primary_tag().or_else(|| file.first_tag());
    Some(FIELDS.map(|key| tag.and_then(|tag| get(tag, key)).unwrap_or_default()))
}

fn open(path: &Path) -> Result<TaggedFile, String> {
    let probe = Probe::open(path).map_err(|e| e.to_string())?;
    let probe = probe.guess_file_type().map_err(|e| e.to_string())?;
    probe.read().map_err(|e| e.to_string())
}

fn get(tag: &Tag, key: ItemKey) -> Option<String> {
    let year = || tag.get_string(ItemKey::Year);
    let text = tag.get_string(key);
    let text = text.or_else(|| year().filter(|_| key == ItemKey::RecordingDate));
    text.map(|text| text.trim().to_owned())
}

/// Whether the date and the number of the track can be written.
pub fn are_valid(texts: &Texts) -> bool {
    let (date, track) = (texts[DATE].trim(), texts[TRACK].trim());
    (date.is_empty() || Timestamp::from_str(date).is_ok())
        && (track.is_empty() || track.parse::<u32>().is_ok())
}

/// Writes the texts that changed in all the tags of the file. The rest of the tags stays: pictures,
/// lyrics, ReplayGain...
///
/// A copy is modified, then takes the place of the file: what plays goes on with the old one, and a
/// failure leaves it as it was.
pub fn write(path: &Path, before: &Texts, after: &Texts) -> Result<(), String> {
    // The file itself, and not the link that leads to it.
    let path = fs::canonicalize(path).map_err(|e| e.to_string())?;
    let mut name = std::ffi::OsString::from(".");
    name.push(path.file_name().unwrap_or_default());
    name.push(".power-llama");
    let copy = path.with_file_name(name);
    let result = fs::copy(&path, &copy)
        .map_err(|e| e.to_string())
        .and_then(|_| {
            let changed = guard(|| change(&copy, before, after));
            changed.unwrap_or_else(|| Err("the file is damaged".to_owned()))
        })
        .and_then(|()| fs::rename(&copy, &path).map_err(|e| e.to_string()));
    if result.is_err() {
        let _ = fs::remove_file(&copy);
    }
    result
}

fn change(path: &Path, before: &Texts, after: &Texts) -> Result<(), String> {
    let mut file = open(path)?;
    let kind = file.primary_tag_type();
    if file.primary_tag().is_none() {
        // The other tags may be those that few programs read, such as ID3v1.
        let mut tag = Tag::new(kind);
        set(&mut tag, &Texts::default(), after);
        file.insert_tag(tag);
    }
    let kinds: Vec<_> = file.tags().iter().map(Tag::tag_type).collect();
    for tag in kinds {
        if let Some(tag) = file.tag_mut(tag) {
            set(tag, before, after);
        }
    }
    let mut options = WriteOptions::default();
    // Of the oldest tags: 30 characters in a Western encoding.
    options.implicit_truncation(true).lossy_text_encoding(true);
    options.use_id3v23(has_id3v23(path).map_err(|e| e.to_string())?);
    file.save_to_path(path, options)
        .map_err(|e| e.to_string())?;
    // Windows refuses to do it with a file open to be read.
    let file = fs::OpenOptions::new().write(true).open(path);
    file.and_then(|file| file.sync_all())
        .map_err(|e| e.to_string())
}

fn set(tag: &mut Tag, before: &Texts, after: &Texts) {
    let texts = before.iter().zip(after);
    for (key, (before, after)) in FIELDS.into_iter().zip(texts) {
        let after = after.trim();
        if before == after {
            continue;
        }
        if key == ItemKey::RecordingDate {
            tag.remove_key(ItemKey::Year);
        }
        tag.remove_key(key);
        if !after.is_empty() {
            tag.insert_text(key, after.to_owned());
        }
    }
}

/// Some players do not read the next version: the file keeps its own.
fn has_id3v23(path: &Path) -> io::Result<bool> {
    let mut start = Vec::new();
    fs::File::open(path)?.take(4).read_to_end(&mut start)?;
    Ok(start == *b"ID3\x03")
}

#[cfg(test)]
mod tests {
    use super::*;
    use lofty::picture::{MimeType, Picture, PictureType};
    use lofty::tag::{TagExt as _, TagType};
    use std::path::PathBuf;

    fn copy(name: &str, folder: &str) -> PathBuf {
        let folder = format!("power-llama-tags-{folder}-{}", std::process::id());
        let folder = std::env::temp_dir().join(folder);
        fs::create_dir_all(&folder).unwrap();
        let fixtures = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures");
        let path = folder.join(name);
        fs::copy(fixtures.join(name), &path).unwrap();
        path
    }

    fn texts(texts: [&str; 7]) -> Texts {
        texts.map(str::to_owned)
    }

    #[test]
    fn changes_every_kind_of_tag() {
        for name in [
            "sine.mp3",
            "sine.flac",
            "sine.ogg",
            "sine.opus",
            "sine.spx",
            "sine.m4a",
            "sine.wav",
            "sine.aiff",
            "sine.aac",
        ] {
            let path = copy(name, "kinds");
            let before = read(&path).unwrap();
            let full = texts([
                "Été",
                "Titre",
                "Album",
                "1999-05-02",
                "Jazz",
                "7",
                "Ça va ?",
            ]);
            write(&path, &before, &full).unwrap();
            assert_eq!(read(&path).unwrap(), full, "{name}");
            let less = texts(["Été", "Autre", "", "1999", "", "", ""]);
            write(&path, &full, &less).unwrap();
            assert_eq!(read(&path).unwrap(), less, "{name}");
            // Nothing else is left in the folder.
            assert_eq!(fs::read_dir(path.parent().unwrap()).unwrap().count(), 1);
            fs::remove_dir_all(path.parent().unwrap()).unwrap();
        }
    }

    #[test]
    fn keeps_the_rest_of_the_tags() {
        for (name, kind) in [
            ("sine.mp3", TagType::Id3v2),
            ("sine.flac", TagType::VorbisComments),
            ("sine.m4a", TagType::Mp4Ilst),
        ] {
            let path = copy(name, "rest");
            let mut tag = Tag::new(kind);
            tag.insert_text(ItemKey::ReplayGainTrackGain, "-6.20 dB".to_owned());
            tag.insert_text(ItemKey::AlbumArtist, "Several".to_owned());
            let picture = Picture::unchecked(vec![1, 2, 3])
                .pic_type(PictureType::CoverFront)
                .mime_type(MimeType::Png);
            tag.push_picture(picture.build());
            tag.save_to_path(&path, WriteOptions::default()).unwrap();
            let after = texts(["A", "B", "", "", "", "", ""]);
            write(&path, &Texts::default(), &after).unwrap();
            let file = open(&path).unwrap();
            let tag = file.primary_tag().unwrap();
            let text = |key| tag.get_string(key);
            assert_eq!(text(ItemKey::ReplayGainTrackGain), Some("-6.20 dB"));
            assert_eq!(text(ItemKey::AlbumArtist), Some("Several"), "{name}");
            assert_eq!(tag.pictures()[0].data(), [1, 2, 3], "{name}");
            fs::remove_dir_all(path.parent().unwrap()).unwrap();
        }
    }

    #[test]
    fn keeps_the_versions_of_id3_and_what_it_does_not_know() {
        let path = copy("sine.mp3", "id3");
        let sound = fs::read(&path).unwrap();
        let sound = &sound[sound.len() - 1000..];
        // A private frame, that no generic tag knows, in version 2.3.
        let private = b"PRIV\0\0\0\x09\0\0owner\0\x01\x02\x03";
        let mut bytes = b"ID3\x03\0\0\0\0\0".to_vec();
        bytes.push(private.len() as u8);
        bytes.extend(private);
        let old = fs::read(&path).unwrap();
        let start = old.windows(2).position(|w| w[0] == 0xff && w[1] >= 0xe0);
        bytes.extend(&old[start.unwrap()..]);
        fs::write(&path, bytes).unwrap();
        let mut old = Tag::new(TagType::Id3v1);
        old.insert_text(ItemKey::TrackTitle, "Old".to_owned());
        old.save_to_path(&path, WriteOptions::default()).unwrap();

        let long = "A title that is longer than thirty characters";
        let after = texts(["", long, "", "2001", "", "", ""]);
        write(&path, &Texts::default(), &after).unwrap();
        assert_eq!(read(&path).unwrap(), after);
        let bytes = fs::read(&path).unwrap();
        assert!(bytes.starts_with(b"ID3\x03"));
        assert!(bytes.windows(9).any(|part| part == b"owner\0\x01\x02\x03"));
        let end = &bytes[bytes.len() - 128..];
        assert!(end.starts_with(b"TAGA title that is longer than th"));
        assert_eq!(&end[93..97], b"2001");
        assert!(bytes.windows(1000).any(|part| part == sound));
        fs::remove_dir_all(path.parent().unwrap()).unwrap();
    }

    #[test]
    fn a_failure_changes_nothing() {
        let path = copy("sine.wav", "failure");
        let before = b"a file that has no tags";
        fs::write(&path, before).unwrap();
        let after = texts(["A", "", "", "", "", "", ""]);
        assert!(read(&path).is_none());
        assert!(write(&path, &Texts::default(), &after).is_err());
        assert_eq!(fs::read(&path).unwrap(), before);
        assert_eq!(fs::read_dir(path.parent().unwrap()).unwrap().count(), 1);
        fs::remove_dir_all(path.parent().unwrap()).unwrap();
    }

    #[test]
    fn checks_the_date_and_the_track() {
        let valid = |date, track| are_valid(&texts(["", "", "", date, "", track, ""]));
        assert!(valid("", "") && valid("1999", "3") && valid("1999-05-02", ""));
        assert!(!valid("May", "") && !valid("", "3/12") && !valid("", "-1"));
    }
}
