//! What samples go through between the decoder and the sound card.

use std::sync::Arc;
use std::sync::Mutex;
use std::sync::atomic::{AtomicU32, AtomicUsize, Ordering::Relaxed};
use std::time::Duration;

use rodio::source::SeekError;
use rodio::{ChannelCount, Sample, SampleRate, Source};

use super::equalizer::{Equalizer, Settings};
use super::gain;

/// Samples kept for the visualizer.
const RING: usize = 4096;

/// Of the fade out when the sound is stopped, in milliseconds.
pub const SHORT_FADE: u32 = 250;

/// When it is asked for.
pub const LONG_FADE: u32 = 3000;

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
    /// Once above 0, the sound fades out in this time, then ends.
    stopping: Arc<AtomicU32>,
    /// From 1 to 0 while it fades out.
    fade: f32,
}

impl<S: Source> Chain<S> {
    pub fn new(source: S, shared: Arc<Shared>) -> Self {
        Self {
            source,
            shared,
            equalizer: Equalizer::default(),
            configured: None,
            channels: 1,
            channel: 0,
            first: 0.0,
            sum: 0.0,
            stopping: Arc::default(),
            fade: 1.0,
        }
    }

    /// Set it to `SHORT_FADE` or `LONG_FADE` to fade out and end the sound.
    pub fn stopping(&self) -> Arc<AtomicU32> {
        self.stopping.clone()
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
        let stopping = self.stopping.load(Relaxed);
        if self.channel == 0 && stopping > 0 {
            let seconds = stopping as f32 / 1000.0;
            self.fade -= 1.0 / (seconds * self.source.sample_rate().get() as f32);
            if self.fade <= 0.0 {
                return None;
            }
        }
        // Before the sample is read: the format may change right after it.
        if self.channel == 0 {
            self.channels = usize::from(self.source.channels().get());
            self.configure();
        }
        let channels = self.channels;
        let sample = self.source.next()?;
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
            // The next file may already play.
            if stopping != SHORT_FADE {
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
        Chain::new(source, shared.clone()).collect()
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

    fn fades_out(fade: u32) {
        let rate = 1000;
        let source = SamplesBuffer::new(
            ChannelCount::new(2).unwrap(),
            SampleRate::new(rate).unwrap(),
            vec![0.5; 8 * rate as usize],
        );
        let mut chain = Chain::new(source, Arc::new(Shared::default()));
        assert!(chain.by_ref().take(100).all(|sample| sample == 0.5));
        chain.stopping().store(fade, Relaxed);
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
