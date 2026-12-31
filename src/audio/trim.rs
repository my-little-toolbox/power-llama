//! Silence that encoders add at both ends of a file, to remove for gapless playback.
//!
//! The decoder already does it for MP3, from the LAME header.

use std::fs::File;
use std::io::{Read as _, Seek as _, SeekFrom};
use std::time::Duration;

use rodio::source::SeekError;
use rodio::{ChannelCount, Sample, SampleRate, Source};

/// The largest index of an MP4 file read, in bytes. It holds the cover.
const LARGEST_INDEX: u64 = 64 << 20;

/// In samples, at each end.
const LONGEST_SILENCE: u64 = 16384;

/// What to play of a file, in units of `1 / rate` seconds.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Range {
    pub start: u64,
    pub length: u64,
    pub rate: u32,
}

/// What an MP4 file says. `None` for the other files, and when everything is to be played.
pub fn mp4_range(file: &mut File) -> Option<Range> {
    let index = read_index(file);
    file.rewind().ok()?;
    range(&index?)
}

/// The content of the `moov` box.
fn read_index(file: &mut File) -> Option<Vec<u8>> {
    let mut header = [0; 8];
    file.read_exact(&mut header).ok()?;
    if &header[4..] != b"ftyp" {
        return None;
    }
    let mut at = 0_u64;
    loop {
        let mut header_length = 8;
        let mut length = u64::from(number(&header, 0)?);
        if length == 1 {
            let mut long = [0; 8];
            file.read_exact(&mut long).ok()?;
            length = u64::from_be_bytes(long);
            header_length = 16;
        }
        let content = length.checked_sub(header_length)?;
        if &header[4..] == b"moov" {
            let mut index = Vec::new();
            let read = file
                .take(content.min(LARGEST_INDEX))
                .read_to_end(&mut index);
            return (read.ok()? as u64 == content).then_some(index);
        }
        at = at.checked_add(length)?;
        file.seek(SeekFrom::Start(at)).ok()?;
        file.read_exact(&mut header).ok()?;
    }
}

fn number(data: &[u8], at: usize) -> Option<u32> {
    let bytes = data.get(at..at + 4)?;
    Some(u32::from_be_bytes(bytes.try_into().unwrap()))
}

/// A number of 32 bits, or 64 in the `version` 1 of a box.
fn long(data: &[u8], at: usize, version: u8) -> Option<u64> {
    if version == 0 {
        return number(data, at).map(u64::from);
    }
    let bytes = data.get(at..at + 8)?;
    Some(u64::from_be_bytes(bytes.try_into().unwrap()))
}

/// The boxes in `data`: their names and contents.
fn boxes(mut data: &[u8]) -> impl Iterator<Item = (&[u8], &[u8])> {
    std::iter::from_fn(move || {
        let length = number(data, 0)? as usize;
        let content = data.get(8..length)?;
        let name = &data[4..8];
        data = &data[length..];
        Some((name, content))
    })
}

fn find<'a>(data: &'a [u8], path: &[&[u8]]) -> Option<&'a [u8]> {
    path.iter().try_fold(data, |data, wanted| {
        boxes(data)
            .find(|(name, _)| name == wanted)
            .map(|(_, content)| content)
    })
}

/// The rate and the duration in `mvhd` and `mdhd`.
fn timing(header: &[u8]) -> Option<(u32, u64)> {
    let version = *header.first()?;
    let at = if version == 0 { 12 } else { 20 };
    Some((number(header, at)?, long(header, at + 4, version)?))
}

fn range(index: &[u8]) -> Option<Range> {
    let track = boxes(index)
        .filter(|(name, _)| name == b"trak")
        .map(|(_, track)| track)
        .find(|track| {
            find(track, &[b"mdia", b"hdlr"]).and_then(|h| h.get(8..12)) == Some(b"soun")
        })?;
    let (rate, duration) = timing(find(track, &[b"mdia", b"mdhd"])?)?;
    // The tag may count other samples than the track.
    let tag = itunes(index).filter(|(start, length)| {
        duration
            .checked_sub(start.saturating_add(*length))
            .is_some_and(|padding| padding < LONGEST_SILENCE)
    });
    let (start, length) = tag.or_else(|| {
        let (movie_rate, _) = timing(find(index, &[b"mvhd"])?)?;
        edit(
            find(track, &[b"edts", b"elst"])?,
            movie_rate,
            rate,
            duration,
        )
    })?;
    // Anything else is not the work of an encoder.
    let sensible =
        start < LONGEST_SILENCE && length > 0 && duration / u64::from(rate.max(1)) < 1 << 30;
    (rate > 0 && sensible).then_some(Range {
        start,
        length,
        rate,
    })
}

/// The start and the length in the tag of iTunes: numbers in hexadecimal, of which the second is
/// the delay, and the fourth the length.
fn itunes(index: &[u8]) -> Option<(u64, u64)> {
    let meta = find(index, &[b"udta", b"meta"])?;
    let tags = find(meta.get(4..)?, &[b"ilst"])?;
    let (_, tag) = boxes(tags).find(|(name, tag)| {
        name == b"----" && find(tag, &[b"name"]).and_then(|n| n.get(4..)) == Some(b"iTunSMPB")
    })?;
    let text = std::str::from_utf8(find(tag, &[b"data"])?.get(8..)?).ok()?;
    let mut numbers = text
        .split_whitespace()
        .map(|number| u64::from_str_radix(number, 16).ok());
    let start = numbers.nth(1)??;
    let length = numbers.nth(1)??;
    (length > 0).then_some((start, length))
}

/// The start and the length in the list of edits. Nothing is removed when it has several.
fn edit(list: &[u8], movie_rate: u32, rate: u32, duration: u64) -> Option<(u64, u64)> {
    let version = *list.first()?;
    let (word, entry) = if version == 0 { (4, 12) } else { (8, 20) };
    let mut found = None;
    for i in 0..number(list, 4)?.min(16) as usize {
        let at = 8 + i * entry;
        let (length, start) = (long(list, at, version)?, long(list, at + word, version)?);
        // -1 is a wait before the sound.
        if start == u64::from(u32::MAX) && version == 0 || start == u64::MAX {
            continue;
        }
        if found.replace((start, length)).is_some() {
            return None;
        }
    }
    let (start, length) = found?;
    let after = duration.checked_sub(start)?;
    // The length is often in milliseconds only: the duration of the track is then the exact one.
    let units = |length: u64| length.saturating_mul(rate.into()) / u64::from(movie_rate.max(1));
    let length = if after <= units(length.saturating_add(1)) {
        after
    } else {
        units(length)
    };
    Some((start, length))
}

/// A part of a sound.
pub struct Trimmed<S> {
    source: S,
    start: Duration,
    /// In samples, all channels together.
    length: Option<u64>,
    left: Option<u64>,
}

impl<S: Source> Trimmed<S> {
    pub fn new(mut source: S, range: Option<Range>) -> Self {
        let Some(range) = range else {
            return Self {
                source,
                start: Duration::ZERO,
                length: None,
                left: None,
            };
        };
        let (rate, channels) = (source.sample_rate().get(), source.channels().get());
        // The decoder may give another rate than the one of the file.
        let samples = |units: u64| {
            let frames = units.saturating_mul(rate.into()) / u64::from(range.rate);
            frames.saturating_mul(channels.into())
        };
        for _ in 0..samples(range.start) {
            if source.next().is_none() {
                break;
            }
        }
        let length = Some(samples(range.length));
        Self {
            source,
            start: Duration::from_secs_f64(range.start as f64 / f64::from(range.rate)),
            length,
            left: length,
        }
    }

    fn samples_per_second(&self) -> f64 {
        f64::from(self.source.sample_rate().get()) * f64::from(self.source.channels().get())
    }
}

impl<S: Source> Iterator for Trimmed<S> {
    type Item = Sample;

    fn next(&mut self) -> Option<Sample> {
        if let Some(left) = &mut self.left {
            *left = left.checked_sub(1)?;
        }
        self.source.next()
    }
}

impl<S: Source> Source for Trimmed<S> {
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
        match self.length {
            Some(length) => Some(Duration::from_secs_f64(
                length as f64 / self.samples_per_second(),
            )),
            None => self.source.total_duration(),
        }
    }

    fn try_seek(&mut self, position: Duration) -> Result<(), SeekError> {
        let position = self
            .length
            .and(self.total_duration())
            .map_or(position, |end| position.min(end));
        self.source.try_seek(self.start + position)?;
        if let Some(length) = self.length {
            let channels = u64::from(self.source.channels().get());
            let frames = position.as_secs_f64() * f64::from(self.source.sample_rate().get());
            self.left = Some(length.saturating_sub(frames.round() as u64 * channels));
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn make(name: &[u8], content: &[u8]) -> Vec<u8> {
        let length = 8 + content.len() as u32;
        [&length.to_be_bytes(), name, content].concat()
    }

    fn numbers(numbers: &[u32]) -> Vec<u8> {
        numbers.iter().flat_map(|n| n.to_be_bytes()).collect()
    }

    /// At 44100 Hz, with a film in milliseconds.
    fn index(duration: u32, edits: &[u32], tag: Option<&str>) -> Vec<u8> {
        let handler = [&[0; 8], b"soun".as_slice()].concat();
        let media = [
            make(b"mdhd", &numbers(&[0, 0, 0, 44100, duration])),
            make(b"hdlr", &handler),
        ];
        let list = numbers(&[&[0, edits.len() as u32 / 3], edits].concat());
        let track = [
            make(b"edts", &make(b"elst", &list)),
            make(b"mdia", &media.concat()),
        ];
        let mut index = make(b"mvhd", &numbers(&[0, 0, 0, 1000, 0]));
        index.extend(make(b"trak", &track.concat()));
        if let Some(tag) = tag {
            let tag = [
                make(b"name", b"\0\0\0\0iTunSMPB"),
                make(b"data", &[&[0; 8], tag.as_bytes()].concat()),
            ];
            let tags = make(b"ilst", &make(b"----", &tag.concat()));
            index.extend(make(b"udta", &make(b"meta", &[vec![0; 4], tags].concat())));
        }
        index
    }

    fn found(index: &[u8]) -> Option<(u64, u64)> {
        range(index).map(|range| (range.start, range.length))
    }

    #[test]
    fn refuses_a_box_that_goes_back() {
        // A length written in 64 bits: the end of this box is the start of the file.
        let start = make(b"ftyp", b"M4A ");
        let back = (start.len() as u64).wrapping_neg().to_be_bytes();
        let file = [&start[..], &1_u32.to_be_bytes(), b"free", &back, &[0; 32]].concat();
        let path = std::env::temp_dir().join(format!("power-llama-box-{}", std::process::id()));
        std::fs::write(&path, file).unwrap();
        assert_eq!(mp4_range(&mut File::open(&path).unwrap()), None);
        std::fs::remove_file(path).unwrap();
    }

    #[test]
    fn reads_the_edits_of_mp4_files() {
        let one = 1 << 16;
        // The film only knows that it lasts 1.5 s, the track that 12 samples are to be removed.
        let exact = index(1024 + 66138, &[1500, 1024, one], None);
        assert_eq!(found(&exact), Some((1024, 66138)));
        // The track does not know what to remove at the end.
        let padded = index(67584, &[1500, 1024, one], None);
        assert_eq!(found(&padded), Some((1024, 66150)));
        let after_a_wait = index(67584, &[20, u32::MAX, one, 1500, 1024, one], None);
        assert_eq!(found(&after_a_wait), Some((1024, 66150)));
        let several = index(67584, &[500, 1024, one, 500, 50000, one], None);
        assert_eq!(found(&several), None);
        assert_eq!(found(&index(67584, &[], None)), None);
    }

    #[test]
    fn prefers_the_tag_of_itunes() {
        let tag = " 00000000 00000840 000001CA 0000000000010266 00000000 00000000";
        let edits = [1500, 1024, 1 << 16];
        assert_eq!(found(&index(68608, &edits, Some(tag))), Some((2112, 66150)));
        // It is about another sound.
        assert_eq!(found(&index(67584, &edits, Some(tag))), Some((1024, 66150)));
    }

    #[test]
    fn survives_damaged_files() {
        let tag = " 00000000 00000840 000001CA 0000000000010266 00000000 00000000";
        let index = index(68608, &[1500, 1024, 1 << 16], Some(tag));
        for end in 0..index.len() {
            range(&index[..end]);
            let mut damaged = index.clone();
            damaged[end] = 0xff;
            range(&damaged);
        }
    }
}
