//! Plays files in a thread of its own: opening and seeking may take time.

mod chain;
pub mod equalizer;
mod output;

use std::fs::File;
use std::io::BufReader;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering::Relaxed};
use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender, channel};
use std::thread::JoinHandle;
use std::time::Duration;

use rodio::{Decoder, MixerDeviceSink, Player, Source as _};

use chain::{Chain, Shared};
use equalizer::Settings;

/// Extensions of the files that can be played, in lower case.
pub const EXTENSIONS: [&str; 14] = [
    "mp3", "flac", "ogg", "oga", "wav", "wave", "m4a", "m4b", "mp4", "aac", "aif", "aiff", "mp2",
    "mp1",
];

pub fn is_audio(path: &Path) -> bool {
    path.extension()
        .and_then(|e| e.to_str())
        .is_some_and(|e| EXTENSIONS.contains(&e.to_lowercase().as_str()))
}

enum Command {
    /// The number comes back in the events.
    Play(u64, PathBuf),
    Pause(bool),
    Stop,
    Seek(Duration),
    Quit,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Event {
    /// The file plays. Its duration, if the decoder knows it.
    Started(u64, Option<Duration>),
    /// The file was played to its end.
    Finished(u64),
    Failed(u64, String),
}

pub struct Engine {
    commands: Sender<Command>,
    events: Receiver<Event>,
    shared: Arc<Shared>,
    /// Milliseconds.
    position: Arc<AtomicU64>,
    thread: Option<JoinHandle<()>>,
}

impl Engine {
    /// `wake` is called after each event, from another thread.
    pub fn new(wake: impl Fn() + Send + 'static) -> Self {
        let (commands, received) = channel();
        let (sender, events) = channel();
        let shared = Arc::new(Shared::default());
        let position = Arc::new(AtomicU64::new(0));
        let mut worker = Worker {
            shared: shared.clone(),
            position: position.clone(),
            send: Box::new(move |event| {
                if sender.send(event).is_ok() {
                    wake();
                }
            }),
            output: None,
            current: None,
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
            thread: Some(thread),
        }
    }

    fn send(&self, command: Command) {
        // The thread only ends with the engine.
        let _ = self.commands.send(command);
    }

    pub fn play(&self, id: u64, path: &Path) {
        self.position.store(0, Relaxed);
        self.send(Command::Play(id, path.to_owned()));
    }

    pub fn pause(&self, paused: bool) {
        self.send(Command::Pause(paused));
    }

    pub fn stop(&self) {
        self.send(Command::Stop);
    }

    pub fn seek(&self, position: Duration) {
        self.position.store(position.as_millis() as u64, Relaxed);
        self.send(Command::Seek(position));
    }

    pub fn set_volume(&self, volume: f32, balance: f32) {
        self.shared.set_volume(volume, balance);
    }

    pub fn set_equalizer(&self, settings: Settings) {
        self.shared.set_equalizer(settings);
    }

    pub fn position(&self) -> Duration {
        Duration::from_millis(self.position.load(Relaxed))
    }

    pub fn latest_samples(&self, samples: &mut [f32]) {
        self.shared.latest(samples);
    }

    pub fn next_event(&self) -> Option<Event> {
        self.events.try_recv().ok()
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
    send: Box<dyn Fn(Event) + Send>,
    /// Opened with the first file. It must stay in this thread.
    output: Option<MixerDeviceSink>,
    current: Option<Playing>,
}

struct Playing {
    id: u64,
    player: Player,
    /// See `Chain::stopping`.
    stopping: Arc<AtomicBool>,
}

impl Worker {
    fn run(&mut self, commands: &Receiver<Command>) {
        loop {
            // Nothing to watch while nothing plays.
            let received = if self.current.is_some() {
                commands.recv_timeout(Duration::from_millis(20))
            } else {
                commands.recv().map_err(|_| RecvTimeoutError::Disconnected)
            };
            match received {
                Ok(Command::Play(id, path)) => {
                    self.current = None;
                    match self.play(id, &path) {
                        Ok((playing, duration)) => {
                            self.current = Some(playing);
                            (self.send)(Event::Started(id, duration));
                        }
                        Err(e) => (self.send)(Event::Failed(id, e)),
                    }
                }
                Ok(Command::Pause(paused)) => {
                    if let Some(Playing { player, .. }) = &self.current {
                        if paused {
                            player.pause();
                        } else {
                            player.play();
                        }
                    }
                }
                Ok(Command::Stop) => self.stop(),
                Ok(Command::Seek(position)) => {
                    if let Some(Playing { player, .. }) = &self.current {
                        // Some files cannot seek: they go on from where they are.
                        let _ = player.try_seek(position);
                    }
                }
                Ok(Command::Quit) | Err(RecvTimeoutError::Disconnected) => return,
                Err(RecvTimeoutError::Timeout) => {}
            }
            self.watch();
        }
    }

    /// The sound fades out by itself, whatever plays next.
    fn stop(&mut self) {
        if let Some(playing) = self.current.take()
            && !playing.player.is_paused()
        {
            playing.stopping.store(true, Relaxed);
            playing.player.detach();
        }
    }

    fn watch(&mut self) {
        if let Some(Playing { id, player, .. }) = &self.current {
            if player.empty() {
                let id = *id;
                self.current = None;
                (self.send)(Event::Finished(id));
            } else {
                let position = player.get_pos().as_millis() as u64;
                self.position.store(position, Relaxed);
            }
        }
    }

    fn play(&mut self, id: u64, path: &Path) -> Result<(Playing, Option<Duration>), String> {
        let decoder = decode(path)?;
        let duration = decoder.total_duration();
        let output = match &mut self.output {
            Some(output) => output,
            none => {
                let mut output = output::open()?;
                output.log_on_drop(false);
                none.insert(output)
            }
        };
        let player = Player::connect_new(output.mixer());
        let chain = Chain::new(decoder, self.shared.clone());
        let stopping = chain.stopping();
        player.append(chain);
        let playing = Playing {
            id,
            player,
            stopping,
        };
        Ok((playing, duration))
    }
}

fn decode(path: &Path) -> Result<Decoder<BufReader<File>>, String> {
    let file = File::open(path).map_err(|e| e.to_string())?;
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
            let mut decoder = decode(&path).unwrap_or_else(|e| panic!("{name}: {e}"));
            assert_eq!(decoder.channels().get(), 2, "{name}");
            let rate = decoder.sample_rate().get() as usize;
            let samples: Vec<f32> = decoder.by_ref().collect();
            let seconds = samples.len() as f32 / 2.0 / rate as f32;
            assert!((seconds - 1.0).abs() < 0.15, "{name}: {seconds} s");
            let peak = samples.iter().fold(0.0_f32, |max, s| max.max(s.abs()));
            assert!((0.05..0.3).contains(&peak), "{name}: {peak}");

            let mut decoder = decode(&path).unwrap();
            decoder
                .try_seek(Duration::from_millis(500))
                .unwrap_or_else(|e| panic!("{name}: {e}"));
            let left = decoder.count() as f32 / 2.0 / rate as f32;
            assert!((left - 0.5).abs() < 0.15, "{name}: {left} s after seeking");
        }
        assert_eq!(count, 8);
    }

    #[test]
    fn refuses_what_is_not_audio() {
        assert!(decode(Path::new("Cargo.toml")).is_err());
        assert!(decode(Path::new("missing.mp3")).is_err());
    }
}
