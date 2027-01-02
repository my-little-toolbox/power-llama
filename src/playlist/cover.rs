//! The covers of albums: in the tags of a file, or next to it in its folder.

use std::fs::{self, File};
use std::io::{BufReader, Cursor, Read as _};
use std::path::{Path, PathBuf};
use std::sync::mpsc::{Receiver, Sender, channel};

use image::{ImageReader, Limits, RgbaImage};
use lofty::file::TaggedFileExt as _;
use lofty::picture::{Picture, PictureType};
use lofty::probe::Probe;

use crate::audio::replay::guard;
use crate::audio::song;

/// The longest side of what is given, in pixels: enough for where it is shown, on a screen with a scale of 200 %.
const SIDE: u32 = 544;
/// The largest file read in a folder, in bytes.
const LARGEST: u64 = 32 << 20;
/// The longest side of a picture that is decoded, in pixels, and the memory that it may take.
const LONGEST: u32 = 10_000;
const MEMORY: u64 = 512 << 20;

/// Names of the files, the best ones first.
const NAMES: [&str; 5] = ["cover", "folder", "front", "album", "albumart"];
const EXTENSIONS: [&str; 3] = ["jpg", "jpeg", "png"];

/// That of the file, or else that of its folder. `None` also when they cannot be read.
fn find(path: &Path) -> Option<RgbaImage> {
    let path = song::file(path);
    guard(|| in_tags(path))
        .flatten()
        .or_else(|| guard(|| in_folder(path.parent()?)).flatten())
}

fn in_tags(path: &Path) -> Option<RgbaImage> {
    let file = Probe::open(path)
        .ok()?
        .guess_file_type()
        .ok()?
        .read()
        .ok()?;
    let mut pictures: Vec<&Picture> = file.tags().iter().flat_map(|tag| tag.pictures()).collect();
    pictures.sort_by_key(|picture| match picture.pic_type() {
        PictureType::CoverFront => 0,
        PictureType::Icon | PictureType::OtherIcon => 2,
        _ => 1,
    });
    pictures
        .into_iter()
        .find_map(|picture| decode(picture.data(), SIDE))
}

fn in_folder(folder: &Path) -> Option<RgbaImage> {
    let rank = |path: &Path| {
        let extension = path.extension()?.to_str()?.to_lowercase();
        let name = path.file_stem()?.to_str()?.to_lowercase();
        let known = EXTENSIONS.contains(&extension.as_str());
        NAMES.iter().position(|one| known && *one == name)
    };
    let files = fs::read_dir(folder).ok()?.flatten().map(|file| file.path());
    let mut found: Vec<(usize, PathBuf)> = files
        .filter_map(|path| Some((rank(&path)?, path)))
        .collect();
    found.sort();
    found.into_iter().find_map(|(_, path)| {
        // Not a pipe, which would never end.
        if !fs::metadata(&path).ok()?.is_file() {
            return None;
        }
        let mut data = Vec::new();
        let file = BufReader::new(File::open(&path).ok()?);
        file.take(LARGEST + 1).read_to_end(&mut data).ok()?;
        (data.len() as u64 <= LARGEST).then(|| decode(&data, SIDE))?
    })
}

/// `side`: the longest one of what is given, in pixels.
pub fn decode(data: &[u8], side: u32) -> Option<RgbaImage> {
    let mut reader = ImageReader::new(Cursor::new(data))
        .with_guessed_format()
        .ok()?;
    let mut limits = Limits::default();
    limits.max_image_width = Some(LONGEST);
    limits.max_image_height = Some(LONGEST);
    limits.max_alloc = Some(MEMORY);
    reader.limits(limits);
    let picture = guard(|| reader.decode().ok()).flatten()?;
    let picture = if picture.width().max(picture.height()) > side {
        picture.thumbnail(side, side)
    } else {
        picture
    };
    Some(picture.into_rgba8())
}

/// Reads covers in the background. Only the last one that was asked for matters.
pub struct Covers {
    wanted: Sender<PathBuf>,
    found: Receiver<(PathBuf, Option<RgbaImage>)>,
}

impl Covers {
    /// `wake` is called after each result, from another thread.
    pub fn new(wake: impl Fn() + Send + 'static) -> Self {
        let (wanted, paths) = channel::<PathBuf>();
        let (sender, found) = channel();
        std::thread::Builder::new()
            .name("covers".to_owned())
            .spawn(move || {
                while let Ok(path) = paths.recv() {
                    let path = paths.try_iter().last().unwrap_or(path);
                    let cover = find(&path);
                    if sender.send((path, cover)).is_err() {
                        return;
                    }
                    wake();
                }
            })
            .expect("a thread for the covers");
        Self { wanted, found }
    }

    pub fn request(&self, path: PathBuf) {
        // The thread only ends with this.
        _ = self.wanted.send(path);
    }

    pub fn next_result(&self) -> Option<(PathBuf, Option<RgbaImage>)> {
        self.found.try_recv().ok()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use image::{ImageFormat, Rgba};
    use lofty::config::WriteOptions;
    use lofty::picture::MimeType;
    use lofty::tag::{Tag, TagExt as _, TagType};

    fn folder(name: &str) -> PathBuf {
        let name = format!("power-llama-cover-{name}-{}", std::process::id());
        let folder = std::env::temp_dir().join(name);
        fs::create_dir_all(&folder).unwrap();
        folder
    }

    fn sound(name: &str, folder: &Path) -> PathBuf {
        let fixtures = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures");
        let path = folder.join(name);
        fs::copy(fixtures.join(name), &path).unwrap();
        path
    }

    fn picture(width: u32, height: u32, red: u8) -> Vec<u8> {
        let picture = RgbaImage::from_pixel(width, height, Rgba([red, 0, 0, 255]));
        let mut data = Cursor::new(Vec::new());
        picture.write_to(&mut data, ImageFormat::Png).unwrap();
        data.into_inner()
    }

    fn red(path: &Path) -> Option<u8> {
        find(path).map(|cover| cover.get_pixel(0, 0)[0])
    }

    #[test]
    fn the_front_cover_of_the_file_comes_first() {
        for (name, kind) in [
            ("sine.mp3", TagType::Id3v2),
            ("sine.flac", TagType::VorbisComments),
            ("sine.ogg", TagType::VorbisComments),
            ("sine.opus", TagType::VorbisComments),
            ("sine.m4a", TagType::Mp4Ilst),
        ] {
            let folder = folder("tags");
            let path = sound(name, &folder);
            fs::write(folder.join("cover.png"), picture(4, 4, 30)).unwrap();
            assert_eq!(red(&path), Some(30), "{name}");
            let mut tag = Tag::new(kind);
            // The tags of MP4 do not say what a picture shows.
            let pictures = [(PictureType::CoverBack, 10), (PictureType::CoverFront, 20)];
            let kept = usize::from(kind == TagType::Mp4Ilst);
            for (shows, red) in &pictures[kept..] {
                let picture = Picture::unchecked(picture(4, 4, *red))
                    .pic_type(*shows)
                    .mime_type(MimeType::Png);
                tag.push_picture(picture.build());
            }
            tag.save_to_path(&path, WriteOptions::default()).unwrap();
            assert_eq!(red(&path), Some(20), "{name}");
            fs::remove_dir_all(folder).unwrap();
        }
    }

    #[test]
    fn looks_for_the_usual_names_in_the_folder() {
        let folder = folder("names");
        let path = sound("sine.wav", &folder);
        assert_eq!(red(&path), None);
        fs::write(folder.join("holidays.png"), picture(4, 4, 1)).unwrap();
        assert_eq!(red(&path), None);
        fs::write(folder.join("Folder.PNG"), picture(4, 4, 2)).unwrap();
        assert_eq!(red(&path), Some(2));
        // Damaged: the next one is taken.
        fs::write(folder.join("cover.jpg"), "nothing").unwrap();
        assert_eq!(red(&path), Some(2));
        // The number of a song is not in the name of the file.
        let song = song::of(&path, 3).unwrap();
        assert_eq!(red(&song), Some(2));
        fs::remove_dir_all(folder).unwrap();
    }

    #[test]
    fn large_pictures_are_reduced_or_refused() {
        let wide = decode(&picture(SIDE * 2, SIDE, 9), SIDE).unwrap();
        assert_eq!(wide.dimensions(), (SIDE, SIDE / 2));
        let small = decode(&picture(3, 5, 9), SIDE).unwrap();
        assert_eq!(small.dimensions(), (3, 5));
        assert!(decode(&picture(LONGEST + 1, 1, 9), SIDE).is_none());
    }

    #[test]
    fn a_thread_reads_what_is_asked() {
        let folder = folder("thread");
        let path = sound("sine.wav", &folder);
        fs::write(folder.join("front.png"), picture(4, 4, 7)).unwrap();
        let (sender, woken) = channel();
        let covers = Covers::new(move || _ = sender.send(()));
        covers.request(path.clone());
        woken
            .recv_timeout(std::time::Duration::from_secs(20))
            .unwrap();
        let (from, cover) = covers.next_result().unwrap();
        assert_eq!(from, path);
        assert!(cover.is_some());
        fs::remove_dir_all(folder).unwrap();
    }
}
