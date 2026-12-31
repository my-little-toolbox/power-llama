//! Titles, durations and formats of files.

use std::collections::{HashSet, VecDeque};
use std::path::{Path, PathBuf};
use std::sync::mpsc::{Receiver, channel};
use std::sync::{Arc, Condvar, Mutex, MutexGuard, PoisonError};

use lofty::config::ParseOptions;
use lofty::file::{AudioFile as _, TaggedFileExt as _};
use lofty::probe::Probe;
use lofty::tag::Accessor as _;

use crate::audio::replay::guard;
use crate::audio::stream::{is_address, without_password};
use crate::audio::{decoders, song};

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Metadata {
    pub artist: Option<String>,
    pub title: Option<String>,
    pub album: Option<String>,
    pub seconds: Option<u64>,
    pub kbps: Option<u32>,
    pub hertz: Option<u32>,
    pub channels: Option<u8>,
    /// Names that some formats have, such as modules.
    pub samples: Vec<String>,
    pub instruments: Vec<String>,
    pub copyright: Option<String>,
    /// The number of this song in its file, and how many there are.
    pub song: Option<(u32, u32)>,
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

/// The name of a file, or a whole address: its end alone, such as `stream.mp3`, says nothing.
pub fn file_title(path: &Path) -> String {
    if is_address(path) {
        return without_password(&path.to_string_lossy());
    }
    let (file, song) = song::split(path);
    let name = file.file_stem().unwrap_or(file.as_os_str());
    let name = name.to_string_lossy();
    song.map_or_else(|| name.to_string(), |song| format!("{name} ({song})"))
}

/// Reads what the file says. Empty when it cannot be read: the player will tell why.
pub fn read(path: &Path) -> Metadata {
    guard(|| read_unguarded(path)).unwrap_or_default()
}

fn read_unguarded(path: &Path) -> Metadata {
    if let Some(metadata) = ask_plugins(path) {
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

/// `None` when no plugin plays the file.
fn ask_plugins(path: &Path) -> Option<Metadata> {
    let Ok(about) = decoders::about(path)? else {
        return Some(Metadata::default());
    };
    let seconds = about.duration().map(|duration| duration.as_secs());
    let seconds = seconds.filter(|seconds| *seconds > 0);
    let bits = song::file(path).metadata().map_or(0, |file| file.len() * 8);
    let text = |text: String| Some(text).filter(|text| !text.is_empty());
    let song = about.song.unwrap_or_default();
    // They all have the title of the file. As many digits everywhere, for the order of the titles.
    let digits = song.count.to_string().len();
    let number = format!(" ({:0digits$}/{})", song.number, song.count);
    let title = text(about.title).map(|title| match song.count {
        0 | 1 => title,
        _ => title + &number,
    });
    Some(Metadata {
        title,
        artist: text(song.artist),
        copyright: text(song.copyright),
        song: (song.count > 1).then_some((song.number, song.count)),
        seconds,
        kbps: seconds.map(|seconds| bits.div_ceil(1000 * seconds) as u32),
        hertz: Some(about.rate),
        channels: u8::try_from(about.channels).ok(),
        samples: about.samples,
        instruments: about.instruments,
        ..Metadata::default()
    })
}

/// An entry of the playlist and its file.
pub type Job = (u64, PathBuf);

/// What is left to read, by order of urgency.
#[derive(Default)]
struct Queue {
    /// Always read, even again.
    now: VecDeque<Job>,
    /// The lines on the screen.
    shown: Vec<Job>,
    rest: VecDeque<Job>,
    /// Those of `shown` and `rest` already read: a file may be in both.
    done: HashSet<u64>,
    closed: bool,
}

impl Queue {
    fn next(&mut self) -> Option<Job> {
        let job = self.now.pop_front().or_else(|| {
            self.shown.retain(|(id, _)| !self.done.contains(id));
            (!self.shown.is_empty()).then(|| self.shown.remove(0))
        });
        let job = job.or_else(|| {
            std::iter::from_fn(|| self.rest.pop_front()).find(|(id, _)| !self.done.contains(id))
        })?;
        self.done.insert(job.0);
        Some(job)
    }
}

type Shared = (Mutex<Queue>, Condvar);

/// Reads files one after the other in the background.
pub struct Reader {
    shared: Arc<Shared>,
    results: Receiver<(Job, Metadata)>,
}

impl Reader {
    /// `wake` is called after each result, from another thread.
    pub fn new(wake: impl Fn() + Send + 'static) -> Self {
        let shared = Arc::new(Shared::default());
        let (sender, results) = channel();
        let queue = shared.clone();
        std::thread::Builder::new()
            .name("metadata".to_owned())
            .spawn(move || {
                while let Some(job) = wait(&queue) {
                    let metadata = read(&job.1);
                    if sender.send((job, metadata)).is_err() {
                        return;
                    }
                    wake();
                }
            })
            .expect("a thread for the metadata");
        Self { shared, results }
    }

    fn change(&self, change: impl FnOnce(&mut Queue)) {
        change(&mut lock(&self.shared.0));
        self.shared.1.notify_one();
    }

    /// Before all the others.
    pub fn request(&self, id: u64, path: &Path) {
        self.change(|queue| queue.now.push_back((id, path.to_owned())));
    }

    /// The lines on the screen that were not read. They replace those of the last time.
    pub fn show(&self, jobs: Vec<Job>) {
        self.change(|queue| queue.shown = jobs);
    }

    /// What to read when nothing else is left, instead of what it was.
    pub fn read_later(&self, jobs: Vec<Job>) {
        self.change(|queue| {
            queue.rest = jobs.into();
            queue.done.clear();
        });
    }

    /// After all the others.
    pub fn read_also(&self, jobs: Vec<Job>) {
        self.change(|queue| queue.rest.extend(jobs));
    }

    /// Nothing is left, but maybe the file being read.
    pub fn is_idle(&self) -> bool {
        let queue = lock(&self.shared.0);
        queue.now.is_empty() && queue.shown.is_empty() && queue.rest.is_empty()
    }

    pub fn next_result(&self) -> Option<(Job, Metadata)> {
        self.results.try_recv().ok()
    }
}

impl Drop for Reader {
    fn drop(&mut self) {
        self.change(|queue| queue.closed = true);
    }
}

fn lock(queue: &Mutex<Queue>) -> MutexGuard<'_, Queue> {
    queue.lock().unwrap_or_else(PoisonError::into_inner)
}

/// The next file to read, once there is one. `None` when the reader is gone.
fn wait((queue, changed): &Shared) -> Option<Job> {
    let mut queue = lock(queue);
    loop {
        if queue.closed {
            return None;
        }
        if let Some(job) = queue.next() {
            return Some(job);
        }
        queue = changed.wait(queue).unwrap_or_else(PoisonError::into_inner);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_the_lines_on_the_screen_first() {
        let jobs = |ids: &[u64]| {
            ids.iter()
                .map(|id| (*id, PathBuf::new()))
                .collect::<Vec<_>>()
        };
        let mut queue = Queue {
            shown: jobs(&[7, 8]),
            rest: jobs(&[1, 2, 7, 8, 9]).into(),
            ..Queue::default()
        };
        let next = |queue: &mut Queue| queue.next().map(|(id, _)| id);
        assert_eq!(next(&mut queue), Some(7));
        queue.now.push_back((7, PathBuf::new()));
        assert_eq!(next(&mut queue), Some(7));
        assert_eq!(next(&mut queue), Some(8));
        assert_eq!(next(&mut queue), Some(1));
        // Scrolled.
        queue.shown = jobs(&[8, 9]);
        assert_eq!(next(&mut queue), Some(9));
        assert_eq!(next(&mut queue), Some(2));
        assert_eq!(next(&mut queue), None);
        assert!(queue.rest.is_empty());
    }
}
