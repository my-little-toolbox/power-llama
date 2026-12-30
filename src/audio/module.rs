//! MOD, S3M, XM and IT modules: sounds, and the notes that play them.

use std::fs::File;
use std::io::{Read, Seek};
use std::path::Path;
use std::time::Duration;

use mpt::module::SampleData;
use mpt::{Module, Player, RenderConfig};

use super::replay::{Performer, RATE, Replay, duration, guard};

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

pub type Tune = Replay<Player>;

impl Performer for Player {
    fn render(&mut self, frames: &mut [f32]) {
        Player::render(self, frames);
    }

    fn is_finished(&self) -> bool {
        Player::is_finished(self)
    }
}

pub fn tune(module: Module) -> Result<Tune, String> {
    let length = frames(&module);
    Replay::new(move || player(module.clone()), length)
        .ok_or_else(|| "the module has no music".to_owned())
}

#[cfg(test)]
mod tests {
    use super::*;
    use rodio::Source as _;

    /// The same tune in each format, composed for these tests.
    const TUNES: [&[u8]; 4] = [
        include_bytes!("../../tests/fixtures/steps.mod"),
        include_bytes!("../../tests/fixtures/steps.s3m"),
        include_bytes!("../../tests/fixtures/steps.xm"),
        include_bytes!("../../tests/fixtures/steps.it"),
    ];

    fn open(data: &[u8]) -> Tune {
        tune(parse(data).unwrap()).unwrap()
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
            let mut tune = open(data);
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
            let all: Vec<f32> = open(data).collect();
            let mut tune = open(data);
            // Forward, back, to the start and to the end.
            for seconds in [9, 12, 3, 0, 60] {
                tune.go_to(Duration::from_secs(seconds));
                let rest: Vec<f32> = tune.by_ref().collect();
                let expected = &all[(96_000 * seconds as usize).min(all.len())..];
                assert_eq!(rest.len(), expected.len(), "at {seconds} s");
                let far = |(a, b): (&f32, &f32)| (a - b).abs() > 0.001;
                assert!(!rest.iter().zip(expected).any(far), "at {seconds} s");
            }
        }
    }

    #[test]
    fn refuses_damaged_files() {
        for data in TUNES {
            for length in [0, 20, 60] {
                let module = parse(&data[..length]);
                assert!(module.and_then(tune).is_err(), "{length} bytes");
            }
        }
    }
}
