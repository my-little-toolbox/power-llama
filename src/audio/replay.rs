//! Sound that takes long to compute, that comes from the code of a plugin, or from a file that may be on a slow
//! disk: another thread does it, for the one of the sound to never wait.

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
/// The same for files, in seconds: the disk may be far away.
const AHEAD_OF_FILES: usize = 2;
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

    /// That of the last block, when it may change.
    fn format(&self) -> Option<Format> {
        None
    }
}

type Format = (ChannelCount, SampleRate);
pub type Sound = Box<dyn Source + Send>;

/// Reads a sound from a file.
struct FromFile<F> {
    sound: Sound,
    /// Reads the file again, for those that cannot seek.
    open: F,
    /// Of the last block.
    format: Format,
    /// A frame already read, which does not have the format of the block before.
    pending: Vec<Sample>,
}

impl<F: Fn() -> Result<Sound, String>> FromFile<F> {
    /// Adds a frame, or keeps it in `pending`. None: the end of the block.
    fn read(&mut self, block: &mut Vec<Sample>) -> Option<()> {
        let sample = self.sound.next()?;
        // Only known once the sample is read.
        let format = (self.sound.channels(), self.sound.sample_rate());
        let others = usize::from(format.0.get()) - 1;
        let changes = format != self.format && !block.is_empty();
        let to = if changes { &mut self.pending } else { block };
        to.push(sample);
        to.extend(self.sound.by_ref().take(others));
        if changes {
            return None;
        }
        self.format = format;
        Some(())
    }
}

impl<F: Fn() -> Result<Sound, String> + Send + 'static> Performer for FromFile<F> {
    fn render(&mut self, block: &mut Vec<Sample>) {
        if !self.pending.is_empty() {
            self.format = (self.sound.channels(), self.sound.sample_rate());
            block.append(&mut self.pending);
        }
        while block.len() < BLOCK * usize::from(self.format.0.get()) && self.read(block).is_some() {
        }
    }

    fn seek(&mut self, now: &dyn Fn() -> Option<u64>) -> Option<u64> {
        self.pending.clear();
        let target = now()?;
        let seconds = target as f64 / f64::from(self.sound.sample_rate().get());
        let position = Duration::try_from_secs_f64(seconds).ok()?;
        if self.sound.try_seek(position).is_ok() {
            return Some(target);
        }
        self.sound = (self.open)().ok()?;
        let mut frame = Vec::new();
        for time in 0..target {
            if time % BLOCK as u64 == 0 {
                now()?;
            }
            frame.clear();
            self.read(&mut frame)?;
        }
        Some(target)
    }

    fn format(&self) -> Option<Format> {
        Some(self.format)
    }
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
    format: Format,
    /// None: the end.
    samples: Vec<Sample>,
}

pub struct Replay {
    channels: ChannelCount,
    rate: SampleRate,
    /// Frames until the end.
    length: Option<u64>,
    /// What a file says, which may be wrong: the sound does not stop there.
    duration: Option<Duration>,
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
        Self::start(performer, (channels, rate), length, AHEAD)
    }

    /// `open` gives the sound of a file.
    pub fn of_file(
        open: impl Fn() -> Result<Sound, String> + Send + 'static,
    ) -> Result<Self, String> {
        let sound = open()?;
        let format = (sound.channels(), sound.sample_rate());
        let duration = sound.total_duration();
        let ahead = format.1.get() as usize * AHEAD_OF_FILES / BLOCK;
        let performer = FromFile {
            sound,
            open,
            format,
            pending: Vec::new(),
        };
        let mut replay = Self::start(performer, format, None, ahead.max(AHEAD))?;
        replay.duration = duration;
        Ok(replay)
    }

    fn start(
        performer: impl Performer,
        format: Format,
        length: Option<u64>,
        ahead: usize,
    ) -> Result<Self, String> {
        let shared = Arc::new(Shared {
            order: AtomicU32::new(0),
            clock: AtomicU64::new(0),
        });
        let (sender, blocks) = sync_channel(ahead);
        let asked = shared.clone();
        let thread = std::thread::Builder::new()
            .name("decoder".to_owned())
            .spawn(move || _ = guard(|| perform(performer, format, &asked, &sender)))
            .map_err(|e| e.to_string())?;
        let mut replay = Self {
            channels: format.0,
            rate: format.1,
            length,
            duration: None,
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
        (self.channels, self.rate) = block.format;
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
    format: Format,
    shared: &Shared,
    blocks: &SyncSender<Block>,
) {
    let (mut order, mut start) = (0, 0);
    loop {
        let wanted = shared.order.load(Ordering::Acquire);
        if wanted == GONE {
            return;
        }
        let mut samples = Vec::with_capacity(BLOCK * usize::from(format.0.get()));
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
        }
        let format = performer.format().unwrap_or(format);
        let channels = usize::from(format.0.get());
        // A damaged file may end in the middle of a frame.
        samples.truncate(samples.len() / channels * channels);
        let length = samples.len() / channels;
        let block = Block {
            order,
            start,
            format,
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
        if self.duration.is_some() {
            return self.duration;
        }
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
    use std::sync::Mutex;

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

    /// Each sample tells its place. It changes format in the middle, and cannot seek.
    struct Tape {
        at: usize,
        format: (u16, u32),
        /// It waits there, as a disk that does not answer.
        stuck: Option<(usize, Receiver<()>)>,
    }

    impl Iterator for Tape {
        type Item = Sample;

        fn next(&mut self) -> Option<Sample> {
            if let Some((_, wait)) = self.stuck.take_if(|(at, _)| *at == self.at) {
                let _ = wait.recv();
            }
            self.format = if self.at < 10_000 {
                (2, 48_000)
            } else {
                (1, 24_000)
            };
            self.at += 1;
            (self.at <= 20_000).then_some(self.at as Sample)
        }
    }

    impl Source for Tape {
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
            Some(Duration::from_millis(1))
        }
    }

    fn tape(stuck: Option<(usize, Receiver<()>)>) -> Replay {
        let stuck = Mutex::new(stuck);
        let open = move || {
            let sound: Sound = Box::new(Tape {
                at: 0,
                format: (2, 48_000),
                stuck: stuck.lock().unwrap().take(),
            });
            Ok(sound)
        };
        Replay::of_file(open).unwrap()
    }

    #[test]
    fn plays_a_file_as_it_is() {
        let mut replay = tape(None);
        for i in 1..=20_000 {
            assert_eq!(replay.next(), Some(i as Sample));
            let format = (replay.channels().get(), replay.sample_rate().get());
            let expected = if i <= 10_000 {
                (2, 48_000)
            } else {
                (1, 24_000)
            };
            assert_eq!(format, expected, "at {i}");
        }
        assert_eq!(replay.next(), None);
    }

    #[test]
    fn seeks_in_a_file_that_cannot() {
        let mut replay = tape(None);
        assert_eq!(replay.by_ref().take(6000).count(), 6000);
        for thousandths in [80, 20] {
            replay.try_seek(Duration::from_millis(thousandths)).unwrap();
            assert_eq!(replay.next(), Some((thousandths * 96 + 1) as Sample));
        }
    }

    #[test]
    fn is_silent_while_the_disk_does_not_answer() {
        let (answer, wait) = sync_channel(1);
        let mut replay = tape(Some((6000, wait)));
        replay.waits = false;
        let start = std::time::Instant::now();
        let mut last = 0.0;
        // It would never come back if it waited.
        while last < 4096.0 || replay.next() != Some(0.0) {
            last = replay.next().unwrap().max(last);
            assert!(start.elapsed() < Duration::from_secs(10));
        }
        answer.send(()).unwrap();
        // The sound goes on where it was.
        let next = replay.find(|sample| *sample != 0.0).unwrap();
        assert!(next > last && next <= last + 2.0, "{last}, then {next}");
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
