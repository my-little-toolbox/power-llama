//! MOD, S3M, XM and IT modules: sounds, and the notes that play them.

use std::fs::File;
use std::io::{Read, Seek};
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::path::Path;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering::Relaxed};
use std::sync::mpsc::{Receiver, TryRecvError, sync_channel};
use std::time::Duration;

use mpt::module::SampleData;
use mpt::{Module, Player, RenderConfig};
use rodio::source::SeekError;
use rodio::{ChannelCount, Sample, SampleRate, Source};

pub const RATE: SampleRate = SampleRate::new(48_000).unwrap();
pub const CHANNELS: ChannelCount = ChannelCount::new(2).unwrap();

/// Frames computed at a time.
const BLOCK: usize = 1024;

/// Larger files are not modules: `.mod` is also the extension of videos.
const LARGEST: u64 = 128 << 20;

/// Longer modules play until they stop, with an unknown duration.
const LONGEST: u64 = 3600 * RATE.get() as u64;

/// What the file says, besides the music.
#[derive(Debug, Default, PartialEq, Eq)]
pub struct About {
    pub title: String,
    pub duration: Option<Duration>,
    pub samples: Vec<String>,
    pub instruments: Vec<String>,
}

/// Reads the file if it is a module. `None` when it is something else.
pub fn load(path: &Path, file: &mut File) -> Option<Result<Module, String>> {
    let mut start = Vec::new();
    file.take(48).read_to_end(&mut start).ok()?;
    let known = start.starts_with(b"Extended Module: ")
        || start.starts_with(b"IMPM")
        || start.get(44..48) == Some(b"SCRM");
    // The mark of the oldest ones is further, or missing.
    let named = path
        .extension()
        .is_some_and(|extension| extension.eq_ignore_ascii_case("mod"));
    if !known && !named || file.metadata().ok()?.len() > LARGEST {
        return None;
    }
    file.rewind().ok()?;
    let mut data = Vec::new();
    Some(match file.read_to_end(&mut data) {
        Ok(_) => parse(&data),
        Err(error) => Err(error.to_string()),
    })
}

fn parse(data: &[u8]) -> Result<Module, String> {
    guard(|| mpt::parse_module(data))
        .ok_or_else(|| "the module is damaged".to_owned())?
        .map_err(|error| error.to_string())
}

/// Damaged files can make the decoder panic: they stop there, but not the program.
fn guard<T>(run: impl FnOnce() -> T) -> Option<T> {
    catch_unwind(AssertUnwindSafe(run)).ok()
}

pub fn about(module: &Module) -> About {
    About {
        title: line(&module.title),
        duration: frames(module).map(duration),
        samples: names(module.samples.iter().map(|sample| &sample.name)),
        instruments: names(module.instruments.iter().map(|instrument| &instrument.name)),
    }
}

fn line(text: &str) -> String {
    let text: String = text.chars().filter(|c| !c.is_control()).collect();
    text.trim().to_owned()
}

/// Authors write messages there: empty lines between others stay.
fn names<'a>(all: impl Iterator<Item = &'a String>) -> Vec<String> {
    let mut names: Vec<String> = all.map(|name| line(name)).collect();
    let used = names.iter().rposition(|name| !name.is_empty());
    names.truncate(used.map_or(0, |last| last + 1));
    names
}

fn duration(frames: u64) -> Duration {
    Duration::from_secs_f64(frames as f64 / f64::from(RATE.get()))
}

fn player(module: Module) -> Player {
    let mut config = RenderConfig::default();
    config.sample_rate = f64::from(RATE.get());
    Player::new(module, config)
}

/// Frames until the end. The notes tell it: they are played without their sounds, which is fast.
fn frames(module: &Module) -> Option<u64> {
    let mut silent = module.clone();
    for sample in &mut silent.samples {
        sample.data = SampleData::Mono8(Vec::new());
        sample.adlib = None;
    }
    guard(|| {
        let mut player = player(silent);
        let mut frame = [0.0; 2];
        for frames in 0..LONGEST {
            player.render(&mut frame);
            if player.is_finished() {
                return Some(frames);
            }
        }
        None
    })
    .flatten()
}

pub struct Tune {
    module: Arc<Module>,
    /// Missing while another thread takes it somewhere else, and after a panic.
    player: Option<Player>,
    seeking: Option<Seeking>,
    /// Frames computed since the start.
    time: u64,
    /// Frames until the end.
    length: Option<u64>,
    block: Vec<Sample>,
    at: usize,
}

/// A place can only be reached from the start, note after note. This is too long for the thread of
/// the sound, which is silent meanwhile.
struct Seeking {
    /// Time of the sound, which goes on.
    clock: Arc<AtomicU64>,
    found: Receiver<(Player, u64)>,
}

impl Tune {
    pub fn new(module: Module) -> Result<Self, String> {
        let length = frames(&module);
        let module = Arc::new(module);
        let player = guard(|| player(Module::clone(&module)))
            .filter(|player| !player.is_finished() && length != Some(0))
            .ok_or("the module has no music")?;
        Ok(Self {
            module,
            player: Some(player),
            seeking: None,
            time: 0,
            length,
            block: Vec::new(),
            at: 0,
        })
    }

    /// Computes the next block. `None` at the end.
    fn fill(&mut self) -> Option<()> {
        self.at = 0;
        self.block.clear();
        let left = self.length.map_or(u64::MAX, |length| length - self.time);
        let count = left.min(BLOCK as u64);
        if count == 0 {
            return None;
        }
        self.block.resize(2 * count as usize, 0.0);
        if let Some(seeking) = &self.seeking {
            match seeking.found.try_recv() {
                Ok((player, time)) => {
                    // The clock went on a little since the last look of the other thread.
                    self.player = advance(player, self.time.saturating_sub(time));
                    self.seeking = None;
                }
                Err(TryRecvError::Empty) => {
                    self.time += count;
                    seeking.clock.store(self.time, Relaxed);
                    return Some(());
                }
                Err(TryRecvError::Disconnected) => self.seeking = None,
            }
        }
        let mut player = self.player.take()?;
        if player.is_finished() {
            return None;
        }
        guard(|| player.render(&mut self.block))?;
        self.player = Some(player);
        self.time += count;
        Some(())
    }
}

/// Plays without listening.
fn advance(mut player: Player, mut frames: u64) -> Option<Player> {
    let mut block = [0.0; 2 * BLOCK];
    guard(move || {
        while frames > 0 && !player.is_finished() {
            let count = frames.min(BLOCK as u64);
            player.render(&mut block[..2 * count as usize]);
            frames -= count;
        }
        player
    })
}

impl Iterator for Tune {
    type Item = Sample;

    fn next(&mut self) -> Option<Sample> {
        if self.at >= self.block.len() {
            self.fill()?;
        }
        self.at += 1;
        Some(self.block[self.at - 1])
    }
}

impl Source for Tune {
    fn current_span_len(&self) -> Option<usize> {
        None
    }

    fn channels(&self) -> ChannelCount {
        CHANNELS
    }

    fn sample_rate(&self) -> SampleRate {
        RATE
    }

    fn total_duration(&self) -> Option<Duration> {
        self.length.map(duration)
    }

    fn try_seek(&mut self, position: Duration) -> Result<(), SeekError> {
        let target = (position.as_secs_f64() * f64::from(RATE.get())).round() as u64;
        let target = target.min(self.length.unwrap_or(LONGEST));
        // Forward, it goes on from here.
        let from = self.player.take().filter(|_| target >= self.time);
        let from = from.map(|player| (player, self.time));
        let module = self.module.clone();
        let clock = Arc::new(AtomicU64::new(target));
        let time = clock.clone();
        let (sender, found) = sync_channel(1);
        let run = move || {
            let start = || Some((guard(|| player(Module::clone(&module)))?, 0));
            let Some((mut player, mut at)) = from.or_else(start) else {
                return;
            };
            // Without another owner of the clock, nobody waits for it any more.
            while Arc::strong_count(&time) > 1 {
                let left = time.load(Relaxed).saturating_sub(at);
                if left == 0 || player.is_finished() {
                    let _ = sender.send((player, at));
                    return;
                }
                let step = left.min(BLOCK as u64);
                let Some(moved) = advance(player, step) else {
                    return;
                };
                player = moved;
                at += step;
            }
        };
        self.block.clear();
        self.at = 0;
        self.time = target;
        self.seeking = Some(Seeking { clock, found });
        std::thread::Builder::new()
            .name("seek".to_owned())
            .spawn(run)
            .map_err(|error| SeekError::Other(Arc::new(error)))?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The same tune in each format, composed for these tests.
    const TUNES: [&[u8]; 4] = [
        include_bytes!("../../tests/fixtures/steps.mod"),
        include_bytes!("../../tests/fixtures/steps.s3m"),
        include_bytes!("../../tests/fixtures/steps.xm"),
        include_bytes!("../../tests/fixtures/steps.it"),
    ];

    fn tune(data: &[u8]) -> Tune {
        Tune::new(parse(data).unwrap()).unwrap()
    }

    /// Lets the other thread finish, without the silence that the sound would have.
    fn wait(tune: &mut Tune) {
        let seeking = tune.seeking.take().unwrap();
        let (player, time) = seeking.found.recv().unwrap();
        assert_eq!(time, tune.time);
        tune.player = Some(player);
    }

    #[test]
    fn tells_the_title_and_the_names() {
        for data in TUNES {
            let about = about(&parse(data).unwrap());
            assert_eq!(about.title, "Llama steps");
            assert_eq!(about.samples, ["soft wave", "noise hit"]);
            // 136 rows of 6 ticks, at 50 ticks a second, then the end fades out.
            assert_eq!(about.duration.unwrap().as_millis(), 16_420);
        }
    }

    #[test]
    fn keeps_empty_lines_in_messages() {
        let all = ["", " by a\u{1}\0 llama ", "", "hello", "", " "].map(str::to_owned);
        assert_eq!(names(all.iter()), ["", "by a llama", "", "hello"]);
    }

    #[test]
    fn plays_until_the_end() {
        for data in TUNES {
            let mut tune = tune(data);
            let length = tune.total_duration().unwrap().as_secs_f64();
            let samples: Vec<f32> = tune.by_ref().collect();
            assert_eq!(samples.len() as f64 / 2.0 / 48_000.0, length);
            let peak = samples.iter().fold(0.0_f32, |max, s| max.max(s.abs()));
            assert!((0.05..1.0).contains(&peak), "{peak}");
        }
    }

    #[test]
    fn seeks_to_the_exact_frame() {
        for data in TUNES {
            let all: Vec<f32> = tune(data).collect();
            let mut tune = tune(data);
            // Forward, back, to the start and to the end.
            for seconds in [9, 12, 3, 0, 60] {
                tune.try_seek(Duration::from_secs(seconds)).unwrap();
                wait(&mut tune);
                let rest: Vec<f32> = tune.by_ref().collect();
                let expected = &all[(96_000 * seconds as usize).min(all.len())..];
                assert_eq!(rest.len(), expected.len(), "at {seconds} s");
                let far = |(a, b): (&f32, &f32)| (a - b).abs() > 0.001;
                assert!(!rest.iter().zip(expected).any(far), "at {seconds} s");
            }
        }
    }

    #[test]
    fn stays_on_time_while_it_seeks() {
        let all: Vec<f32> = tune(TUNES[0]).collect();
        let mut tune = tune(TUNES[0]);
        tune.try_seek(Duration::from_secs(5)).unwrap();
        // The second one replaces the first one.
        tune.try_seek(Duration::from_secs(4)).unwrap();
        let mut heard = 0;
        loop {
            assert!(tune.fill().is_some());
            if tune.seeking.is_none() {
                break;
            }
            heard += tune.block.len();
            std::thread::sleep(Duration::from_millis(1));
        }
        let rest: Vec<f32> = tune.by_ref().collect();
        let start = 4 * 96_000 + heard;
        assert_eq!(rest.len(), all.len() - start);
        let far = |(a, b): (&f32, &f32)| (a - b).abs() > 0.001;
        assert!(!rest.iter().zip(&all[start..]).any(far));
    }

    #[test]
    fn refuses_damaged_files() {
        for data in TUNES {
            for length in [0, 20, 60] {
                let module = parse(&data[..length]);
                assert!(module.and_then(Tune::new).is_err(), "{length} bytes");
            }
        }
    }
}
