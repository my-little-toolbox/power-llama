//! What samples go through between the decoder and the sound card.

use std::sync::Arc;
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicUsize, Ordering::Relaxed};
use std::time::Duration;

use rodio::source::SeekError;
use rodio::{ChannelCount, Sample, SampleRate, Source};

use super::equalizer::{Equalizer, Settings};
use super::gain;

/// Samples kept for the visualizer.
const RING: usize = 4096;

/// Of the fade out when the sound is stopped or paused, in milliseconds.
pub const SHORT_FADE: u32 = 250;

/// When it is asked for.
pub const LONG_FADE: u32 = 3000;

/// Of the return after a pause: too short to be noticed, without a click.
const RETURN: u32 = 10;

/// What the engine asks of a sound that plays.
#[derive(Debug, Default)]
pub struct Control {
    /// Once above 0, the sound fades out in this time, then ends: `SHORT_FADE` or `LONG_FADE`.
    pub stopping: AtomicU32,
    /// The sound fades out, then waits.
    pub paused: AtomicBool,
}

/// Settings read, and samples written, by the audio thread.
#[derive(Debug)]
pub struct Shared {
    /// Gains of the left and right channels, as bits of `f32`.
    gains: [AtomicU32; 2],
    equalizer: Mutex<Settings>,
    /// Changes with each new `equalizer`.
    version: AtomicU32,
    /// Used before the files are joined: each one has its own gain.
    pub replay_gain: Arc<gain::Shared>,
    /// The left and right channels.
    ring: Vec<[AtomicU32; 2]>,
    written: AtomicUsize,
}

impl Default for Shared {
    fn default() -> Self {
        Self {
            gains: [1.0_f32, 1.0].map(|gain| AtomicU32::new(gain.to_bits())),
            equalizer: Mutex::default(),
            version: AtomicU32::new(0),
            replay_gain: Arc::default(),
            ring: (0..RING).map(|_| Default::default()).collect(),
            written: AtomicUsize::new(0),
        }
    }
}

impl Shared {
    /// `volume` from 0 to 1, `balance` from -1 (left) to 1 (right).
    pub fn set_volume(&self, volume: f32, balance: f32) {
        // Closer to what ears perceive than a straight line.
        let volume = volume * volume;
        let left = volume * (1.0 - balance.max(0.0));
        let right = volume * (1.0 + balance.min(0.0));
        self.gains[0].store(left.to_bits(), Relaxed);
        self.gains[1].store(right.to_bits(), Relaxed);
    }

    pub fn set_equalizer(&self, settings: Settings) {
        *self.equalizer.lock().unwrap() = settings;
        self.version.fetch_add(1, Relaxed);
    }

    fn push(&self, sides: [f32; 2]) {
        let i = self.written.fetch_add(1, Relaxed);
        for (slot, sample) in self.ring[i % RING].iter().zip(sides) {
            slot.store(sample.to_bits(), Relaxed);
        }
    }

    /// The last `samples.len()` samples, left and right. All the channels are mixed in both, unless
    /// there are two.
    pub fn latest(&self, samples: &mut [[f32; 2]]) {
        let start = self.written.load(Relaxed).wrapping_sub(samples.len());
        for (i, sample) in samples.iter_mut().enumerate() {
            let i = start.wrapping_add(i) % RING;
            *sample = std::array::from_fn(|side| f32::from_bits(self.ring[i][side].load(Relaxed)));
        }
    }
}

pub struct Chain<S> {
    source: S,
    shared: Arc<Shared>,
    equalizer: Equalizer,
    /// Of `shared.equalizer`, and of the sound: what `equalizer` was made for.
    configured: Option<(u32, u32, usize)>,
    /// Of the current frame.
    channels: usize,
    channel: usize,
    first: f32,
    sum: f32,
    control: Arc<Control>,
    /// Of `control`, for the whole frame.
    stopping: u32,
    paused: bool,
    /// From 1 to 0 while it fades out. It stays at 0 during a pause.
    fade: f32,
}

impl<S: Source> Chain<S> {
    /// When it starts `paused`, nothing is heard.
    pub fn new(source: S, shared: Arc<Shared>, paused: bool) -> Self {
        Self {
            source,
            shared,
            equalizer: Equalizer::default(),
            configured: None,
            channels: 1,
            channel: 0,
            first: 0.0,
            sum: 0.0,
            control: Arc::new(Control {
                paused: AtomicBool::new(paused),
                ..Control::default()
            }),
            stopping: 0,
            paused,
            fade: if paused { 0.0 } else { 1.0 },
        }
    }

    pub fn control(&self) -> Arc<Control> {
        self.control.clone()
    }

    /// How much `fade` changes with each frame, to go from one end to the other.
    fn step(&self, milliseconds: u32) -> f32 {
        1000.0 / (milliseconds as f32 * self.source.sample_rate().get() as f32)
    }

    fn configure(&mut self) {
        let wanted = (
            self.shared.version.load(Relaxed),
            self.source.sample_rate().get(),
            usize::from(self.source.channels().get()),
        );
        if self.configured != Some(wanted) {
            // Never wait in the audio thread: the next sample will do.
            if let Ok(settings) = self.shared.equalizer.try_lock() {
                self.equalizer.configure(&settings, wanted.1, wanted.2);
                self.configured = Some(wanted);
            }
        }
    }
}

impl<S: Source> Iterator for Chain<S> {
    type Item = Sample;

    fn next(&mut self) -> Option<Sample> {
        if self.channel == 0 {
            self.stopping = self.control.stopping.load(Relaxed);
            self.paused = self.control.paused.load(Relaxed);
            if self.stopping > 0 {
                self.fade -= self.step(self.stopping);
                if self.fade <= 0.0 {
                    return None;
                }
            } else if self.paused {
                self.fade = (self.fade - self.step(SHORT_FADE)).max(0.0);
            } else if self.fade < 1.0 {
                self.fade = (self.fade + self.step(RETURN)).min(1.0);
            }
            // Before the sample is read: the format may change right after it.
            self.channels = usize::from(self.source.channels().get());
            self.configure();
        }
        let channels = self.channels;
        let waiting = self.paused && self.stopping == 0;
        let sample = if waiting && self.fade <= 0.0 {
            None
        } else {
            self.source.next()
        };
        let sample = match sample {
            Some(sample) => sample,
            // Also at the end of the file: the next one must not play during a pause.
            None if waiting => {
                self.fade = 0.0;
                self.channel = (self.channel + 1) % channels;
                return Some(0.0);
            }
            None => return None,
        };
        let sample = match self.configured {
            Some((_, _, known)) if known == channels => {
                self.equalizer.process(sample, self.channel)
            }
            _ => 0.0,
        };
        if self.channel == 0 {
            self.first = sample;
        }
        self.sum += sample;
        // Beyond stereo, channels are only subject to the louder side.
        let gain = |i: usize| f32::from_bits(self.shared.gains[i].load(Relaxed));
        let gain = match (channels, self.channel) {
            (2, channel) => gain(channel),
            _ => gain(0).max(gain(1)),
        };
        let fade = self.fade * self.fade;
        self.channel += 1;
        if self.channel >= channels {
            // The next file may already play, and a pause keeps what is shown.
            if self.stopping != SHORT_FADE && !self.paused {
                let sides = match channels {
                    2 => [self.first, sample],
                    _ => [self.sum / channels as f32; 2],
                };
                self.shared.push(sides.map(|sample| sample * fade));
            }
            self.sum = 0.0;
            self.channel = 0;
        }
        Some((sample * gain).clamp(-1.0, 1.0) * fade)
    }

    fn size_hint(&self) -> (usize, Option<usize>) {
        self.source.size_hint()
    }
}

impl<S: Source> Source for Chain<S> {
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

    /// The source stays at the same channel.
    fn try_seek(&mut self, position: Duration) -> Result<(), SeekError> {
        self.source.try_seek(position)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use rodio::buffer::SamplesBuffer;

    fn play(shared: &Arc<Shared>) -> Vec<f32> {
        let samples = vec![0.5, 0.25, 0.5, 0.25];
        let source = SamplesBuffer::new(
            ChannelCount::new(2).unwrap(),
            SampleRate::new(44100).unwrap(),
            samples,
        );
        Chain::new(source, shared.clone(), false).collect()
    }

    #[test]
    fn applies_volume_and_balance() {
        let shared = Arc::new(Shared::default());
        assert_eq!(play(&shared), [0.5, 0.25, 0.5, 0.25]);
        shared.set_volume(1.0, 1.0);
        assert_eq!(play(&shared), [0.0, 0.25, 0.0, 0.25]);
        shared.set_volume(0.0, 0.0);
        assert_eq!(play(&shared), [0.0; 4]);
    }

    #[test]
    fn fades_out_when_stopped() {
        for fade in [SHORT_FADE, LONG_FADE] {
            fades_out(fade);
        }
    }

    /// In stereo, with a frame for each millisecond.
    fn steady(frames: usize, paused: bool) -> Chain<SamplesBuffer> {
        let source = SamplesBuffer::new(
            ChannelCount::new(2).unwrap(),
            SampleRate::new(1000).unwrap(),
            vec![0.5; 2 * frames],
        );
        Chain::new(source, Arc::new(Shared::default()), paused)
    }

    #[test]
    fn fades_out_when_paused_then_waits() {
        let mut chain = steady(1000, false);
        let control = chain.control();
        assert!(chain.by_ref().take(200).all(|sample| sample == 0.5));
        control.paused.store(true, Relaxed);
        let fade: Vec<f32> = chain.by_ref().take(2 * SHORT_FADE as usize).collect();
        assert!(fade.is_sorted_by(|a, b| a >= b));
        assert!(fade[0] > 0.49 && fade[fade.len() - 1] < 0.001);
        assert!(chain.by_ref().take(5000).all(|sample| sample == 0.0));
        control.paused.store(false, Relaxed);
        let back: Vec<f32> = chain.collect();
        // Nothing was read during the pause.
        let left = 2 * (1000 - 100 - SHORT_FADE as usize);
        assert!(back.len().abs_diff(left) <= 2, "{}", back.len());
        assert!(back.is_sorted() && back[2 * RETURN as usize] > 0.49);
    }

    #[test]
    fn goes_on_from_a_pause_that_still_fades() {
        let mut chain = steady(1000, false);
        let control = chain.control();
        control.paused.store(true, Relaxed);
        let last = chain.by_ref().take(100).last().unwrap();
        control.paused.store(false, Relaxed);
        let next = chain.next().unwrap();
        assert!(last > 0.1 && next > last && next < 0.5, "{last}, {next}");
    }

    #[test]
    fn does_not_end_during_a_pause() {
        let mut chain = steady(50, false);
        let control = chain.control();
        control.paused.store(true, Relaxed);
        assert_eq!(chain.by_ref().take(5000).count(), 5000);
        control.paused.store(false, Relaxed);
        assert_eq!(chain.next(), None);
    }

    #[test]
    fn stops_at_once_when_nothing_is_heard() {
        let mut chain = steady(1000, true);
        assert!(chain.by_ref().take(100).all(|sample| sample == 0.0));
        chain.control().stopping.store(SHORT_FADE, Relaxed);
        assert_eq!(chain.next(), None);
    }

    fn fades_out(fade: u32) {
        let mut chain = steady(4000, false);
        assert!(chain.by_ref().take(100).all(|sample| sample == 0.5));
        chain.control().stopping.store(fade, Relaxed);
        let end: Vec<f32> = chain.collect();
        let expected = 2.0 * fade as f32;
        assert!((end.len() as f32 - expected).abs() <= 2.0, "{}", end.len());
        assert!(end.is_sorted_by(|a, b| a >= b));
        assert!(end[0] > 0.49 && end[end.len() - 1] < 0.001);
    }

    #[test]
    fn the_visualizer_ignores_the_volume() {
        let shared = Arc::new(Shared::default());
        shared.set_volume(0.0, 0.0);
        play(&shared);
        let mut latest = [[0.0; 2]; 3];
        shared.latest(&mut latest);
        assert_eq!(latest, [[0.0, 0.0], [0.5, 0.25], [0.5, 0.25]]);
    }
}
