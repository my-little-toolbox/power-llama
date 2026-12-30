//! Titles, durations and formats of files.

use std::fs::File;
use std::io::Seek as _;
use std::path::{Path, PathBuf};
use std::sync::mpsc::{Receiver, Sender, channel};

use lofty::config::ParseOptions;
use lofty::file::{AudioFile as _, TaggedFileExt as _};
use lofty::probe::Probe;
use lofty::tag::Accessor as _;

use crate::audio::module::{self, About};
use crate::audio::{midi, replay};

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Metadata {
    pub artist: Option<String>,
    pub title: Option<String>,
    pub album: Option<String>,
    pub seconds: Option<u64>,
    pub kbps: Option<u32>,
    pub hertz: Option<u32>,
    pub channels: Option<u8>,
    /// Of a module.
    pub samples: Vec<String>,
    pub instruments: Vec<String>,
}

impl Metadata {
    /// `Artist - Title`, or the name of the file.
    pub fn display_title(&self, path: &Path) -> String {
        match (&self.artist, &self.title) {
            (Some(artist), Some(title)) => format!("{artist} - {title}"),
            (None, Some(title)) => title.clone(),
            _ => file_title(path),
        }
    }
}

pub fn file_title(path: &Path) -> String {
    path.file_stem()
        .unwrap_or(path.as_os_str())
        .to_string_lossy()
        .into_owned()
}

/// Reads what the file says. Empty when it cannot be read: the player will tell why.
pub fn read(path: &Path) -> Metadata {
    if let Some(metadata) = read_notes(path) {
        return metadata;
    }
    let options = ParseOptions::new().read_cover_art(false);
    let Some(file) = Probe::open(path)
        .ok()
        .and_then(|probe| probe.options(options).guess_file_type().ok())
        .and_then(|probe| probe.read().ok())
    else {
        return Metadata::default();
    };
    let tag = file.primary_tag().or_else(|| file.first_tag());
    let clean = |text: Option<std::borrow::Cow<'_, str>>| {
        text.map(|t| t.trim().to_owned()).filter(|t| !t.is_empty())
    };
    let properties = file.properties();
    let seconds = properties.duration().as_secs();
    Metadata {
        artist: clean(tag.and_then(|t| t.artist())),
        title: clean(tag.and_then(|t| t.title())),
        album: clean(tag.and_then(|t| t.album())),
        seconds: (seconds > 0).then_some(seconds),
        kbps: properties.audio_bitrate().or(properties.overall_bitrate()),
        hertz: properties.sample_rate(),
        channels: properties.channels(),
        ..Metadata::default()
    }
}

/// A module or a MIDI file. `None` when it is something else.
fn read_notes(path: &Path) -> Option<Metadata> {
    let mut file = File::open(path).ok()?;
    let about = if let Some(module) = module::load(path, &mut file) {
        module.map(|module| module::about(&module))
    } else {
        file.rewind().ok()?;
        midi::load(&mut file)?.map(|midi| About {
            duration: Some(midi::total_duration(&midi)),
            ..About::default()
        })
    };
    let Ok(about) = about else {
        return Some(Metadata::default());
    };
    let seconds = about.duration.map(|duration| duration.as_secs());
    let seconds = seconds.filter(|seconds| *seconds > 0);
    let bits = file.metadata().map_or(0, |file| file.len() * 8);
    Some(Metadata {
        title: Some(about.title).filter(|title| !title.is_empty()),
        seconds,
        kbps: seconds.map(|seconds| bits.div_ceil(1000 * seconds) as u32),
        hertz: Some(replay::RATE.get()),
        channels: Some(replay::CHANNELS.get() as u8),
        samples: about.samples,
        instruments: about.instruments,
        ..Metadata::default()
    })
}

/// Reads files one after the other in the background.
pub struct Reader {
    requests: Sender<(u64, PathBuf)>,
    results: Receiver<(u64, Metadata)>,
}

impl Reader {
    /// `wake` is called after each result, from another thread.
    pub fn new(wake: impl Fn() + Send + 'static) -> Self {
        let (requests, received) = channel::<(u64, PathBuf)>();
        let (sender, results) = channel();
        std::thread::Builder::new()
            .name("metadata".to_owned())
            .spawn(move || {
                for (id, path) in received {
                    if sender.send((id, read(&path))).is_err() {
                        return;
                    }
                    wake();
                }
            })
            .expect("a thread for the metadata");
        Self { requests, results }
    }

    pub fn request(&self, id: u64, path: &Path) {
        let _ = self.requests.send((id, path.to_owned()));
    }

    pub fn next_result(&self) -> Option<(u64, Metadata)> {
        self.results.try_recv().ok()
    }
}
