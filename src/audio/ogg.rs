//! Opus, and the formats of plugins, in Ogg files. rodio reads the other sounds of this container.

mod codec;
mod pages;

#[cfg(test)]
pub use pages::page;

use std::collections::VecDeque;
use std::io::{Read, Seek};
use std::time::Duration;

use rodio::source::SeekError;
use rodio::{ChannelCount, Sample, SampleRate, Source};

use super::replay::{BLOCK, Performer, Replay};
use codec::Codec;
use pages::{Page, Pages};

/// Time that decoders need to be exact again after seeking. Opus asks for 80 ms, others need more.
const PREROLL: Duration = Duration::from_millis(400);

/// Below this size, pages are read one after another to find a time.
const NEAR: u64 = 64 << 10;

/// Pages tell the time in frames, since the start of the stream: a `granule`.
pub struct Ogg<R> {
    pages: Pages<R>,
    codec: Codec,
    /// Offset of the first page with sound.
    sound: u64,
    /// Time of the first frame in the file, before what is skipped.
    start: i64,
    /// Time of the first and last frames to play.
    first: i64,
    end: Option<i64>,

    packets: VecDeque<Vec<u8>>,
    /// The start of a packet that goes on in the next page.
    partial: Vec<u8>,
    block: Vec<Sample>,
    at: usize,
    /// Time of the next packet.
    time: i64,
    /// Frames before this time are not played.
    from: i64,
}

fn no_sound() -> String {
    "the file has no sound".to_owned()
}

impl<R: Read + Seek> Ogg<R> {
    /// `None` when it holds something else.
    pub fn open(source: R) -> Option<Result<Self, String>> {
        let mut pages = Pages::new(source)?;
        let first = pages.next()?;
        let header = first.body.get(..first.lengths.first().copied()?.into())?;
        let codec = Codec::new(header)?;
        Some(codec.and_then(|codec| {
            let mut ogg = Self::with(pages, codec).ok_or_else(no_sound)?;
            ogg.end = ogg.pages.last_granule();
            ogg.go_to_start().ok_or_else(no_sound)?;
            Ok(ogg)
        }))
    }

    /// Whether it is for this decoder, from its first packet.
    pub fn knows(header: &[u8]) -> bool {
        Codec::knows(header)
    }

    /// A sound that comes from the network, and does not say when it ends.
    pub fn live(source: R) -> Option<Result<Self, String>> {
        let mut pages = Pages::live(source);
        let first = pages.next()?;
        let header = first.body.get(..first.lengths.first().copied()?.into())?;
        let codec = Codec::new(header)?;
        Some(codec.and_then(|codec| Self::with(pages, codec).ok_or_else(no_sound)))
    }

    /// Reads up to the first page with sound, which plays next.
    fn with(pages: Pages<R>, codec: Codec) -> Option<Self> {
        let mut ogg = Self {
            pages,
            codec,
            sound: 0,
            start: 0,
            first: 0,
            end: None,
            packets: VecDeque::new(),
            partial: Vec::new(),
            block: Vec::new(),
            at: 0,
            time: 0,
            from: 0,
        };
        // The sound starts on its own page.
        while ogg.packets.len() < ogg.codec.headers() {
            ogg.load()?;
        }
        ogg.packets.clear();
        ogg.sound = ogg.pages.position();

        // The first page may be the last one too: it then tells where to stop, not where it starts.
        let (granule, last) = loop {
            let page = ogg.load()?;
            if let Some(granule) = page.granule {
                break (granule, page.last);
            }
        };
        let length: i64 = ogg.packets.iter().map(|p| ogg.codec.duration(p)).sum();
        ogg.start = if last { 0 } else { granule - length };
        ogg.first = ogg.start.max(0) + ogg.codec.skipped();
        ogg.time = ogg.start;
        ogg.from = ogg.first;
        Some(ogg)
    }

    /// Adds the packets of the next page.
    fn load(&mut self) -> Option<Page> {
        let page = self.pages.next()?;
        if !page.continued {
            self.partial.clear();
        }
        let mut body = page.body.as_slice();
        for &length in &page.lengths {
            let (segment, rest) = body.split_at(length.into());
            body = rest;
            self.partial.extend_from_slice(segment);
            if length < 255 {
                self.packets.push_back(std::mem::take(&mut self.partial));
            }
        }
        Some(page)
    }

    fn clear(&mut self) {
        self.packets.clear();
        self.partial.clear();
        self.block.clear();
        self.at = 0;
    }

    fn go_to_start(&mut self) -> Option<()> {
        self.clear();
        self.time = self.start;
        self.pages.go_to(self.sound)
    }

    /// Goes after the last page that ends before `time`.
    fn go_before(&mut self, time: i64) -> Option<()> {
        let (mut low, mut high) = (self.sound, self.pages.length());
        while high - low > NEAR {
            let middle = low + (high - low) / 2;
            self.pages.go_to(middle)?;
            match self.pages.next_timed() {
                Some((offset, granule)) if offset < high && granule <= time => low = offset,
                _ => high = middle,
            }
        }
        self.pages.go_to(low)?;
        let mut found = None;
        while let Some((offset, granule)) = self.pages.next_timed() {
            if granule > time {
                break;
            }
            found = Some((offset, granule));
        }
        let Some((offset, granule)) = found else {
            return self.go_to_start();
        };
        self.clear();
        self.pages.go_to(offset)?;
        // Its last packet may go on in the next page.
        self.load()?;
        self.packets.clear();
        self.time = granule;
        Some(())
    }

    /// Decodes the next packet.
    fn fill(&mut self) -> Option<()> {
        while self.packets.is_empty() {
            self.load()?;
        }
        let packet = self.packets.pop_front()?;
        self.block.clear();
        self.codec.decode(&packet, &mut self.block);
        let channels = usize::from(self.codec.channels.get());
        let start = self.time;
        let frames = self.block.len() / channels;
        self.time += frames as i64;
        let within =
            |time: i64| time.saturating_sub(start).clamp(0, frames as i64) as usize * channels;
        self.block.truncate(within(self.end.unwrap_or(i64::MAX)));
        self.at = within(self.from);
        Some(())
    }
}

impl<R: Read + Seek + Send + 'static> Ogg<R> {
    /// What plays it: a plugin decodes in a thread of its own.
    pub fn into_source(self) -> Result<Box<dyn Source + Send>, String> {
        if !self.codec.is_of_plugin() {
            return Ok(Box::new(self));
        }
        let (channels, rate) = (self.codec.channels, self.codec.rate);
        let length = self.end.map(|end| (end - self.first).max(0) as u64);
        Ok(Box::new(Replay::new(self, channels, rate, length)?))
    }
}

impl<R: Read + Seek + Send + 'static> Performer for Ogg<R> {
    fn render(&mut self, block: &mut Vec<Sample>) {
        let samples = BLOCK * usize::from(self.codec.channels.get());
        block.extend(self.take(samples));
    }

    fn seek(&mut self, now: &dyn Fn() -> Option<u64>) -> Option<u64> {
        let frame = now()?;
        let seconds = frame as f64 / f64::from(self.codec.rate.get());
        let position = Duration::try_from_secs_f64(seconds).ok()?;
        self.try_seek(position).ok()?;
        Some(frame)
    }
}

impl<R: Read + Seek> Iterator for Ogg<R> {
    type Item = Sample;

    fn next(&mut self) -> Option<Sample> {
        while self.at >= self.block.len() {
            if self.end.is_some_and(|end| self.time >= end) {
                return None;
            }
            self.fill()?;
        }
        self.at += 1;
        Some(self.block[self.at - 1])
    }
}

impl<R: Read + Seek> Source for Ogg<R> {
    fn current_span_len(&self) -> Option<usize> {
        None
    }

    fn channels(&self) -> ChannelCount {
        self.codec.channels
    }

    fn sample_rate(&self) -> SampleRate {
        self.codec.rate
    }

    fn total_duration(&self) -> Option<Duration> {
        let frames = u64::try_from(self.end? - self.first).ok()?;
        Some(Duration::from_secs_f64(
            frames as f64 / f64::from(self.codec.rate.get()),
        ))
    }

    fn try_seek(&mut self, position: Duration) -> Result<(), SeekError> {
        let rate = f64::from(self.codec.rate.get());
        let frames = |duration: Duration| (duration.as_secs_f64() * rate).round() as i64;
        let time = self.first.saturating_add(frames(position));
        let time = time.min(self.end.unwrap_or(i64::MAX));
        self.codec.reset();
        self.go_before(time - frames(PREROLL))
            .ok_or_else(|| SeekError::Other(std::sync::Arc::new(std::io::Error::other("seek"))))?;
        self.from = time;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Cursor;

    const OPUS: &[u8] = include_bytes!("../../tests/fixtures/sine.opus");
    const VORBIS: &[u8] = include_bytes!("../../tests/fixtures/sine.ogg");

    fn open(data: &[u8]) -> Ogg<Cursor<&[u8]>> {
        Ogg::open(Cursor::new(data)).unwrap().unwrap()
    }

    #[test]
    fn leaves_other_sounds() {
        assert!(Ogg::open(Cursor::new(VORBIS)).is_none());
        assert!(Ogg::open(Cursor::new(&OPUS[..20])).is_none());
    }

    #[test]
    fn seeks_to_the_exact_frame() {
        {
            let mut ogg = open(OPUS);
            let rate = ogg.sample_rate().get() as usize;
            let all: Vec<f32> = ogg.by_ref().collect();
            for thousandths in [900, 0, 500, 1000, 250] {
                ogg.try_seek(Duration::from_millis(thousandths)).unwrap();
                let rest: Vec<f32> = ogg.by_ref().collect();
                let start = 2 * (rate * thousandths as usize / 1000);
                let expected = &all[start.min(all.len())..];
                assert_eq!(rest.len(), expected.len(), "at {thousandths}");
                let far = |(a, b): (&f32, &f32)| (a - b).abs() > 0.01;
                assert!(!rest.iter().zip(expected).any(far), "at {thousandths}");
            }
        }
    }

    #[test]
    fn survives_damaged_files() {
        {
            let data = OPUS;
            let length = open(data).count();
            for at in (0..data.len()).step_by(97) {
                if let Some(Ok(ogg)) = Ogg::open(Cursor::new(&data[..at])) {
                    assert!(ogg.count() <= length);
                }
                let mut damaged = data.to_vec();
                damaged[at] ^= 0x55;
                if let Some(Ok(mut ogg)) = Ogg::open(Cursor::new(damaged.as_slice())) {
                    assert!(ogg.by_ref().count() <= length);
                    let _ = ogg.try_seek(Duration::from_millis(500));
                    assert!(ogg.count() <= length);
                }
            }
        }
    }
}
