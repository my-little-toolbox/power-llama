//! Sound that takes long to compute, or that comes from the code of a plugin: another thread does it, for
//! the one of the sound to never wait.

use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::Arc;
use std::sync::atomic::{AtomicU32, AtomicU64, Ordering};
use std::sync::mpsc::{Receiver, SyncSender, TryRecvError, sync_channel};
use std::thread::Thread;
use std::time::Duration;

use rodio::source::SeekError;
use rodio::{ChannelCount, Sample, SampleRate, Source};

/// Frames computed at a time.
pub const BLOCK: usize = 1024;
/// How many of them are ready in advance.
const AHEAD: usize = 8;
/// Frames of silence while nothing is ready.
const SILENCE: usize = 256;
/// The first sound must come before.
const PATIENCE: Duration = Duration::from_secs(20);
/// Nobody listens any more: see `Shared::order`.
const GONE: u32 = u32::MAX;

/// Computes a sound, from its start.
pub trait Performer: Send + 'static {
    /// Adds the next frames, `BLOCK` or a little more. None: the end.
    fn render(&mut self, block: &mut Vec<Sample>);

    /// Goes to the frame that `now` gives. It is later each time it is asked, as the time of the sound goes
    /// on. Returns the frame that comes next. `None`: when `now` gives nothing, or without sound there.
    fn seek(&mut self, now: &dyn Fn() -> Option<u64>) -> Option<u64>;
}

/// Damaged files can make decoders panic: they stop there, but not the program.
pub fn guard<T>(run: impl FnOnce() -> T) -> Option<T> {
    catch_unwind(AssertUnwindSafe(run)).ok()
}

struct Shared {
    /// Number of the last place that was asked for.
    order: AtomicU32,
    /// The frame where the sound is.
    clock: AtomicU64,
}

struct Block {
    order: u32,
    /// Its first frame.
    start: u64,
    /// None: the end.
    samples: Vec<Sample>,
}

pub struct Replay {
    channels: ChannelCount,
    rate: SampleRate,
    /// Frames until the end.
    length: Option<u64>,
    shared: Arc<Shared>,
    thread: Thread,
    blocks: Receiver<Block>,
    order: u32,
    /// Silent until the other thread is there.
    seeking: bool,
    /// The other thread has nothing more, until the next order.
    ended: bool,
    /// Frame after `block`.
    time: u64,
    block: Vec<Sample>,
    at: usize,
    /// Waits for the other thread rather than being silent: tests hear every frame.
    waits: bool,
}

impl Replay {
    pub fn new(
        performer: impl Performer,
        channels: ChannelCount,
        rate: SampleRate,
        length: Option<u64>,
    ) -> Result<Self, String> {
        let shared = Arc::new(Shared {
            order: AtomicU32::new(0),
            clock: AtomicU64::new(0),
        });
        let (sender, blocks) = sync_channel(AHEAD);
        let (asked, frame) = (shared.clone(), usize::from(channels.get()));
        let thread = std::thread::Builder::new()
            .name("decoder".to_owned())
            .spawn(move || _ = guard(|| perform(performer, frame, &asked, &sender)))
            .map_err(|e| e.to_string())?;
        let mut replay = Self {
            channels,
            rate,
            length,
            shared,
            thread: thread.thread().clone(),
            blocks,
            order: 0,
            seeking: false,
            ended: false,
            time: 0,
            block: Vec::new(),
            at: 0,
            waits: cfg!(test),
        };
        // The sound starts at once, without a silence before.
        let first = replay.blocks.recv_timeout(PATIENCE);
        let first = first.map_err(|_| "the file is damaged")?;
        replay
            .set(first)
            .ok_or_else(|| "the file has no music".to_owned())?;
        Ok(replay)
    }

    /// Plays a block. `None` at the end.
    fn set(&mut self, block: Block) -> Option<()> {
        let channels = usize::from(self.channels.get());
        self.block = block.samples;
        if let Some(length) = self.length {
            let left = length.saturating_sub(block.start) as usize;
            self.block.truncate(left.saturating_mul(channels));
        }
        let end = block.start + (self.block.len() / channels) as u64;
        // The time went on a little since the last look of the other thread.
        self.at = self.time.saturating_sub(block.start) as usize * channels;
        if self.block.is_empty() {
            self.ended = true;
            return None;
        }
        if self.at < self.block.len() {
            self.seeking = false;
            self.time = end;
        }
        Some(())
    }

    /// Finds what comes next. `None` at the end.
    fn fill(&mut self) -> Option<()> {
        while self.at >= self.block.len() {
            if self.ended || self.length.is_some_and(|length| self.time >= length) {
                return None;
            }
            let block = if self.waits {
                self.blocks.recv().map_err(|_| TryRecvError::Disconnected)
            } else {
                self.blocks.try_recv()
            };
            match block {
                Ok(block) if block.order == self.order => self.set(block)?,
                // Computed before the last order.
                Ok(_) => {}
                Err(TryRecvError::Disconnected) => return None,
                Err(TryRecvError::Empty) => {
                    self.block.clear();
                    let samples = SILENCE * usize::from(self.channels.get());
                    self.block.resize(samples, 0.0);
                    self.at = 0;
                    if self.seeking {
                        self.time += SILENCE as u64;
                        self.shared.clock.store(self.time, Ordering::Relaxed);
                    }
                }
            }
        }
        Some(())
    }
}

/// The other thread.
fn perform(
    mut performer: impl Performer,
    channels: usize,
    shared: &Shared,
    blocks: &SyncSender<Block>,
) {
    let (mut order, mut start) = (0, 0);
    loop {
        let wanted = shared.order.load(Ordering::Acquire);
        if wanted == GONE {
            return;
        }
        let mut samples = Vec::with_capacity(BLOCK * channels);
        let mut there = Some(start);
        if wanted != order {
            order = wanted;
            there = performer.seek(&|| {
                let is_last = shared.order.load(Ordering::Acquire) == order;
                is_last.then(|| shared.clock.load(Ordering::Relaxed))
            });
        }
        if let Some(there) = there {
            start = there;
            performer.render(&mut samples);
            samples.truncate(samples.len() / channels * channels);
        }
        let length = samples.len() / channels;
        let block = Block {
            order,
            start,
            samples,
        };
        if blocks.send(block).is_err() {
            return;
        }
        start += length as u64;
        while length == 0 && shared.order.load(Ordering::Acquire) == order {
            std::thread::park();
        }
    }
}

impl Drop for Replay {
    fn drop(&mut self) {
        self.shared.order.store(GONE, Ordering::Release);
        self.thread.unpark();
    }
}

impl Iterator for Replay {
    type Item = Sample;

    fn next(&mut self) -> Option<Sample> {
        if self.at >= self.block.len() {
            self.fill()?;
        }
        self.at += 1;
        Some(self.block[self.at - 1])
    }
}

impl Source for Replay {
    fn current_span_len(&self) -> Option<usize> {
        None
    }

    fn channels(&self) -> ChannelCount {
        self.channels
    }

    fn sample_rate(&self) -> SampleRate {
        self.rate
    }

    fn total_duration(&self) -> Option<Duration> {
        let rate = f64::from(self.rate.get());
        Duration::try_from_secs_f64(self.length? as f64 / rate).ok()
    }

    fn try_seek(&mut self, position: Duration) -> Result<(), SeekError> {
        let target = (position.as_secs_f64() * f64::from(self.rate.get())).round() as u64;
        self.time = target.min(self.length.unwrap_or(u64::MAX));
        self.block.clear();
        self.at = 0;
        self.seeking = true;
        self.ended = false;
        self.order = (self.order + 1) % GONE;
        // The time first: it goes with the order.
        self.shared.clock.store(self.time, Ordering::Relaxed);
        self.shared.order.store(self.order, Ordering::Release);
        self.thread.unpark();
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const RATE: SampleRate = SampleRate::new(48_000).unwrap();
    const STEREO: ChannelCount = ChannelCount::new(2).unwrap();

    /// Each sample tells its place.
    struct Counter {
        at: u64,
        end: u64,
        slow: bool,
    }

    impl Performer for Counter {
        fn render(&mut self, block: &mut Vec<Sample>) {
            let end = (self.at + BLOCK as u64).min(self.end);
            block.extend((2 * self.at..2 * end).map(|sample| sample as f32));
            self.at = end;
        }

        fn seek(&mut self, now: &dyn Fn() -> Option<u64>) -> Option<u64> {
            self.at = 0;
            while self.at < now()? {
                if self.slow {
                    std::thread::sleep(Duration::from_millis(1));
                }
                self.at = (self.at + 4800).min(now()?);
            }
            Some(self.at)
        }
    }

    fn counter(end: u64, slow: bool) -> Replay {
        let counter = Counter { at: 0, end, slow };
        Replay::new(counter, STEREO, RATE, Some(48_000.max(end))).unwrap()
    }

    #[test]
    fn goes_to_the_exact_frame() {
        // After the end too.
        let mut replay = counter(48_000, false);
        for thousandths in [250, 750, 100, 0, 1000, 5000, 500] {
            replay.try_seek(Duration::from_millis(thousandths)).unwrap();
            let start = (thousandths * 96).min(96_000);
            assert_eq!(replay.next(), (start < 96_000).then_some(start as f32));
            assert_eq!(replay.by_ref().count() as u64, (96_000 - start).max(1) - 1);
            assert_eq!(replay.next(), None);
        }
        // The file ends before it says so.
        assert_eq!(counter(10_000, false).count(), 20_000);
    }

    #[test]
    fn ends_before_its_announced_length() {
        let mut replay = counter(10_000, false);
        replay.waits = false;
        let start = std::time::Instant::now();
        while replay.next().is_some() {
            assert!(start.elapsed() < Duration::from_secs(10), "it never ends");
        }
        // `Queue` asks again.
        assert_eq!(replay.next(), None);
        replay.try_seek(Duration::ZERO).unwrap();
        assert!(replay.next().is_some());
    }

    #[test]
    fn stays_on_time_while_it_seeks() {
        let mut replay = counter(4_800_000, true);
        replay.waits = false;
        replay.try_seek(Duration::from_secs(20)).unwrap();
        // The second one replaces the first one.
        replay.try_seek(Duration::from_secs(10)).unwrap();
        let mut heard = 0;
        let sound = loop {
            let sample = replay.next().unwrap();
            if sample != 0.0 {
                break sample;
            }
            heard += 1;
            if heard % 512 == 0 {
                std::thread::sleep(Duration::from_millis(1));
            }
        };
        assert!(heard > 0);
        assert_eq!(sound, (10 * 96_000 + heard) as f32);
    }

    #[test]
    fn has_no_duration_beyond_all_limits() {
        let counter = Counter {
            at: 0,
            end: 4800,
            slow: false,
        };
        let slowest = SampleRate::new(1).unwrap();
        let replay = Replay::new(counter, STEREO, slowest, Some(u64::MAX)).unwrap();
        assert_eq!(replay.total_duration(), None);
    }

    #[test]
    fn stops_when_the_performer_panics() {
        struct Broken(bool);
        impl Performer for Broken {
            fn render(&mut self, block: &mut Vec<Sample>) {
                assert!(!self.0, "a damaged file");
                self.0 = true;
                block.resize(2 * BLOCK, 0.5);
            }

            fn seek(&mut self, _: &dyn Fn() -> Option<u64>) -> Option<u64> {
                None
            }
        }
        assert!(Replay::new(Broken(true), STEREO, RATE, None).is_err());
        let mut replay = Replay::new(Broken(false), STEREO, RATE, None).unwrap();
        assert_eq!(replay.by_ref().count(), 2 * BLOCK);
        replay.try_seek(Duration::from_secs(1)).unwrap();
        assert_eq!(replay.next(), None);
    }
}
