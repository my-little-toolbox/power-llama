//! Files that follow each other in the same sound: without a gap, or with a crossfade.

use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering::Relaxed};
use std::sync::mpsc::{Receiver, Sender, channel};
use std::time::Duration;

use rodio::source::SeekError;
use rodio::{ChannelCount, Sample, SampleRate, Source};

/// Frames read at a time, about 20 ms. The channels and the rate are the same in a whole block.
const BLOCK: usize = 1024;

/// The file to play after the current one.
pub struct Following<S> {
    /// It comes back in `Progress`.
    pub number: u64,
    pub source: S,
    /// It starts this long before the end of the current one.
    pub fade: Duration,
}

/// Where the queue is, for the other threads.
#[derive(Debug, Default)]
pub struct Progress {
    /// Number of the file that plays.
    pub number: AtomicU64,
    /// Milliseconds in this file.
    pub position: AtomicU64,
}

pub struct Queue<S> {
    current: S,
    received: Receiver<Option<Following<S>>>,
    following: Option<Following<S>>,
    /// The file before, during a crossfade.
    leaving: Option<Leaving<S>>,
    progress: Arc<Progress>,
    /// What comes out next, never empty before the end.
    block: Vec<Sample>,
    at: usize,
    channels: ChannelCount,
    rate: SampleRate,
    /// A frame already read, which does not have the format of `block`.
    pending: Vec<Sample>,
    /// Of the start of `block` in the file, in seconds.
    position: f64,
}

impl<S: Source> Queue<S> {
    /// `first` has the number 0. The last file sent is the one that follows, `None` for none.
    pub fn new(first: S) -> (Self, Sender<Option<Following<S>>>, Arc<Progress>) {
        let (sender, received) = channel();
        let progress = Arc::new(Progress::default());
        let mut queue = Self {
            channels: first.channels(),
            rate: first.sample_rate(),
            current: first,
            received,
            following: None,
            leaving: None,
            progress: progress.clone(),
            block: Vec::with_capacity(2 * BLOCK),
            at: 0,
            pending: Vec::new(),
            position: 0.0,
        };
        queue.fill();
        (queue, sender, progress)
    }

    fn fill(&mut self) {
        let frames = self.block.len() / usize::from(self.channels.get());
        self.position += frames as f64 / f64::from(self.rate.get());
        if let Some(last) = self.received.try_iter().last() {
            self.following = last;
        }
        if let Some(next) = self.following.take_if(|next| next.fade > Duration::ZERO) {
            // Only what the file says: at worst, there is no crossfade.
            let left = self.current.total_duration().unwrap_or(Duration::MAX);
            let left = left.as_secs_f64() - self.position;
            if left > 0.0 && left <= next.fade.as_secs_f64() {
                self.play(next, Some(left));
                return;
            }
            self.following = Some(next);
        }
        self.read();
        if self.block.is_empty()
            && let Some(next) = self.following.take()
        {
            self.play(next, None);
            return;
        }
        let position = (self.position * 1000.0) as u64;
        self.progress.position.store(position, Relaxed);
    }

    /// The current file goes on during `fade`, in seconds.
    fn play(&mut self, next: Following<S>, fade: Option<f64>) {
        let before = std::mem::replace(&mut self.current, next.source);
        self.leaving = fade.map(|fade| Leaving::new(before, fade));
        self.pending.clear();
        self.position = 0.0;
        self.read();
        self.progress.position.store(0, Relaxed);
        self.progress.number.store(next.number, Relaxed);
    }

    /// Reads a block, with the end of the file before.
    fn read(&mut self) {
        self.read_current();
        if let Some(leaving) = &mut self.leaving {
            leaving.mix(&mut self.block, self.channels, self.rate);
            if leaving.elapsed >= leaving.fade {
                self.leaving = None;
            }
        }
    }

    fn read_current(&mut self) {
        self.at = 0;
        self.block.clear();
        if !self.pending.is_empty() {
            (self.channels, self.rate) = (self.current.channels(), self.current.sample_rate());
        }
        self.block.append(&mut self.pending);
        while self.block.len() < BLOCK * usize::from(self.channels.get()) {
            let Some(sample) = self.current.next() else {
                break;
            };
            // Only known once the sample is read.
            let (channels, rate) = (self.current.channels(), self.current.sample_rate());
            let others = usize::from(channels.get()) - 1;
            if (channels, rate) != (self.channels, self.rate) {
                if !self.block.is_empty() {
                    self.pending.push(sample);
                    self.pending.extend(self.current.by_ref().take(others));
                    return;
                }
                (self.channels, self.rate) = (channels, rate);
            }
            self.block.push(sample);
            self.block.extend(self.current.by_ref().take(others));
        }
        // A damaged file may end in the middle of a frame: the next one would swap the channels.
        let extra = self.block.len() % usize::from(self.channels.get());
        self.block.truncate(self.block.len() - extra);
    }
}

/// A file that fades out while the next one fades in, converted to the format of the latter.
struct Leaving<S> {
    source: S,
    /// Seconds.
    fade: f64,
    elapsed: f64,
    /// The frames around `at`, which goes from 0 to 1 between them.
    frames: [Vec<Sample>; 2],
    at: f64,
}

impl<S: Source> Leaving<S> {
    fn new(source: S, fade: f64) -> Self {
        let mut leaving = Self {
            source,
            fade,
            elapsed: 0.0,
            frames: Default::default(),
            at: 0.0,
        };
        leaving.advance();
        leaving.advance();
        leaving
    }

    /// Silence comes after the end.
    fn advance(&mut self) {
        self.frames.swap(0, 1);
        self.frames[1].clear();
        if let Some(sample) = self.source.next() {
            let others = usize::from(self.source.channels().get()) - 1;
            self.frames[1].push(sample);
            self.frames[1].extend(self.source.by_ref().take(others));
        }
    }

    fn mix(&mut self, block: &mut [Sample], channels: ChannelCount, rate: SampleRate) {
        let (channels, rate) = (usize::from(channels.get()), f64::from(rate.get()));
        for frame in block.chunks_mut(channels) {
            // Straight lines: the sum is never louder than the two files.
            let gain = (self.elapsed / self.fade).min(1.0) as f32;
            let at = self.at as f32;
            for (channel, sample) in frame.iter_mut().enumerate() {
                let [before, after] =
                    [0, 1].map(|i| channel_of(&self.frames[i], channel, channels));
                let leaving = before + (after - before) * at;
                *sample = *sample * gain + leaving * (1.0 - gain);
            }
            self.elapsed += 1.0 / rate;
            self.at += f64::from(self.source.sample_rate().get()) / rate;
            while self.at >= 1.0 {
                self.at -= 1.0;
                self.advance();
            }
        }
    }
}

/// A channel of a frame, for a sound that has `channels`.
fn channel_of(frame: &[Sample], channel: usize, channels: usize) -> Sample {
    match frame {
        [] => 0.0,
        [mono] => *mono,
        _ if channels == 1 => frame.iter().sum::<Sample>() / frame.len() as Sample,
        _ => frame.get(channel).copied().unwrap_or(0.0),
    }
}

impl<S: Source> Iterator for Queue<S> {
    type Item = Sample;

    fn next(&mut self) -> Option<Sample> {
        let sample = *self.block.get(self.at)?;
        self.at += 1;
        if self.at == self.block.len() {
            self.fill();
        }
        Some(sample)
    }
}

impl<S: Source> Source for Queue<S> {
    fn current_span_len(&self) -> Option<usize> {
        Some(self.block.len() - self.at)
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

    /// In the current file.
    fn try_seek(&mut self, position: Duration) -> Result<(), SeekError> {
        self.current.try_seek(position)?;
        // What reads this sound may be in the middle of a frame.
        let channel = self.at % usize::from(self.channels.get());
        self.block.clear();
        self.pending.clear();
        self.position = position.as_secs_f64();
        self.fill();
        self.at = channel.min(self.block.len().saturating_sub(1));
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use rodio::buffer::SamplesBuffer;

    fn sound(channels: u16, rate: u32, samples: Vec<f32>) -> SamplesBuffer {
        let channels = ChannelCount::new(channels).unwrap();
        SamplesBuffer::new(channels, SampleRate::new(rate).unwrap(), samples)
    }

    fn after(number: u64, source: SamplesBuffer) -> Option<Following<SamplesBuffer>> {
        with_fade(number, source, 0.0)
    }

    fn with_fade(
        number: u64,
        source: SamplesBuffer,
        seconds: f32,
    ) -> Option<Following<SamplesBuffer>> {
        Some(Following {
            number,
            source,
            fade: Duration::from_secs_f32(seconds),
        })
    }

    fn ramp(from: usize, to: usize) -> Vec<f32> {
        (from..to).map(|i| i as f32).collect()
    }

    #[test]
    fn joins_files_without_a_gap() {
        let (queue, sender, progress) = Queue::new(sound(2, 1000, ramp(0, 5000)));
        sender.send(after(1, sound(2, 1000, vec![0.5; 8]))).unwrap();
        // It replaces the one before.
        sender
            .send(after(2, sound(2, 1000, ramp(5000, 9000))))
            .unwrap();
        assert_eq!(queue.collect::<Vec<_>>(), ramp(0, 9000));
        assert_eq!(progress.number.load(Relaxed), 2);
        assert_eq!(progress.position.load(Relaxed), 2000);
    }

    #[test]
    fn the_next_file_can_be_removed() {
        let (queue, sender, _) = Queue::new(sound(2, 1000, ramp(0, 5000)));
        sender.send(after(1, sound(2, 1000, vec![0.5; 8]))).unwrap();
        sender.send(None).unwrap();
        assert_eq!(queue.count(), 5000);
    }

    /// What reads the sound asks for the format at the start of each span.
    #[test]
    fn tells_where_the_format_changes() {
        let (mut queue, sender, _) = Queue::new(sound(2, 1000, ramp(0, 5000)));
        sender
            .send(after(1, sound(1, 500, ramp(5000, 8000))))
            .unwrap();
        let mut read = Vec::new();
        while let Some(length @ 1..) = queue.current_span_len() {
            let expected = if read.len() < 5000 {
                (2, 1000)
            } else {
                (1, 500)
            };
            let format = (queue.channels().get(), queue.sample_rate().get());
            assert_eq!(format, expected, "at {}", read.len());
            read.extend(queue.by_ref().take(length));
        }
        assert_eq!(read, ramp(0, 8000));
    }

    /// As an Ogg radio does between two songs.
    #[test]
    fn follows_a_sound_that_changes_format() {
        struct Changing {
            at: usize,
            format: (u16, u32),
        }
        impl Iterator for Changing {
            type Item = Sample;

            fn next(&mut self) -> Option<Sample> {
                self.format = if self.at < 5000 { (2, 1000) } else { (1, 500) };
                self.at += 1;
                (self.at <= 8000).then_some(self.at as Sample)
            }
        }
        impl Source for Changing {
            fn current_span_len(&self) -> Option<usize> {
                None
            }

            fn channels(&self) -> ChannelCount {
                ChannelCount::new(self.format.0).unwrap()
            }

            fn sample_rate(&self) -> SampleRate {
                SampleRate::new(self.format.1).unwrap()
            }

            fn total_duration(&self) -> Option<Duration> {
                None
            }
        }
        let sound = Changing {
            at: 0,
            format: (2, 1000),
        };
        let (mut queue, _sender, progress) = Queue::new(sound);
        for i in 0..8000 {
            let format = (queue.channels().get(), queue.sample_rate().get());
            let expected = if i < 5000 { (2, 1000) } else { (1, 500) };
            assert_eq!(format, expected, "at {i}");
            assert_eq!(queue.next(), Some((i + 1) as Sample));
        }
        assert_eq!(queue.next(), None);
        assert_eq!(progress.position.load(Relaxed), 2500 + 6000);
    }

    #[test]
    fn seeks_without_swapping_the_channels() {
        let (mut queue, _sender, progress) = Queue::new(sound(2, 1000, ramp(0, 9000)));
        assert_eq!(queue.by_ref().take(3).count(), 3);
        queue.try_seek(Duration::from_secs(2)).unwrap();
        assert_eq!(progress.position.load(Relaxed), 2000);
        assert_eq!(queue.next(), Some(4001.0));
        assert_eq!(queue.next(), Some(4002.0));
    }

    #[test]
    fn fades_from_one_file_into_the_next() {
        let (queue, sender, progress) = Queue::new(sound(2, 1000, vec![0.5; 20000]));
        let next = sound(2, 1000, vec![-0.5; 20000]);
        sender.send(with_fade(1, next, 4.0)).unwrap();
        let left: Vec<f32> = queue.step_by(2).collect();
        // It starts with a block, at most one late.
        let fade = 20000 - left.len();
        assert!((4000 - BLOCK..=4000).contains(&fade), "{fade}");
        let start = 10000 - fade;
        assert!(left[..start].iter().all(|s| *s == 0.5));
        assert!(left[10000..].iter().all(|s| *s == -0.5));
        assert!(left[start..10000].is_sorted_by(|a, b| a >= b));
        assert!(left[start + fade / 2].abs() < 0.01);
        assert!(left.windows(2).all(|s| (s[1] - s[0]).abs() < 0.001));
        assert_eq!(progress.number.load(Relaxed), 1);
    }

    #[test]
    fn fades_between_two_formats() {
        let (queue, sender, _) = Queue::new(sound(1, 2000, vec![0.5; 20000]));
        let next = sound(2, 1000, vec![0.5; 20000]);
        sender.send(with_fade(1, next, 4.0)).unwrap();
        let samples: Vec<f32> = queue.collect();
        assert!(samples.iter().all(|s| (s - 0.5).abs() < 0.001));
    }

    #[test]
    fn seeking_near_the_end_shortens_the_fade() {
        let (mut queue, sender, progress) = Queue::new(sound(2, 1000, vec![0.5; 20000]));
        let next = sound(2, 1000, vec![0.0; 20000]);
        sender.send(with_fade(1, next, 4.0)).unwrap();
        queue.try_seek(Duration::from_secs(9)).unwrap();
        assert_eq!(progress.number.load(Relaxed), 1);
        let left: Vec<f32> = queue.step_by(2).collect();
        assert!(left[500] > 0.2 && left[1001] == 0.0);
    }
}
