//! MIDI files: notes, played with the instruments of a sound bank.

use std::fs::{self, File};
use std::io::{BufReader, Read, Seek};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, PoisonError, Weak};
use std::time::Duration;

use rustysynth::{MidiFile, MidiFileSequencer, SoundFont, Synthesizer, SynthesizerSettings};

use super::replay::{Performer, RATE, Replay, duration, guard};

/// The error when the system has no sound bank: the interface tells what to do.
pub const NO_BANK: &str = "no sound bank";

/// Larger files are damaged.
const LARGEST: u64 = 64 << 20;

/// The last notes fade out during this time after the end, in frames.
const TAIL: u64 = 2 * RATE.get() as u64;

/// Frames that the synthesizer computes at a time: the notes only change between them.
const STEP: usize = 64;
/// How many times faster it goes to a far place, and the time then left for the notes to be right.
const FAST: u64 = 64;
const SETTLE: u64 = 4 * RATE.get() as u64;

pub fn is_midi(path: &Path) -> bool {
    let extension = path.extension().and_then(|e| e.to_str()).unwrap_or("");
    ["mid", "midi", "kar", "rmi"].contains(&extension.to_lowercase().as_str())
}

/// Reads the file if it is a MIDI one. `None` when it is something else.
pub fn load(file: &mut File) -> Option<Result<MidiFile, String>> {
    let mut start = Vec::new();
    file.take(12).read_to_end(&mut start).ok()?;
    let wrapped = start.starts_with(b"RIFF") && start.ends_with(b"RMID");
    if !wrapped && !start.starts_with(b"MThd") {
        return None;
    }
    if file.metadata().ok()?.len() > LARGEST {
        return None;
    }
    file.rewind().ok()?;
    let mut data = Vec::new();
    Some(match file.read_to_end(&mut data) {
        Ok(_) => parse(&data),
        Err(error) => Err(error.to_string()),
    })
}

fn parse(data: &[u8]) -> Result<MidiFile, String> {
    let header = data.windows(4).position(|bytes| bytes == b"MThd");
    let mut data = &data[header.unwrap_or(0)..];
    guard(|| {
        let midi = MidiFile::new(&mut data).map_err(|error| error.to_string())?;
        match midi.get_length() > 0.0 {
            true => Ok(midi),
            false => Err("the file has no music".to_owned()),
        }
    })
    .unwrap_or_else(|| Err("the file is damaged".to_owned()))
}

fn frames(midi: &MidiFile) -> u64 {
    (midi.get_length() * f64::from(RATE.get())) as u64 + TAIL
}

pub fn total_duration(midi: &MidiFile) -> Duration {
    duration(frames(midi))
}

pub type Song = Replay<Performance>;

pub fn song(midi: MidiFile, bank: &Arc<SoundFont>) -> Result<Song, String> {
    let settings = || SynthesizerSettings::new(RATE.get() as i32);
    // It only fails with wrong settings or an unusable bank.
    Synthesizer::new(bank, &settings()).map_err(|error| error.to_string())?;
    let (midi, bank) = (Arc::new(midi), bank.clone());
    let length = frames(&midi);
    let begin = move || {
        let synthesizer = Synthesizer::new(&bank, &settings()).expect("it worked before");
        let mut sequencer = MidiFileSequencer::new(synthesizer);
        sequencer.play(&midi, false);
        Performance {
            sequencer,
            time: 0,
            length,
            left: Vec::new(),
            right: Vec::new(),
        }
    };
    Replay::new(begin, Some(length)).ok_or_else(|| "the file has no music".to_owned())
}

pub struct Performance {
    sequencer: MidiFileSequencer,
    /// Frames computed since the start.
    time: u64,
    length: u64,
    left: Vec<f32>,
    right: Vec<f32>,
}

impl Performance {
    fn compute(&mut self, count: usize) {
        self.left.resize(count, 0.0);
        self.right.resize(count, 0.0);
        self.sequencer.render(&mut self.left, &mut self.right);
    }
}

impl Performer for Performance {
    fn render(&mut self, frames: &mut [f32]) {
        self.compute(frames.len() / 2);
        let sounds = self.left.iter().zip(&self.right);
        for (frame, (left, right)) in frames.as_chunks_mut::<2>().0.iter_mut().zip(sounds) {
            let left_frames = self.length.saturating_sub(self.time);
            let gain = (left_frames as f32 / TAIL as f32).min(1.0);
            *frame = [left * gain, right * gain];
            self.time += 1;
        }
    }

    fn skip(&mut self, frames: u64) -> u64 {
        let within = self.time % STEP as u64;
        let jump = FAST * STEP as u64;
        let count = if frames < jump + SETTLE {
            let count = frames.min(1024);
            self.compute(count as usize);
            count
        } else if within > 0 {
            let count = STEP as u64 - within;
            self.compute(count as usize);
            count
        } else {
            self.sequencer.set_speed(FAST as f64);
            self.compute(STEP);
            self.sequencer.set_speed(1.0);
            jump
        };
        self.time += count;
        count
    }
}

/// The file chosen by the user. `None`: that of the system.
static CHOSEN: Mutex<Option<PathBuf>> = Mutex::new(None);

/// Kept only while a song uses it: some take hundreds of megabytes.
static LOADED: Mutex<(Option<PathBuf>, Weak<SoundFont>)> = Mutex::new((None, Weak::new()));

pub fn choose_bank(path: Option<PathBuf>) {
    *CHOSEN.lock().unwrap_or_else(PoisonError::into_inner) = path;
}

/// Loads the bank, which may take time.
pub fn bank() -> Result<Arc<SoundFont>, String> {
    let chosen = CHOSEN
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .clone();
    let mut loaded = LOADED.lock().unwrap_or_else(PoisonError::into_inner);
    if loaded.0 == chosen
        && let Some(bank) = loaded.1.upgrade()
    {
        return Ok(bank);
    }
    let bank = match &chosen {
        Some(path) => {
            let name = path.file_name().unwrap_or(path.as_os_str());
            read_bank(path).map_err(|error| format!("{}: {error}", name.display()))?
        }
        None => system_banks()
            .iter()
            .find_map(|path| read_bank(path).ok())
            .ok_or(NO_BANK)?,
    };
    let bank = Arc::new(bank);
    *loaded = (chosen, Arc::downgrade(&bank));
    Ok(bank)
}

fn read_bank(path: &Path) -> Result<SoundFont, String> {
    let file = File::open(path).map_err(|error| error.to_string())?;
    guard(|| SoundFont::new(&mut BufReader::new(file)).map_err(|error| error.to_string()))
        .unwrap_or_else(|| Err("the sound bank is damaged".to_owned()))
}

/// Where systems and their packages put sound banks.
fn bank_folders() -> Vec<PathBuf> {
    let home = directories::BaseDirs::new();
    let home = |folder: &str| home.as_ref().map(|dirs| dirs.home_dir().join(folder));
    if cfg!(windows) {
        let data = std::env::var_os("ProgramData").map(PathBuf::from);
        data.map(|data| data.join("soundfonts"))
            .into_iter()
            .chain([PathBuf::from(r"C:\soundfonts")])
            .collect()
    } else if cfg!(target_os = "macos") {
        home("Library/Audio/Sounds/Banks")
            .into_iter()
            .chain(
                [
                    "/Library/Audio/Sounds/Banks",
                    "/opt/homebrew/share/soundfonts",
                    "/usr/local/share/soundfonts",
                ]
                .map(PathBuf::from),
            )
            .collect()
    } else {
        let shared = ["/usr/local/share", "/usr/share"].map(PathBuf::from);
        home(".local/share")
            .into_iter()
            .chain(shared)
            .flat_map(|share| ["soundfonts", "sounds/sf2", "sounds/sf3"].map(|f| share.join(f)))
            .collect()
    }
}

/// From the best one.
fn system_banks() -> Vec<PathBuf> {
    let folders = bank_folders();
    let mut banks: Vec<PathBuf> = folders
        .iter()
        .filter_map(|folder| fs::read_dir(folder).ok())
        .flat_map(|files| files.flatten().map(|file| file.path()))
        .filter(|path| {
            let extension = path.extension().and_then(|e| e.to_str()).unwrap_or("");
            // The sounds of .sf3 files are compressed, but not always: distributions use links.
            ["sf2", "sf3"].contains(&extension.to_lowercase().as_str())
        })
        .collect();
    banks.sort_by_key(|path| {
        let name = path.file_name().unwrap_or_default().to_ascii_lowercase();
        (!name.to_string_lossy().starts_with("default"), name)
    });
    banks
}

#[cfg(test)]
mod tests {
    use super::*;
    use rodio::Source as _;

    /// A note each second for 20 s, over another one from 2 to 18 s.
    const STEPS: &[u8] = include_bytes!("../../tests/fixtures/steps.mid");
    /// A single instrument, with a sine wave.
    const BANK: &[u8] = include_bytes!("../../tests/fixtures/steps.sf2");

    fn open() -> Song {
        let bank = Arc::new(SoundFont::new(&mut &BANK[..]).unwrap());
        song(parse(STEPS).unwrap(), &bank).unwrap()
    }

    fn peak(samples: &[f32]) -> f32 {
        samples.iter().fold(0.0, |max, s| max.max(s.abs()))
    }

    #[test]
    fn plays_until_the_last_note_fades() {
        let mut song = open();
        let seconds = song.total_duration().unwrap().as_secs_f64();
        assert!((21.5..22.0).contains(&seconds), "{seconds}");
        let samples: Vec<f32> = song.by_ref().collect();
        assert_eq!((samples.len() / 2) as u64, frames(&parse(STEPS).unwrap()));
        for second in samples[..20 * 96_000].chunks(96_000) {
            assert!((0.02..1.0).contains(&peak(second)), "{}", peak(second));
        }
        assert!(peak(&samples[samples.len() - 200..]) < 0.001);
    }

    #[test]
    fn has_the_same_notes_after_seeking() {
        let all: Vec<f32> = open().collect();
        let mut song = open();
        for seconds in [15, 19, 1, 0, 60] {
            song.go_to(Duration::from_secs(seconds));
            let rest: Vec<f32> = song.by_ref().collect();
            let expected = &all[(96_000 * seconds as usize).min(all.len())..];
            assert_eq!(rest.len(), expected.len(), "at {seconds} s");
            // The held note is not at the same place of its wave: only the loudness is the same.
            for (rest, expected) in rest.chunks(48_000).zip(expected.chunks(48_000)) {
                let level = |s: &[f32]| (s.iter().map(|s| s * s).sum::<f32>() / 48_000.0).sqrt();
                let (level, expected) = (level(rest), level(expected));
                let near = (level - expected).abs() < 0.002 + 0.1 * expected;
                assert!(near, "after {seconds} s: {level}, not {expected}");
            }
        }
    }

    #[test]
    fn reads_files_in_another_one() {
        let mut data = b"RIFF\0\0\0\0RMIDdata\0\0\0\0".to_vec();
        data.extend_from_slice(STEPS);
        let length = parse(&data).unwrap().get_length();
        assert_eq!(length, parse(STEPS).unwrap().get_length());
    }

    #[test]
    fn refuses_damaged_files() {
        for length in [0, 4, 14, 100] {
            assert!(parse(&STEPS[..length]).is_err(), "{length} bytes");
        }
        assert!(read_bank(Path::new("Cargo.toml")).is_err());
    }
}
