//! Plays files in a thread of its own: opening and seeking may take time.

pub mod bank;
mod chain;
pub mod decoders;
pub mod effects;
pub mod equalizer;
pub mod gain;
pub mod lengths;
mod ogg;
pub mod output;
pub mod presets;
mod queue;
pub mod replay;
pub mod song;
pub mod stream;
mod trim;

use std::cell::Cell;
use std::fs::File;
use std::io::{BufReader, Read as _, Seek as _};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicU8, AtomicU32, AtomicU64, Ordering::Relaxed};
use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender, channel};
use std::thread::JoinHandle;
use std::time::Duration;

use rodio::{Decoder, Player, Source};

use crate::playlist::formats::Item;
use chain::{Chain, LONG_FADE, SHORT_FADE, Shared};
use effects::{Effects, Running};
use equalizer::Settings;
use gain::{Gains, Levelled};
use ogg::Ogg;
use output::Output;
use queue::{Following, Progress, Queue};
use replay::{Replay, Sound, guard};
use stream::{About, Cancel, Found, Status, is_address};
use trim::{Range, Trimmed};

/// Time left in a file, before a crossfade, when the next one is opened.
const AHEAD: Duration = Duration::from_secs(10);

/// See `Engine::buffering`.
const NOT_BUFFERING: u8 = u8::MAX;

/// Extensions of the files that the program plays without plugins, in lower case.
pub const EXTENSIONS: [&str; 15] = [
    "mp3", "flac", "ogg", "oga", "wav", "wave", "m4a", "m4b", "mp4", "aac", "aif", "aiff", "mp2",
    "mp1", "opus",
];

/// Also what a plugin could play: the program offers it for these files.
pub fn is_audio(path: &Path) -> bool {
    let extension = path.extension().and_then(|e| e.to_str());
    extension.is_some_and(|extension| {
        let extension = extension.to_lowercase();
        EXTENSIONS.contains(&extension.as_str()) || decoders::may_play(&extension)
    })
}

enum Command {
    /// The first number is the session, the second one comes back in the events.
    Play(u64, u64, PathBuf),
    /// The stream of this session, from its thread.
    Connected(u64, Result<Found, String>),
    /// The file of this session, from its thread.
    Opened(u64, Result<LevelledTrack, String>),
    /// The file that follows in this session, with its number.
    Prepared(u64, u64, Result<LevelledTrack, String>),
    /// What follows the current file.
    Follow(Option<Next>),
    Pause(bool),
    Stop,
    FadeOut,
    /// In this file, if it still plays.
    Seek(u64, Duration),
    /// Identifier of the output. `None`: the default one.
    Output(Option<String>),
    /// In this order.
    Effects(Vec<effects::Wanted>),
    Quit,
}

/// What plays after the current file.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Next {
    pub id: u64,
    pub path: PathBuf,
    /// Duration of the crossfade. Zero: without a gap.
    pub fade: Duration,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Event {
    /// Comes before `Started`, for a stream.
    Stream(u64, About),
    /// The address leads to a playlist: nothing plays.
    Playlist(u64, Vec<Item>),
    /// What a stream plays now. Empty: unknown.
    Title(u64, String),
    /// The file plays. Its duration, if the decoder knows it.
    Started(u64, Option<Duration>),
    /// The file given to `Engine::follow` plays now. The one before may still fade out.
    Followed(u64, Option<Duration>),
    /// The file was played to its end.
    Finished(u64),
    Failed(u64, String),
    /// The sound goes on without it.
    EffectStopped(effects::Stopped),
}

pub struct Engine {
    commands: Sender<Command>,
    events: Receiver<(u64, Event)>,
    shared: Arc<Shared>,
    /// Milliseconds.
    position: Arc<AtomicU64>,
    /// In percent.
    buffering: Arc<AtomicU8>,
    /// Changes with each `play` and `stop`: the events of the ones before are ignored.
    session: Cell<u64>,
    /// What plays, as far as the events tell.
    current: Cell<u64>,
    thread: Option<JoinHandle<()>>,
}

impl Engine {
    /// `wake` is called after each event, from another thread.
    pub fn new(wake: impl Fn() + Send + 'static) -> Self {
        let (commands, received) = channel();
        let (sender, events) = channel();
        let shared = Arc::new(Shared::default());
        let position = Arc::new(AtomicU64::new(0));
        let buffering = Arc::new(AtomicU8::new(NOT_BUFFERING));
        let mut worker = Worker {
            shared: shared.clone(),
            position: position.clone(),
            buffering: buffering.clone(),
            commands: commands.clone(),
            send: Box::new(move |event| {
                if sender.send(event).is_ok() {
                    wake();
                }
            }),
            output: Output::default(),
            current: None,
            opening: None,
            effects: Effects::default(),
        };
        let thread = std::thread::Builder::new()
            .name("audio".to_owned())
            .spawn(move || worker.run(&received))
            .expect("a thread for the sound");
        Self {
            commands,
            events,
            shared,
            position,
            buffering,
            session: Cell::new(0),
            current: Cell::new(0),
            thread: Some(thread),
        }
    }

    fn send(&self, command: Command) {
        // The thread only ends with the engine.
        let _ = self.commands.send(command);
    }

    pub fn play(&self, id: u64, path: &Path) {
        self.position.store(0, Relaxed);
        let buffering = if is_address(path) { 0 } else { NOT_BUFFERING };
        self.buffering.store(buffering, Relaxed);
        self.session.set(self.session.get() + 1);
        self.current.set(id);
        self.send(Command::Play(self.session.get(), id, path.to_owned()));
    }

    /// Tells what plays after the current file. It is opened shortly before.
    pub fn follow(&self, next: Option<Next>) {
        self.send(Command::Follow(next));
    }

    pub fn pause(&self, paused: bool) {
        self.send(Command::Pause(paused));
    }

    pub fn stop(&self) {
        self.session.set(self.session.get() + 1);
        self.send(Command::Stop);
    }

    /// The current file ends once it faded out: its event comes then.
    pub fn fade_out(&self) {
        self.send(Command::FadeOut);
    }

    pub fn seek(&self, position: Duration) {
        self.position.store(position.as_millis() as u64, Relaxed);
        self.send(Command::Seek(self.current.get(), position));
    }

    pub fn set_output(&self, id: Option<String>) {
        self.send(Command::Output(id));
    }

    pub fn set_volume(&self, volume: f32, balance: f32) {
        self.shared.set_volume(volume, balance);
    }

    pub fn set_equalizer(&self, settings: Settings) {
        self.shared.set_equalizer(settings);
    }

    pub fn set_replay_gain(&self, settings: gain::Settings) {
        self.shared.replay_gain.set(settings);
    }

    pub fn position(&self) -> Duration {
        Duration::from_millis(self.position.load(Relaxed))
    }

    /// How much is ready, in percent, while a stream waits for the network.
    pub fn buffering(&self) -> Option<u8> {
        Some(self.buffering.load(Relaxed)).filter(|percent| *percent != NOT_BUFFERING)
    }

    /// Applied to what plays, and to what comes next.
    pub fn set_effects(&self, effects: Vec<effects::Wanted>) {
        self.send(Command::Effects(effects));
    }

    /// Gives the latest samples, also to another thread. Silent while a stream waits for the network.
    pub fn listener(&self) -> impl Fn(&mut [[f32; 2]]) + Send + Sync + 'static {
        let (shared, buffering) = (self.shared.clone(), self.buffering.clone());
        move |samples| {
            if buffering.load(Relaxed) == NOT_BUFFERING {
                shared.latest(samples);
            } else {
                samples.fill([0.0; 2]);
            }
        }
    }

    pub fn next_event(&self) -> Option<Event> {
        let (_, event) = self.events.try_iter().find(|(session, event)| {
            // An effect that stopped is no longer applied to what comes next either.
            *session == self.session.get() || matches!(event, Event::EffectStopped(_))
        })?;
        if let Event::Followed(id, _) = event {
            self.current.set(id);
        }
        Some(event)
    }
}

impl Drop for Engine {
    fn drop(&mut self) {
        self.send(Command::Quit);
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

struct Worker {
    shared: Arc<Shared>,
    position: Arc<AtomicU64>,
    buffering: Arc<AtomicU8>,
    /// For the threads that open.
    commands: Sender<Command>,
    send: Box<dyn Fn((u64, Event)) + Send>,
    /// Opened with the first file. It must stay in this thread.
    output: Output,
    current: Option<Playing>,
    opening: Option<Opening>,
    effects: Effects,
}

/// A stream that connects, or a file that opens: a disk may be far away, and the code of a plugin slow.
struct Opening {
    session: u64,
    id: u64,
    /// What was asked since.
    paused: bool,
    next: Option<Next>,
    position: Option<Duration>,
    /// Of a stream.
    cancel: Cancel,
}

type LevelledTrack = Levelled<Sound>;

struct Playing {
    session: u64,
    id: u64,
    duration: Option<Duration>,
    player: Player,
    progress: Arc<Progress>,
    /// To `Queue`.
    following: Sender<Option<Following<LevelledTrack>>>,
    /// What to open before the end.
    next: Option<Next>,
    /// What opens, with its number.
    preparing: Option<(u64, Next)>,
    /// Sent to `Queue`: the numbers there, the ids and the durations.
    sent: Vec<(u64, u64, Option<Duration>)>,
    /// The last number used in `sent` and `preparing`.
    last: u64,
    /// See `Chain::stopping`.
    stopping: Arc<AtomicU32>,
    shared: Arc<Shared>,
    effects: Running,
    /// Of a stream.
    stream: Option<Streaming>,
}

struct Streaming {
    status: Arc<Status>,
    titles: Receiver<String>,
    /// Kept as long as it plays.
    _cancel: Cancel,
}

impl Worker {
    fn run(&mut self, commands: &Receiver<Command>) {
        loop {
            // Nothing to watch while nothing plays.
            let received = if self.current.is_some() || self.effects.are_leaving() {
                commands.recv_timeout(Duration::from_millis(20))
            } else {
                commands.recv().map_err(|_| RecvTimeoutError::Disconnected)
            };
            match received {
                Ok(Command::Play(session, id, path)) => {
                    self.leave();
                    let opening = Opening {
                        session,
                        id,
                        paused: false,
                        next: None,
                        position: None,
                        cancel: Cancel::default(),
                    };
                    if is_address(&path) {
                        self.connect(&opening, &path);
                    } else {
                        let done = move |track| Command::Opened(session, track);
                        open_apart(path, &self.shared, &self.commands, done);
                    }
                    self.opening = Some(opening);
                }
                Ok(Command::Connected(session, found)) => self.connected(session, found),
                Ok(Command::Opened(session, track)) => {
                    // Something else may play since.
                    if let Some(opening) = self.opening.take_if(|o| o.session == session) {
                        let id = opening.id;
                        let event = match track.and_then(|track| self.start(opening, track, None)) {
                            Ok(duration) => Event::Started(id, duration),
                            Err(e) => Event::Failed(id, e),
                        };
                        (self.send)((session, event));
                    }
                }
                Ok(Command::Prepared(session, number, track)) => {
                    if let Some(playing) = &mut self.current
                        && playing.session == session
                    {
                        playing.prepared(number, track);
                    }
                }
                Ok(Command::Follow(next)) => {
                    if let Some(opening) = &mut self.opening {
                        opening.next = next;
                    } else if let Some(playing) = &mut self.current {
                        playing.follow(next);
                    }
                }
                Ok(Command::Pause(paused)) => {
                    if let Some(opening) = &mut self.opening {
                        opening.paused = paused;
                    }
                    if let Some(Playing { player, .. }) = &self.current {
                        if paused {
                            player.pause();
                        } else {
                            player.play();
                        }
                    }
                }
                Ok(Command::Stop) => self.stop(),
                Ok(Command::FadeOut) => {
                    // Nothing is heard.
                    if let Some(opening) = self.opening.take() {
                        (self.send)((opening.session, Event::Finished(opening.id)));
                    }
                    if let Some(playing) = &mut self.current {
                        playing.follow(None);
                        playing.stopping.store(LONG_FADE, Relaxed);
                    }
                }
                Ok(Command::Seek(id, position)) => {
                    self.watch();
                    if let Some(opening) = &mut self.opening
                        && opening.id == id
                    {
                        opening.position = Some(position);
                    }
                    if let Some(playing) = &self.current
                        && playing.id == id
                    {
                        self.output.seek(&playing.player, position);
                    }
                }
                Ok(Command::Output(id)) => self.output.choose(id),
                Ok(Command::Effects(wanted)) => {
                    let running = self.current.as_mut().map(|playing| &mut playing.effects);
                    self.effects.change(wanted, running);
                }
                Ok(Command::Quit) | Err(RecvTimeoutError::Disconnected) => return,
                Err(RecvTimeoutError::Timeout) => {}
            }
            self.watch();
        }
    }

    /// `Command::Connected` comes once it is done.
    fn connect(&mut self, opening: &Opening, address: &Path) {
        let (session, commands) = (opening.session, self.commands.clone());
        let address = address.to_string_lossy().into_owned();
        stream::open(address, &opening.cancel, move |found| {
            let _ = commands.send(Command::Connected(session, found));
        });
    }

    fn connected(&mut self, session: u64, found: Result<Found, String>) {
        // Something else may play since.
        let Some(opening) = self.opening.take_if(|opening| opening.session == session) else {
            return;
        };
        let id = opening.id;
        let opened = match found {
            Ok(Found::Playlist(items)) => {
                (self.send)((session, Event::Playlist(id, items)));
                return;
            }
            Ok(Found::Sound(opened)) => Ok(opened),
            Err(e) => Err(e),
        };
        let started = opened.and_then(|opened| {
            let gains = self.shared.replay_gain.clone();
            let track = Levelled::new(Box::new(opened.stream) as _, Gains::default(), gains);
            self.start(opening, track, Some((opened.status, opened.titles)))?;
            Ok(opened.about)
        });
        match started {
            Ok(about) => {
                (self.send)((session, Event::Stream(id, about)));
                (self.send)((session, Event::Started(id, None)));
            }
            Err(e) => (self.send)((session, Event::Failed(id, e))),
        }
    }

    /// The sound fades out by itself, whatever plays next.
    fn stop(&mut self) {
        self.opening = None;
        if let Some(playing) = self.current.take() {
            if !playing.player.is_paused() {
                playing.stopping.store(SHORT_FADE, Relaxed);
                playing.player.detach();
            }
            self.effects.leave(playing.effects);
        }
    }

    /// What plays ends at once.
    fn leave(&mut self) {
        if let Some(playing) = self.current.take() {
            self.effects.leave(playing.effects);
        }
    }

    fn watch(&mut self) {
        self.effects.free();
        let Some(playing) = &mut self.current else {
            return;
        };
        self.output.watch();
        self.effects.watch(&mut playing.effects);
        for stopped in self.effects.take_stopped() {
            (self.send)((playing.session, Event::EffectStopped(stopped)));
        }
        if playing.advance() {
            // Before the event: it is read with it.
            self.position.store(0, Relaxed);
            let event = Event::Followed(playing.id, playing.duration);
            (self.send)((playing.session, event));
        }
        if playing.player.empty() {
            let lost = playing
                .stream
                .as_ref()
                .is_some_and(|stream| stream.status.is_lost());
            let event = if lost {
                Event::Failed(playing.id, stream::LOST.to_owned())
            } else {
                Event::Finished(playing.id)
            };
            (self.send)((playing.session, event));
            self.leave();
        } else if let Some(Streaming { status, titles, .. }) = &playing.stream {
            if let Some(title) = titles.try_iter().last() {
                (self.send)((playing.session, Event::Title(playing.id, title)));
            }
            // Without the time spent waiting.
            self.position.store(status.position.load(Relaxed), Relaxed);
            let buffering = status.buffering().unwrap_or(NOT_BUFFERING);
            self.buffering.store(buffering, Relaxed);
        } else {
            let position = playing.progress.position.load(Relaxed);
            self.position.store(position, Relaxed);
            playing.prepare(Duration::from_millis(position), &self.commands);
        }
    }

    /// Plays what opened, and does what was asked meanwhile. Returns its duration.
    fn start(
        &mut self,
        opening: Opening,
        track: LevelledTrack,
        stream: Option<(Arc<Status>, Receiver<String>)>,
    ) -> Result<Option<Duration>, String> {
        let duration = track.total_duration();
        let player = Player::connect_new(&self.output.mixer()?);
        let (queue, following, progress) = Queue::new(track);
        let (rack, effects) = self.effects.add_to(queue);
        let chain = Chain::new(rack, self.shared.clone());
        let stopping = chain.stopping();
        if opening.paused {
            player.pause();
        }
        player.append(chain);
        if let Some(position) = opening.position {
            self.output.seek(&player, position);
        }
        let mut playing = Playing {
            session: opening.session,
            id: opening.id,
            duration,
            player,
            progress,
            following,
            next: None,
            preparing: None,
            sent: Vec::new(),
            last: 0,
            stopping,
            shared: self.shared.clone(),
            effects,
            stream: stream.map(|(status, titles)| Streaming {
                status,
                titles,
                _cancel: opening.cancel,
            }),
        };
        playing.follow(opening.next);
        self.current = Some(playing);
        Ok(duration)
    }
}

impl Playing {
    fn follow(&mut self, next: Option<Next>) {
        // Its end is an event, which tells whether the network failed. And a stream takes time to
        // connect: it does not follow a file, it plays once the file ended.
        let next = next.filter(|next| self.stream.is_none() && !is_address(&next.path));
        // What was sent before must not play.
        if !self.sent.is_empty() {
            let _ = self.following.send(None);
        }
        self.preparing = None;
        self.next = next;
    }

    /// Opens the next file when the end is near, or when it is not known.
    fn prepare(&mut self, position: Duration, commands: &Sender<Command>) {
        let fade = self.next.as_ref().map_or(Duration::ZERO, |next| next.fade);
        if self
            .duration
            .is_some_and(|end| position + fade + AHEAD < end)
        {
            return;
        }
        if let Some(next) = self.next.take() {
            self.last += 1;
            let (session, number) = (self.session, self.last);
            let done = move |track| Command::Prepared(session, number, track);
            open_apart(next.path.clone(), &self.shared, commands, done);
            self.preparing = Some((number, next));
        }
    }

    fn prepared(&mut self, number: u64, track: Result<LevelledTrack, String>) {
        // Something else may follow since. When it does not open, the current file just ends: playing the next one
        // tells why.
        if let Some((_, next)) = self.preparing.take_if(|(wanted, _)| *wanted == number)
            && let Ok(source) = track
        {
            let duration = source.total_duration();
            self.sent.push((number, next.id, duration));
            // Most of a short file must be heard alone.
            let shortest = self.duration.into_iter().chain(duration).min();
            let _ = self.following.send(Some(Following {
                number,
                source,
                fade: next.fade.min(shortest.unwrap_or_default() / 3),
            }));
        }
    }

    /// Whether another file plays since the last call.
    fn advance(&mut self) -> bool {
        let number = self.progress.number.load(Relaxed);
        let Some(at) = self.sent.iter().position(|(sent, ..)| *sent == number) else {
            return false;
        };
        (_, self.id, self.duration) = self.sent[at];
        self.sent.clear();
        self.next = None;
        true
    }
}

/// Opens a file in a thread of its own, which sends the command that `done` makes of it.
fn open_apart(
    path: PathBuf,
    shared: &Shared,
    commands: &Sender<Command>,
    done: impl FnOnce(Result<LevelledTrack, String>) -> Command + Send + 'static,
) {
    let (gains, commands) = (shared.replay_gain.clone(), commands.clone());
    std::thread::Builder::new()
        .name("opener".to_owned())
        .spawn(move || {
            let track =
                guard(|| open(&path)).unwrap_or_else(|| Err("the file is damaged".to_owned()));
            let track = track.map(|track| Levelled::new(track, Gains::read(&path), gains));
            let _ = commands.send(done(track));
        })
        .expect("a thread for the file");
}

/// A file, which another thread reads.
fn open(path: &Path) -> Result<Sound, String> {
    File::open(song::file(path)).map_err(|e| e.to_string())?;
    if let Some(sound) = decoders::open(path) {
        return Ok(Box::new(sound?));
    }
    let path = path.to_owned();
    Ok(Box::new(Replay::of_file(move || read(&path))?))
}

/// The sound of a file, without the silence added by its encoder.
fn read(path: &Path) -> Result<Sound, String> {
    guard(|| read_unguarded(path)).unwrap_or_else(|| Err("the file is damaged".to_owned()))
}

fn read_unguarded(path: &Path) -> Result<Sound, String> {
    let mut file = File::open(path).map_err(|e| e.to_string())?;
    let range = trim::mp4_range(&mut file);
    file.rewind().map_err(|e| e.to_string())?;
    let mut magic = [0; 4];
    let ogg = file.read_exact(&mut magic).is_ok() && &magic == b"OggS";
    file.rewind().map_err(|e| e.to_string())?;
    if ogg {
        let copy = file.try_clone().map_err(|e| e.to_string())?;
        if let Some(sound) = Ogg::open(copy) {
            return Ok(Box::new(sound?));
        }
        file.rewind().map_err(|e| e.to_string())?;
    }
    let decoder = decode(path, file)?;
    // The last packet goes beyond the end, of which the exact place is known.
    let end = || {
        let rate = decoder.sample_rate().get();
        let seconds = decoder.total_duration()?.as_secs_f64();
        Some(Range {
            start: 0,
            length: (seconds * f64::from(rate)).round() as u64,
            rate,
        })
    };
    let range = if ogg { end() } else { range };
    Ok(Box::new(Trimmed::new(decoder, range)))
}

fn decode(path: &Path, file: File) -> Result<Decoder<BufReader<File>>, String> {
    let length = file.metadata().map_err(|e| e.to_string())?.len();
    let mut builder = Decoder::builder()
        .with_data(BufReader::new(file))
        .with_byte_len(length)
        .with_seekable(true);
    if let Some(extension) = path.extension().and_then(|e| e.to_str()) {
        builder = builder.with_hint(&extension.to_lowercase());
    }
    builder.build().map_err(|e| e.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn knows_audio_files() {
        assert!(is_audio(Path::new("a/B.MP3")));
        assert!(!is_audio(Path::new("cover.jpg")));
        assert!(!is_audio(Path::new("mp3")));
    }

    /// Each fixture is a second of a sine wave at 440 Hz, in stereo, made by ffmpeg.
    #[test]
    fn decodes_every_format() {
        let folder = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures");
        let mut count = 0;
        for entry in std::fs::read_dir(folder).unwrap() {
            let path = entry.unwrap().path();
            if !is_audio(&path) {
                continue;
            }
            count += 1;
            let name = path.display();
            let mut decoder = open(&path).unwrap_or_else(|e| panic!("{name}: {e}"));
            assert_eq!(decoder.channels().get(), 2, "{name}");
            let rate = decoder.sample_rate().get() as usize;
            let samples: Vec<f32> = decoder.by_ref().collect();
            // Raw AAC does not say what its encoder added.
            let seconds = samples.len() as f32 / 2.0 / rate as f32;
            let tolerance = match path.extension().and_then(|e| e.to_str()) {
                Some("aac") => 0.15,
                _ => 0.0,
            };
            assert!((seconds - 1.0).abs() <= tolerance, "{name}: {seconds} s");
            let peak = samples.iter().fold(0.0_f32, |max, s| max.max(s.abs()));
            assert!((0.05..0.3).contains(&peak), "{name}: {peak}");

            let mut decoder = open(&path).unwrap();
            decoder
                .try_seek(Duration::from_millis(500))
                .unwrap_or_else(|e| panic!("{name}: {e}"));
            let left = decoder.count() as f32 / 2.0 / rate as f32;
            assert!((left - 0.5).abs() < 0.15, "{name}: {left} s after seeking");
        }
        assert_eq!(count, 9);
    }

    #[test]
    fn refuses_what_is_not_audio() {
        assert!(open(Path::new("Cargo.toml")).is_err());
        assert!(open(Path::new("missing.mp3")).is_err());
    }

    /// Each byte of the headers, in turn: a rate of 0, lengths beyond the end...
    #[test]
    fn survives_damaged_files() {
        let fixtures = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures");
        let folder =
            std::env::temp_dir().join(format!("power-llama-headers-{}", std::process::id()));
        std::fs::create_dir_all(&folder).unwrap();
        for (name, places) in [
            ("sine.wav", 0..48),
            ("sine.aiff", 0..64),
            ("sine.m4a", 0..0),
        ] {
            let content = std::fs::read(fixtures.join(name)).unwrap();
            let path = folder.join(name);
            // The time scale of the track.
            let scale = content.windows(4).position(|name| name == b"mdhd");
            let places = places.chain(scale.map(|at| at + 16));
            for at in places {
                let mut damaged = content.clone();
                damaged[at..at + 4].fill(0);
                std::fs::write(&path, &damaged).unwrap();
                let _ = open(&path);
                let _ = crate::playlist::metadata::read(&path);
                let _ = crate::playlist::tags::read(&path);
            }
        }
        std::fs::remove_dir_all(folder).unwrap();
    }

    /// The fixtures hold a whole number of periods: each one goes on where it starts.
    #[test]
    fn follows_without_a_gap() {
        for name in [
            "sine-alac.m4a",
            "sine.m4a",
            "sine.mp3",
            "sine.ogg",
            "sine.flac",
            "sine.opus",
        ] {
            let folder = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures");
            let path = folder.join(name);
            let first = open(&path).unwrap();
            let rate = first.sample_rate().get();
            let (queue, following, _) = Queue::new(first);
            let next = Following {
                number: 1,
                source: open(&path).unwrap(),
                fade: Duration::ZERO,
            };
            following.send(Some(next)).unwrap();
            let left: Vec<f32> = queue.step_by(2).collect();
            assert_eq!(left.len(), 2 * rate as usize, "{name}");
            // Each sample of a sine wave comes from the two before.
            let turn = 2.0 * (std::f32::consts::TAU * 440.0 / rate as f32).cos();
            let jump = |range: std::ops::Range<usize>| {
                left[range]
                    .windows(3)
                    .map(|s| (s[2] - turn * s[1] + s[0]).abs())
                    .fold(0.0, f32::max)
            };
            let (middle, joint) = (
                jump(20000..24000),
                jump(rate as usize - 2000..rate as usize + 2000),
            );
            // A stop would give 0.008, and the encoders give up to 0.004.
            assert!(joint < 0.005, "{name}: {joint}, {middle} elsewhere");
        }
    }
}
