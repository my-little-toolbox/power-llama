//! Music computed from its notes: a place can only be reached from the start, note after note.

use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering::Relaxed};
use std::sync::mpsc::{Receiver, TryRecvError, sync_channel};
use std::time::Duration;

use rodio::source::SeekError;
use rodio::{ChannelCount, Sample, SampleRate, Source};

pub const RATE: SampleRate = SampleRate::new(48_000).unwrap();
pub const CHANNELS: ChannelCount = ChannelCount::new(2).unwrap();

/// Frames computed at a time.
const BLOCK: usize = 1024;

/// Plays notes, from the start.
pub trait Performer: Send + 'static {
    /// Computes the next frames.
    fn render(&mut self, frames: &mut [Sample]);

    /// Only silence comes next.
    fn is_finished(&self) -> bool {
        false
    }

    /// Goes further without listening, by `frames` at most. Returns by how many.
    fn skip(&mut self, frames: u64) -> u64 {
        let count = frames.min(BLOCK as u64);
        self.render(&mut [0.0; 2 * BLOCK][..2 * count as usize]);
        count
    }
}

/// Damaged files can make decoders panic: they stop there, but not the program.
pub fn guard<T>(run: impl FnOnce() -> T) -> Option<T> {
    catch_unwind(AssertUnwindSafe(run)).ok()
}

pub fn duration(frames: u64) -> Duration {
    Duration::from_secs_f64(frames as f64 / f64::from(RATE.get()))
}

pub struct Replay<P> {
    /// A performer at the start.
    begin: Arc<dyn Fn() -> P + Send + Sync>,
    /// Missing while another thread takes it somewhere else, and after a panic.
    performer: Option<P>,
    seeking: Option<Seeking<P>>,
    /// Frames computed since the start.
    time: u64,
    /// Frames until the end.
    length: Option<u64>,
    block: Vec<Sample>,
    at: usize,
}

/// Reaching a place is too long for the thread of the sound, which is silent meanwhile.
struct Seeking<P> {
    /// Time of the sound, which goes on.
    clock: Arc<AtomicU64>,
    found: Receiver<(P, u64)>,
}

impl<P: Performer> Replay<P> {
    /// `None` without music.
    pub fn new(begin: impl Fn() -> P + Send + Sync + 'static, length: Option<u64>) -> Option<Self> {
        let performer = guard(&begin)?;
        if performer.is_finished() || length == Some(0) {
            return None;
        }
        Some(Self {
            begin: Arc::new(begin),
            performer: Some(performer),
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
                Ok((mut performer, mut time)) => {
                    self.seeking = None;
                    // The clock went on a little since the last look of the other thread.
                    self.performer = guard(|| {
                        while time < self.time {
                            time += performer.skip(self.time - time);
                        }
                        performer
                    });
                }
                Err(TryRecvError::Empty) => {
                    self.time += count;
                    seeking.clock.store(self.time, Relaxed);
                    return Some(());
                }
                Err(TryRecvError::Disconnected) => self.seeking = None,
            }
        }
        let mut performer = self.performer.take()?;
        if performer.is_finished() {
            return None;
        }
        guard(|| performer.render(&mut self.block))?;
        self.performer = Some(performer);
        self.time += count;
        Some(())
    }
}

impl<P: Performer> Iterator for Replay<P> {
    type Item = Sample;

    fn next(&mut self) -> Option<Sample> {
        if self.at >= self.block.len() {
            self.fill()?;
        }
        self.at += 1;
        Some(self.block[self.at - 1])
    }
}

impl<P: Performer> Source for Replay<P> {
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
        let target = target.min(self.length.unwrap_or(u64::MAX));
        // Forward, it goes on from here.
        let here = self.performer.take().filter(|_| target >= self.time);
        let here = here.map(|performer| (performer, self.time));
        let begin = self.begin.clone();
        let clock = Arc::new(AtomicU64::new(target));
        let time = clock.clone();
        let (sender, found) = sync_channel(1);
        let run = move || {
            guard(|| {
                let (mut performer, mut at) = here.unwrap_or_else(|| (begin(), 0));
                // Without another owner of the clock, nobody waits for it any more.
                while Arc::strong_count(&time) > 1 {
                    let left = time.load(Relaxed).saturating_sub(at);
                    if left == 0 || performer.is_finished() {
                        // Nothing to do if nobody waits.
                        let _ = sender.send((performer, at));
                        return;
                    }
                    at += performer.skip(left);
                }
            });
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
impl<P: Performer> Replay<P> {
    /// Seeks, without the silence that the sound would have.
    pub fn go_to(&mut self, position: Duration) {
        self.try_seek(position).unwrap();
        let seeking = self.seeking.take().unwrap();
        let (performer, time) = seeking.found.recv().unwrap();
        assert_eq!(time, self.time);
        self.performer = Some(performer);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Each sample tells its place.
    struct Counter(u64);

    impl Performer for Counter {
        fn render(&mut self, frames: &mut [Sample]) {
            for sample in frames {
                *sample = self.0 as f32;
                self.0 += 1;
            }
        }

        fn skip(&mut self, frames: u64) -> u64 {
            std::thread::sleep(Duration::from_millis(1));
            let count = frames.min(4800);
            self.0 += 2 * count;
            count
        }
    }

    #[test]
    fn goes_to_the_exact_frame() {
        let mut replay = Replay::new(|| Counter(0), Some(48_000)).unwrap();
        for thousandths in [250, 750, 100, 0, 1000, 5000] {
            replay.go_to(Duration::from_millis(thousandths));
            let start = (thousandths * 96).min(96_000);
            assert_eq!(replay.next(), (start < 96_000).then_some(start as f32));
            assert_eq!(replay.by_ref().count() as u64, (96_000 - start).max(1) - 1);
        }
    }

    #[test]
    fn stays_on_time_while_it_seeks() {
        let mut replay = Replay::new(|| Counter(0), Some(4_800_000)).unwrap();
        replay.try_seek(Duration::from_secs(20)).unwrap();
        // The second one replaces the first one.
        replay.try_seek(Duration::from_secs(10)).unwrap();
        let mut heard = 0;
        loop {
            assert!(replay.fill().is_some());
            if replay.seeking.is_none() {
                break;
            }
            assert!(replay.block.iter().all(|sample| *sample == 0.0));
            heard += replay.block.len();
            std::thread::sleep(Duration::from_millis(1));
        }
        assert!(heard > 0);
        assert_eq!(replay.next(), Some((10 * 96_000 + heard) as f32));
    }

    #[test]
    fn stops_when_the_performer_panics() {
        struct Broken;
        impl Performer for Broken {
            fn render(&mut self, _: &mut [Sample]) {
                panic!("a damaged file");
            }
        }
        let mut replay = Replay::new(|| Broken, None).unwrap();
        assert_eq!(replay.next(), None);
        replay.try_seek(Duration::from_secs(1)).unwrap();
        // Silence until the other thread gives up.
        assert!(replay.by_ref().all(|sample| sample == 0.0));
    }
}
