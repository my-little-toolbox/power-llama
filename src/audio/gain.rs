//! ReplayGain: plays all files as loud as each other, from the gains in their tags.

use std::path::Path;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering::Relaxed};
use std::time::Duration;

use lofty::config::ParseOptions;
use lofty::file::TaggedFileExt as _;
use lofty::probe::Probe;
use lofty::tag::ItemKey;
use rodio::source::SeekError;
use rodio::{ChannelCount, Sample, SampleRate, Source};
use serde::{Deserialize, Serialize};

use super::equalizer::decibels;
use super::replay::guard;

/// Of the preamp, in decibels.
pub const MAX_PREAMP: f32 = 12.0;

/// Beyond, in decibels, the tag is wrong.
const MAX_GAIN: f32 = 60.0;

/// The gains of R128 are for a level of -23 LUFS, and those of ReplayGain for -18.
const R128_TO_REPLAY_GAIN: f32 = 5.0;

/// Part of the way to a new gain made at each frame: a jump would be heard.
const SMOOTHING: f32 = 0.002;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Mode {
    #[default]
    Off,
    /// All files at the same level.
    Track,
    /// Keeps the differences between the files of an album.
    Album,
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    pub mode: Mode,
    /// Added to the gains of the tags, in decibels.
    pub preamp: f32,
    /// Lowers the gain of files that would go beyond the loudest possible sample.
    pub prevent_clipping: bool,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            mode: Mode::Off,
            preamp: 0.0,
            prevent_clipping: true,
        }
    }
}

/// `Settings` that the audio thread reads without waiting.
#[derive(Debug)]
pub struct Shared(AtomicU64);

impl Default for Shared {
    fn default() -> Self {
        Self(AtomicU64::new(pack(Settings::default())))
    }
}

impl Shared {
    pub fn set(&self, settings: Settings) {
        self.0.store(pack(settings), Relaxed);
    }
}

fn pack(settings: Settings) -> u64 {
    u64::from(settings.preamp.to_bits())
        | (settings.mode as u64) << 32
        | u64::from(settings.prevent_clipping) << 40
}

fn unpack(bits: u64) -> Settings {
    Settings {
        mode: match (bits >> 32) as u8 {
            1 => Mode::Track,
            2 => Mode::Album,
            _ => Mode::Off,
        },
        preamp: f32::from_bits(bits as u32),
        prevent_clipping: bits >> 40 != 0,
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
struct Gain {
    decibels: f32,
    /// The loudest sample, 1 being the loudest possible one.
    peak: Option<f32>,
}

/// What the tags of a file say.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct Gains {
    track: Option<Gain>,
    album: Option<Gain>,
}

impl Gains {
    /// Empty when the file cannot be read, or says nothing.
    pub fn read(path: &Path) -> Self {
        guard(|| Self::from_tags(path))
            .flatten()
            .unwrap_or_default()
    }

    fn from_tags(path: &Path) -> Option<Self> {
        let options = ParseOptions::new()
            .read_cover_art(false)
            .read_properties(false);
        let probe = Probe::open(path).ok()?.options(options);
        let file = probe.guess_file_type().ok()?.read().ok()?;
        // Programs that write the gains do not always choose the main tag.
        let text = |key| file.tags().iter().find_map(|tag| tag.get_string(key));
        let gain = |r128, gain, peak| {
            let r128 = text(r128).and_then(|text| text.trim().parse::<i16>().ok());
            let decibels = match r128 {
                // In 256ths of a decibel.
                Some(gain) => f32::from(gain) / 256.0 + R128_TO_REPLAY_GAIN,
                None => number(text(gain)?)?,
            };
            (decibels.abs() <= MAX_GAIN).then(|| Gain {
                decibels,
                peak: text(peak).and_then(number).filter(|peak| *peak > 0.0),
            })
        };
        Some(Self {
            track: gain(
                ItemKey::R128TrackGain,
                ItemKey::ReplayGainTrackGain,
                ItemKey::ReplayGainTrackPeak,
            ),
            album: gain(
                ItemKey::R128AlbumGain,
                ItemKey::ReplayGainAlbumGain,
                ItemKey::ReplayGainAlbumPeak,
            ),
        })
    }

    /// What to multiply the samples by. Files without a gain stay as they are.
    fn factor(&self, settings: Settings) -> f32 {
        let gain = match settings.mode {
            Mode::Off => None,
            Mode::Track => self.track.or(self.album),
            Mode::Album => self.album.or(self.track),
        };
        let Some(gain) = gain else {
            return 1.0;
        };
        let factor = decibels(gain.decibels + settings.preamp);
        if settings.prevent_clipping {
            // Without a peak, the file may already use the whole range.
            factor.min(1.0 / gain.peak.unwrap_or(1.0))
        } else {
            factor
        }
    }
}

/// The number at the start of `-6.20 dB`.
fn number(text: &str) -> Option<f32> {
    let text = text.trim().replace(',', ".");
    let end = text
        .find(|c: char| !matches!(c, '0'..='9' | '.' | '-' | '+'))
        .unwrap_or(text.len());
    text[..end].parse().ok()
}

/// A file at the level that the settings ask for.
pub struct Levelled<S> {
    source: S,
    gains: Gains,
    shared: Arc<Shared>,
    /// `shared` when `wanted` was computed.
    known: u64,
    wanted: f32,
    factor: f32,
    /// Samples until the next frame.
    left: u16,
}

impl<S: Source> Levelled<S> {
    pub fn new(source: S, gains: Gains, shared: Arc<Shared>) -> Self {
        let known = shared.0.load(Relaxed);
        let wanted = gains.factor(unpack(known));
        Self {
            source,
            gains,
            shared,
            known,
            wanted,
            factor: wanted,
            left: 0,
        }
    }

    /// Once per frame: the channels keep the same level.
    fn update(&mut self) {
        let settings = self.shared.0.load(Relaxed);
        if settings != self.known {
            self.known = settings;
            self.wanted = self.gains.factor(unpack(settings));
        }
        self.factor += (self.wanted - self.factor) * SMOOTHING;
    }
}

impl<S: Source> Iterator for Levelled<S> {
    type Item = Sample;

    fn next(&mut self) -> Option<Sample> {
        let sample = self.source.next()?;
        if self.left == 0 {
            self.update();
            // Only known once the sample is read.
            self.left = self.source.channels().get();
        }
        self.left -= 1;
        Some(sample * self.factor)
    }

    fn size_hint(&self) -> (usize, Option<usize>) {
        self.source.size_hint()
    }
}

impl<S: Source> Source for Levelled<S> {
    fn current_span_len(&self) -> Option<usize> {
        self.source.current_span_len()
    }

    fn channels(&self) -> ChannelCount {
        self.source.channels()
    }

    fn sample_rate(&self) -> SampleRate {
        self.source.sample_rate()
    }

    fn total_duration(&self) -> Option<Duration> {
        self.source.total_duration()
    }

    fn try_seek(&mut self, position: Duration) -> Result<(), SeekError> {
        self.source.try_seek(position)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use lofty::config::WriteOptions;
    use lofty::file::AudioFile as _;
    use lofty::tag::{Tag, TagType};
    use rodio::buffer::SamplesBuffer;

    fn gain(decibels: f32, peak: Option<f32>) -> Option<Gain> {
        Some(Gain { decibels, peak })
    }

    fn settings(mode: Mode, preamp: f32, prevent_clipping: bool) -> Settings {
        Settings {
            mode,
            preamp,
            prevent_clipping,
        }
    }

    fn near(a: f32, b: f32) -> bool {
        (a - b).abs() < 0.001
    }

    #[test]
    fn keeps_the_settings() {
        for mode in [Mode::Off, Mode::Track, Mode::Album] {
            for (preamp, prevent_clipping) in [(0.0, true), (-7.5, false), (12.0, true)] {
                let settings = settings(mode, preamp, prevent_clipping);
                assert_eq!(unpack(pack(settings)), settings);
            }
        }
    }

    #[test]
    fn reads_numbers() {
        assert_eq!(number("-6.20 dB"), Some(-6.2));
        assert_eq!(number(" +1,5dB"), Some(1.5));
        assert_eq!(number("0.988553"), Some(0.988_553));
        assert_eq!(number("dB"), None);
        assert_eq!(number("nan"), None);
    }

    #[test]
    fn chooses_the_gain() {
        let gains = Gains {
            track: gain(-20.0, None),
            album: gain(-40.0, None),
        };
        let factor = |mode| gains.factor(settings(mode, 0.0, true));
        assert!(near(factor(Mode::Off), 1.0));
        assert!(near(factor(Mode::Track), 0.1));
        assert!(near(factor(Mode::Album), 0.01));

        // Many files only have one of them.
        let gains = Gains {
            track: gains.track,
            album: None,
        };
        assert!(near(gains.factor(settings(Mode::Album, 0.0, true)), 0.1));
        assert!(near(gains.factor(settings(Mode::Album, 20.0, true)), 1.0));
        let none = Gains::default();
        assert!(near(none.factor(settings(Mode::Track, 12.0, false)), 1.0));
    }

    #[test]
    fn prevents_clipping() {
        let factor = |peak, prevent| {
            let gains = Gains {
                track: gain(20.0, peak),
                album: None,
            };
            gains.factor(settings(Mode::Track, 0.0, prevent))
        };
        assert!(near(factor(Some(0.5), true), 2.0));
        assert!(near(factor(Some(0.01), true), 10.0));
        assert!(near(factor(None, true), 1.0));
        assert!(near(factor(Some(0.5), false), 10.0));
    }

    /// Writes the texts in the tag of a copy of a fixture, and reads them back.
    fn read_back(name: &str, kind: TagType, texts: &[(ItemKey, &str)]) -> Gains {
        let fixtures = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures");
        // Tests run at the same time: each copy has its own name.
        static COPIES: AtomicU64 = AtomicU64::new(0);
        let copy = COPIES.fetch_add(1, Relaxed);
        let path =
            std::env::temp_dir().join(format!("power-llama-{}-{copy}-{name}", std::process::id()));
        std::fs::copy(fixtures.join(name), &path).unwrap();
        let mut file = lofty::read_from_path(&path).unwrap();
        let mut tag = Tag::new(kind);
        for (key, text) in texts {
            assert!(tag.insert_text(*key, (*text).to_owned()), "{name}: {key:?}");
        }
        file.insert_tag(tag);
        file.save_to_path(&path, WriteOptions::default()).unwrap();
        let gains = Gains::read(&path);
        std::fs::remove_file(&path).unwrap();
        gains
    }

    #[test]
    fn reads_every_kind_of_tag() {
        for (name, kind) in [
            ("sine.mp3", TagType::Id3v2),
            ("sine.mp3", TagType::Ape),
            ("sine.wav", TagType::Id3v2),
            ("sine.aiff", TagType::Id3v2),
            ("sine.aac", TagType::Id3v2),
            ("sine.flac", TagType::VorbisComments),
            ("sine.ogg", TagType::VorbisComments),
            ("sine.opus", TagType::VorbisComments),
            ("sine.spx", TagType::VorbisComments),
            ("sine.m4a", TagType::Mp4Ilst),
        ] {
            let texts = [
                (ItemKey::ReplayGainTrackGain, "-6.20 dB"),
                (ItemKey::ReplayGainTrackPeak, "0.95"),
                (ItemKey::ReplayGainAlbumGain, "+1.50 dB"),
            ];
            let expected = Gains {
                track: gain(-6.2, Some(0.95)),
                album: gain(1.5, None),
            };
            assert_eq!(read_back(name, kind, &texts), expected, "{name} {kind:?}");
        }
    }

    #[test]
    fn reads_the_gains_of_opus() {
        let texts = [
            (ItemKey::R128TrackGain, "-512"),
            (ItemKey::R128AlbumGain, "256"),
        ];
        let expected = Gains {
            track: gain(3.0, None),
            album: gain(6.0, None),
        };
        let gains = read_back("sine.opus", TagType::VorbisComments, &texts);
        assert_eq!(gains, expected);
    }

    #[test]
    fn ignores_wrong_tags() {
        let texts = [
            (ItemKey::ReplayGainTrackGain, "loud"),
            (ItemKey::ReplayGainAlbumGain, "-900 dB"),
        ];
        let gains = read_back("sine.flac", TagType::VorbisComments, &texts);
        assert_eq!(gains, Gains::default());
        assert_eq!(Gains::read(Path::new("missing.mp3")), Gains::default());
    }

    #[test]
    fn changes_smoothly() {
        let shared = Arc::new(Shared::default());
        let gains = Gains {
            track: gain(-20.0, None),
            album: None,
        };
        let source = SamplesBuffer::new(
            ChannelCount::new(2).unwrap(),
            SampleRate::new(44100).unwrap(),
            vec![0.5; 20000],
        );
        let mut sound = Levelled::new(source.clone(), gains, shared.clone());
        assert!(sound.by_ref().take(1000).all(|sample| sample == 0.5));
        shared.set(settings(Mode::Track, 0.0, true));
        let after: Vec<f32> = sound.collect();
        assert!(
            after
                .windows(2)
                .all(|s| s[0] - s[1] < 0.001 && s[0] >= s[1])
        );
        assert!(after.chunks(2).all(|frame| frame[0] == frame[1]));
        assert!(near(*after.last().unwrap(), 0.05));

        // The next file starts at its level.
        let mut sound = Levelled::new(source, gains, shared);
        assert!(near(sound.next().unwrap(), 0.05));
    }
}
