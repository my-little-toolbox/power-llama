//! Sounds from the Internet: radios, and files that are played while they come.
//!
//! A thread for each one waits for the network and decodes. The audio thread takes what is ready, and
//! plays silence while nothing is.

mod adts;
mod http;
mod link;
mod list;
mod titles;

use std::io::Read as _;
use std::path::Path;
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering::Relaxed};
use std::sync::mpsc::{Receiver, Sender, SyncSender, TryRecvError, channel, sync_channel};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use rodio::source::SeekError;
use rodio::{ChannelCount, Decoder, Sample, SampleRate, Source};

use super::ogg::Ogg;
use super::replay::guard;
use crate::playlist::formats::Item;
use adts::{Adts, is_adts};
use http::Connection;
use link::Link;

/// The error of a stream that stopped and did not come back. The interface has its own text.
pub const LOST: &str = "connection lost";

/// The errors of playlists. The interface has its own texts.
pub const EMPTY: &str = "the playlist has no address";
pub const HLS: &str = "HLS is not supported";

/// Blocks for each second of sound.
const BLOCKS: u32 = 10;
/// Blocks to wait for before the sound starts, or starts again.
const ENOUGH: usize = 20;
/// Blocks kept ready.
const MOST: usize = 100;

/// Attempts in a row to decode a stream that gives no sound.
const ATTEMPTS: u32 = 8;

/// Whether an entry of the playlist is on the Internet, and not a file.
pub fn is_address(path: &Path) -> bool {
    let text = path.as_os_str().to_string_lossy();
    ["http://", "https://"].iter().any(|scheme| {
        text.get(..scheme.len())
            .is_some_and(|start| start.eq_ignore_ascii_case(scheme) && text.len() > scheme.len())
    })
}

/// An address without its password, to show it.
pub fn without_password(address: &str) -> String {
    let Some((scheme, rest)) = address.split_once("://") else {
        return address.to_owned();
    };
    let end = rest.find(['/', '?', '#']).unwrap_or(rest.len());
    match rest[..end].rfind('@') {
        Some(at) => format!("{scheme}://{}", &rest[at + 1..]),
        None => address.to_owned(),
    }
}

/// What a stream says when it opens.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct About {
    /// Of the radio.
    pub name: Option<String>,
    pub kbps: Option<u32>,
    pub hertz: u32,
    pub channels: u8,
}

/// Where a stream is, for the other threads.
#[derive(Debug, Default)]
pub struct Status {
    /// Blocks that wait to be played.
    ready: AtomicUsize,
    /// Nothing comes after them.
    ended: AtomicBool,
    lost: AtomicBool,
    waiting: AtomicBool,
    /// Milliseconds played, without the silences.
    pub position: AtomicU64,
}

impl Status {
    /// In percent, while the sound waits for the network.
    pub fn buffering(&self) -> Option<u8> {
        let percent = || (self.ready.load(Relaxed) * 100 / ENOUGH).min(99) as u8;
        self.waiting.load(Relaxed).then(percent)
    }

    /// It ended because of the network.
    pub fn is_lost(&self) -> bool {
        self.lost.load(Relaxed)
    }
}

/// The thread of a stream ends when this is dropped.
#[derive(Default)]
pub struct Cancel(Arc<AtomicBool>);

impl Drop for Cancel {
    fn drop(&mut self) {
        self.0.store(true, Relaxed);
    }
}

/// What an address leads to.
pub enum Found {
    Sound(Opened),
    Playlist(Vec<Item>),
}

pub struct Opened {
    pub stream: Stream,
    pub status: Arc<Status>,
    pub about: About,
    /// Each one comes when it is heard. Empty: unknown.
    pub titles: Receiver<String>,
}

/// Connects in a thread of its own. `opened` is called there, once.
pub fn open(
    address: String,
    cancel: &Cancel,
    opened: impl FnOnce(Result<Found, String>) + Send + 'static,
) {
    let cancelled = cancel.0.clone();
    std::thread::Builder::new()
        .name("stream".to_owned())
        .spawn(move || {
            let result = guard(|| {
                let mut connection = Connection::open(address, cancelled.clone())?;
                match list::read(&mut connection)? {
                    Some(items) => Ok(Err(items)),
                    None => Feeder::open(connection, cancelled).map(Ok),
                }
            });
            match result.unwrap_or_else(|| Err("the sound is damaged".to_owned())) {
                Ok(Err(items)) => opened(Ok(Found::Playlist(items))),
                Ok(Ok((mut feeder, sound, stream))) => {
                    opened(Ok(Found::Sound(stream)));
                    // Its end, whatever it is, ends the sound.
                    guard(|| feeder.run(sound));
                }
                Err(e) => opened(Err(e)),
            }
        })
        .expect("a thread for the stream");
}

type Sound = Box<dyn Source + Send>;

/// The connection, for the decoders that follow each other on it.
#[derive(Clone)]
struct Shared(Arc<Mutex<Connection>>);

impl Shared {
    fn lock(&self) -> MutexGuard<'_, Connection> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// A decoder for what comes next.
    fn decode(&self) -> Result<Sound, String> {
        let mut magic = [0; 4];
        let read = self.lock().read_exact(&mut magic);
        read.map_err(|_| "no sound comes".to_owned())?;
        self.lock().give_back(&magic);
        // A radio may start in the middle of a frame.
        if is_adts(&magic) || self.lock().is_aac() {
            return self.build(Adts::new(self.clone()));
        }
        if &magic != b"OggS" {
            return self.build(http::Reader(self.clone()));
        }
        let link = Link::open(self.clone()).ok_or("the sound is damaged")?;
        if Ogg::<Link>::knows(link.content()) {
            let ogg = Ogg::live(link).ok_or("no sound comes")??;
            return Ok(Box::new(ogg));
        }
        self.build(link)
    }

    fn build<R: std::io::Read + std::io::Seek + Send + Sync + 'static>(
        &self,
        data: R,
    ) -> Result<Sound, String> {
        // A radio may start with a file that tells its length: it goes on after.
        let gapless = !self.lock().is_live();
        let decoder = Decoder::builder()
            .with_data(data)
            .with_seekable(false)
            .with_gapless(gapless);
        let decoder = decoder.build().map_err(|e| e.to_string())?;
        Ok(Box::new(decoder))
    }
}

/// Decoded sound, always in the same format.
struct Block {
    /// When it changes.
    title: Option<String>,
    samples: Vec<Sample>,
    channels: ChannelCount,
    rate: SampleRate,
}

/// What the thread of a stream does.
struct Feeder {
    connection: Shared,
    sender: SyncSender<Block>,
    status: Arc<Status>,
    cancelled: Arc<AtomicBool>,
}

impl Drop for Feeder {
    fn drop(&mut self) {
        self.status.ended.store(true, Relaxed);
    }
}

impl Feeder {
    fn open(
        connection: Connection,
        cancelled: Arc<AtomicBool>,
    ) -> Result<(Self, Sound, Opened), String> {
        let (kbps, name) = (connection.kbps, connection.name.clone());
        let connection = Shared(Arc::new(Mutex::new(connection)));
        let sound = connection.decode()?;
        let (sender, blocks) = sync_channel(MOST);
        let (tell, titles) = channel();
        let status = Arc::new(Status::default());
        status.waiting.store(true, Relaxed);
        let opened = Opened {
            titles,
            about: About {
                name,
                kbps,
                hertz: sound.sample_rate().get(),
                channels: sound.channels().get().try_into().unwrap_or(u8::MAX),
            },
            stream: Stream {
                blocks,
                titles: tell,
                status: status.clone(),
                channels: sound.channels(),
                rate: sound.sample_rate(),
                samples: Vec::new(),
                at: 0,
                played: 0.0,
            },
            status: status.clone(),
        };
        let feeder = Self {
            connection,
            sender,
            status,
            cancelled,
        };
        Ok((feeder, sound, opened))
    }

    fn run(&mut self, first: Sound) {
        let mut sound = Some(first);
        let mut failures = 0;
        loop {
            if let Some(sound) = sound.take()
                && self.feed(sound)
            {
                failures = 0;
            } else {
                failures += 1;
            }
            if self.cancelled.load(Relaxed) {
                return;
            }
            let mut connection = self.connection.lock();
            // A file whose end is not sound ends there.
            if connection.is_finished() || (!connection.is_live() && failures > 0) {
                self.status.lost.store(connection.is_lost(), Relaxed);
                return;
            }
            // Otherwise, the server stopped, or another sound follows on the same connection.
            if failures >= ATTEMPTS || (connection.is_cut() && !connection.reconnect()) {
                self.status.lost.store(true, Relaxed);
                return;
            }
            drop(connection);
            sound = self.connection.decode().ok();
        }
    }

    /// Whether there was some sound.
    fn feed(&self, mut sound: Sound) -> bool {
        let mut fed = false;
        let mut samples = Vec::new();
        let mut format = (sound.channels(), sound.sample_rate());
        loop {
            let first = sound.next();
            // Only known once the sample is read.
            let now = (sound.channels(), sound.sample_rate());
            let (channels, rate) = format;
            let full = (rate.get() / BLOCKS).max(1) as usize * usize::from(channels.get());
            if !samples.is_empty() && (first.is_none() || now != format || samples.len() >= full) {
                // A damaged sound may end in the middle of a frame.
                samples.resize(samples.len().next_multiple_of(channels.get().into()), 0.0);
                let block = Block {
                    title: self.connection.lock().title.take(),
                    samples: std::mem::take(&mut samples),
                    channels,
                    rate,
                };
                // Before it is there: the count never goes below zero.
                self.status.ready.fetch_add(1, Relaxed);
                if self.sender.send(block).is_err() || self.cancelled.load(Relaxed) {
                    return fed;
                }
                fed = true;
            }
            let Some(first) = first else {
                return fed;
            };
            format = now;
            samples.push(first);
            let others = usize::from(now.0.get()) - 1;
            samples.extend(sound.by_ref().take(others));
        }
    }
}

/// What the audio thread plays. It never waits.
pub struct Stream {
    blocks: Receiver<Block>,
    titles: Sender<String>,
    status: Arc<Status>,
    channels: ChannelCount,
    rate: SampleRate,
    samples: Vec<Sample>,
    at: usize,
    /// Seconds.
    played: f64,
}

impl Stream {
    /// Takes the next block, or silence. `None` at the end.
    fn load(&mut self) -> Option<()> {
        let status = &self.status;
        self.at = 0;
        let ended = status.ended.load(Relaxed);
        if status.waiting.load(Relaxed) && (ended || status.ready.load(Relaxed) >= ENOUGH) {
            status.waiting.store(false, Relaxed);
        }
        if !status.waiting.load(Relaxed) {
            match self.blocks.try_recv() {
                Ok(block) => {
                    status.ready.fetch_sub(1, Relaxed);
                    (self.channels, self.rate) = (block.channels, block.rate);
                    self.samples = block.samples;
                    if let Some(title) = block.title {
                        let _ = self.titles.send(title);
                    }
                    let position = (self.played * 1000.0) as u64;
                    status.position.store(position, Relaxed);
                    let frames = self.samples.len() / usize::from(self.channels.get());
                    self.played += frames as f64 / f64::from(self.rate.get());
                    return Some(());
                }
                Err(TryRecvError::Disconnected) => {
                    // `Queue` asks again after the end: the last block must not play again.
                    self.samples.clear();
                    return None;
                }
                Err(TryRecvError::Empty) => status.waiting.store(true, Relaxed),
            }
        }
        // 10 ms.
        let frames = (self.rate.get() / 100).max(1) as usize;
        self.samples.clear();
        self.samples
            .resize(frames * usize::from(self.channels.get()), 0.0);
        Some(())
    }
}

impl Iterator for Stream {
    type Item = Sample;

    fn next(&mut self) -> Option<Sample> {
        if self.at >= self.samples.len() {
            self.load()?;
        }
        self.at += 1;
        self.samples.get(self.at - 1).copied()
    }
}

impl Source for Stream {
    fn current_span_len(&self) -> Option<usize> {
        Some(self.samples.len().saturating_sub(self.at))
    }

    fn channels(&self) -> ChannelCount {
        self.channels
    }

    fn sample_rate(&self) -> SampleRate {
        self.rate
    }

    fn total_duration(&self) -> Option<Duration> {
        None
    }

    fn try_seek(&mut self, _: Duration) -> Result<(), SeekError> {
        let error = std::io::Error::from(std::io::ErrorKind::Unsupported);
        Err(SeekError::Other(Arc::new(error)))
    }
}

#[cfg(test)]
mod tests;
