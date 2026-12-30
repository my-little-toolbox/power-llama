//! Files that follow each other in the same sound, without a gap.

use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering::Relaxed};
use std::sync::mpsc::{Receiver, Sender, channel};
use std::time::Duration;

use rodio::source::SeekError;
use rodio::{ChannelCount, Sample, SampleRate, Source};

/// Frames read at a time, about 20 ms. The channels and the rate are the same in a whole block.
const BLOCK: usize = 1024;

/// A file, or nothing to end after the current one. The number comes back in `Progress`.
type Following<S> = Option<(u64, S)>;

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
    following: Receiver<Following<S>>,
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
    /// `first` has the number 0. The last file sent is the one that follows.
    pub fn new(first: S) -> (Self, Sender<Following<S>>, Arc<Progress>) {
        let (sender, following) = channel();
        let progress = Arc::new(Progress::default());
        let mut queue = Self {
            channels: first.channels(),
            rate: first.sample_rate(),
            current: first,
            following,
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
        self.read();
        if self.block.is_empty()
            && let Some((number, next)) = self.following.try_iter().last().flatten()
        {
            self.current = next;
            self.position = 0.0;
            self.read();
            self.progress.position.store(0, Relaxed);
            self.progress.number.store(number, Relaxed);
            return;
        }
        let position = (self.position * 1000.0) as u64;
        self.progress.position.store(position, Relaxed);
    }

    /// Reads a block of the current file.
    fn read(&mut self) {
        self.at = 0;
        self.block.clear();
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

    fn ramp(from: usize, to: usize) -> Vec<f32> {
        (from..to).map(|i| i as f32).collect()
    }

    #[test]
    fn joins_files_without_a_gap() {
        let (queue, sender, progress) = Queue::new(sound(2, 1000, ramp(0, 5000)));
        sender
            .send(Some((1, sound(2, 1000, vec![0.5; 8]))))
            .unwrap();
        // It replaces the one before.
        sender
            .send(Some((2, sound(2, 1000, ramp(5000, 9000)))))
            .unwrap();
        assert_eq!(queue.collect::<Vec<_>>(), ramp(0, 9000));
        assert_eq!(progress.number.load(Relaxed), 2);
        assert_eq!(progress.position.load(Relaxed), 2000);
    }

    #[test]
    fn the_next_file_can_be_removed() {
        let (queue, sender, _) = Queue::new(sound(2, 1000, ramp(0, 5000)));
        sender
            .send(Some((1, sound(2, 1000, vec![0.5; 8]))))
            .unwrap();
        sender.send(None).unwrap();
        assert_eq!(queue.count(), 5000);
    }

    /// What reads the sound asks for the format at the start of each span.
    #[test]
    fn tells_where_the_format_changes() {
        let (mut queue, sender, _) = Queue::new(sound(2, 1000, ramp(0, 5000)));
        sender
            .send(Some((1, sound(1, 500, ramp(5000, 8000)))))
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

    #[test]
    fn seeks_without_swapping_the_channels() {
        let (mut queue, _sender, progress) = Queue::new(sound(2, 1000, ramp(0, 9000)));
        assert_eq!(queue.by_ref().take(3).count(), 3);
        queue.try_seek(Duration::from_secs(2)).unwrap();
        assert_eq!(progress.position.load(Relaxed), 2000);
        assert_eq!(queue.next(), Some(4001.0));
        assert_eq!(queue.next(), Some(4002.0));
    }
}
