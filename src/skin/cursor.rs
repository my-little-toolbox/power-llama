//! Mouse cursors of skins: .cur files, which may hold an animation (.ani) under the same name.

use std::time::Duration;

use super::bitmap;
use super::canvas::Canvas;

/// Those of the format, without their extension. `render::cursors` tells where they are used.
pub const FILES: [&str; 24] = [
    "close", "eqclose", "eqnormal", "eqslid", "eqtitle", "mainmenu", "min", "mmenu", "normal",
    "pclose", "pnormal", "posbar", "psize", "ptbar", "pvscroll", "pwinbut", "pwsnorm", "pwssize",
    "songname", "titlebar", "volbal", "winbut", "wsnormal", "wsposbar",
];

const MAX_SIDE: i32 = 256;
const MAX_FRAMES: usize = 1000;
/// Of all the pictures of an animation: 256 of the usual size, 64 pixels at most.
const MAX_PIXELS: i32 = 1 << 20;

#[derive(Debug, Clone, PartialEq)]
pub struct Frame {
    pub picture: Canvas,
    /// The pixel that points.
    pub hotspot: (i32, i32),
}

#[derive(Debug, Clone, PartialEq)]
pub struct Cursor {
    pub frames: Vec<Frame>,
    /// Frames in the order of the animation, with how long each one stays.
    steps: Vec<(usize, Duration)>,
}

impl Cursor {
    pub fn read(bytes: &[u8]) -> Option<Self> {
        if bytes.starts_with(b"RIFF") {
            return animation(bytes);
        }
        Some(Self {
            frames: vec![frame(bytes)?],
            steps: vec![(0, Duration::ZERO)],
        })
    }

    /// Frame to show after some time, and when to show the next one if it moves.
    pub fn at(&self, elapsed: Duration) -> (usize, Option<Duration>) {
        let total: Duration = self.steps.iter().map(|(_, time)| *time).sum();
        if self.steps.len() < 2 || total.is_zero() {
            return (self.steps[0].0, None);
        }
        let mut left = Duration::from_nanos((elapsed.as_nanos() % total.as_nanos()) as u64);
        for &(frame, time) in &self.steps {
            if left < time {
                return (frame, Some(time - left));
            }
            left -= time;
        }
        (self.steps[0].0, None)
    }
}

fn number<const N: usize>(bytes: &[u8], at: usize) -> Option<u32> {
    let mut value = [0; 4];
    value[..N].copy_from_slice(bytes.get(at..at.checked_add(N)?)?);
    Some(u32::from_le_bytes(value))
}

/// Reads the best picture of a .cur file.
fn frame(bytes: &[u8]) -> Option<Frame> {
    let kind = number::<2>(bytes, 2)?;
    if number::<2>(bytes, 0)? != 0 || !matches!(kind, 1 | 2) {
        return None;
    }
    let count = number::<2>(bytes, 4)? as usize;
    let entries: Vec<&[u8; 16]> = bytes[6..].as_chunks().0.iter().take(count).collect();
    // The size of cursors on Windows.
    let entry = entries.iter().find(|entry| entry[0] == 32);
    let entry = entry.or(entries.first())?;
    let start = number::<4>(&entry[..], 12)? as usize;
    let data = bytes.get(start..)?;
    let picture = if data.starts_with(b"\x89PNG") {
        super::decode(data, MAX_SIDE as u32)?
    } else {
        bitmap::read_with_mask(data, MAX_SIDE)?
    };
    if picture.height == 0 {
        return None;
    }
    // Icons have something else there.
    let hotspot = if kind == 2 {
        let side = |at, size: i32| Some((number::<2>(&entry[..], at)? as i32).min(size - 1));
        (side(4, picture.width)?, side(6, picture.height)?)
    } else {
        (0, 0)
    };
    Some(Frame { picture, hotspot })
}

/// Name and content of the parts of a RIFF file.
fn chunks(mut bytes: &[u8]) -> impl Iterator<Item = (&[u8], &[u8])> {
    std::iter::from_fn(move || {
        let (name, rest) = bytes.split_at_checked(4)?;
        let size = number::<4>(rest, 0)? as usize;
        let content = &rest[4..];
        let size = size.min(content.len());
        // An even number of bytes.
        bytes = content.get(size.next_multiple_of(2)..).unwrap_or_default();
        Some((name, &content[..size]))
    })
}

fn animation(bytes: &[u8]) -> Option<Cursor> {
    if bytes.get(8..12)? != b"ACON" {
        return None;
    }
    let numbers = |bytes: &[u8]| -> Vec<u32> {
        let numbers = bytes.as_chunks().0.iter().map(|b| u32::from_le_bytes(*b));
        numbers.take(MAX_FRAMES).collect()
    };
    let (mut rate, mut rates, mut order, mut frames) = (1, vec![], vec![], vec![]);
    for (name, content) in chunks(&bytes[12..]) {
        match name {
            b"anih" => rate = number::<4>(content, 28)?,
            b"rate" => rates = numbers(content),
            b"seq " => order = numbers(content),
            b"LIST" if content.starts_with(b"fram") => {
                let icons = chunks(&content[4..]).filter(|(name, _)| *name == b"icon");
                let mut left = MAX_PIXELS;
                let read = icons.take(MAX_FRAMES).map(|(_, icon)| {
                    let frame = frame(icon)?;
                    left -= frame.picture.width * frame.picture.height;
                    (left >= 0).then_some(frame)
                });
                frames = read.collect::<Option<Vec<_>>>()?;
            }
            _ => {}
        }
    }
    if order.is_empty() {
        order = (0..frames.len() as u32).collect();
    }
    let steps: Vec<_> = order
        .iter()
        .enumerate()
        .filter(|(_, frame)| (**frame as usize) < frames.len())
        .map(|(i, &frame)| {
            // In sixtieths of a second.
            let time = rates.get(i).copied().unwrap_or(rate).clamp(1, 60 * 60);
            (frame as usize, Duration::from_secs(1) * time / 60)
        })
        .collect();
    (!steps.is_empty()).then_some(Cursor { frames, steps })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::skin::bitmap::tests::dib;

    /// Two pixels: `color`, then a transparent one.
    fn cur(color: u32, hotspot: (u16, u16)) -> Vec<u8> {
        // The line of indices, then that of the mask.
        let data = [0b0100_0000, 0, 0, 0, 0b0100_0000, 0, 0, 0];
        let picture = dib((2, 2), 1, 0, &[color, 0], &data);
        let mut b = vec![0, 0, 2, 0, 1, 0, 2, 1, 0, 0];
        b.extend(hotspot.0.to_le_bytes());
        b.extend(hotspot.1.to_le_bytes());
        b.extend((picture.len() as u32).to_le_bytes());
        b.extend(22u32.to_le_bytes());
        b.extend(picture);
        b
    }

    fn chunk(name: &[u8], content: &[u8]) -> Vec<u8> {
        let size = (content.len() as u32).to_le_bytes();
        let mut b = [name, &size, content].concat();
        b.resize(b.len().next_multiple_of(2), 0);
        b
    }

    #[test]
    fn reads_a_cursor() {
        let cursor = Cursor::read(&cur(0xff_0000, (1, 0))).unwrap();
        let frame = &cursor.frames[0];
        assert_eq!(frame.hotspot, (1, 0));
        assert_eq!((frame.picture.width, frame.picture.height), (2, 1));
        assert_eq!(frame.picture.get(0, 0), Some([255, 0, 0, 255]));
        assert_eq!(frame.picture.get(1, 0).unwrap()[3], 0);
        assert_eq!(cursor.at(Duration::from_secs(9)), (0, None));
        // A hot spot outside of the picture is brought back.
        let cursor = Cursor::read(&cur(0, (40, 40))).unwrap();
        assert_eq!(cursor.frames[0].hotspot, (1, 0));
    }

    #[test]
    fn reads_an_animation() {
        let icons = [
            chunk(b"icon", &cur(1, (0, 0))),
            chunk(b"icon", &cur(2, (0, 0))),
        ];
        let list = [b"fram".to_vec(), icons.concat()].concat();
        let numbers = |n: &[u32]| n.iter().flat_map(|n| n.to_le_bytes()).collect::<Vec<_>>();
        let parts = [
            b"ACON".to_vec(),
            chunk(b"anih", &numbers(&[36, 2, 3, 0, 0, 0, 0, 6, 1])),
            chunk(b"rate", &numbers(&[6, 12, 6])),
            chunk(b"seq ", &numbers(&[0, 1, 0])),
            chunk(b"LIST", &list),
        ];
        let cursor = Cursor::read(&chunk(b"RIFF", &parts.concat())).unwrap();
        assert_eq!(cursor.frames.len(), 2);
        let ms = Duration::from_millis;
        assert_eq!(cursor.at(ms(50)), (0, Some(ms(50))));
        assert_eq!(cursor.at(ms(100)), (1, Some(ms(200))));
        assert_eq!(cursor.at(ms(350)).0, 0);
        assert_eq!(cursor.at(ms(500)).0, 1);
    }

    #[test]
    fn refuses_huge_animations() {
        let mut large = cur(1, (0, 0));
        let picture = dib((256, 512), 1, 0, &[1, 0], &[0; 256 * 32 * 2]);
        large.truncate(22);
        large.extend(picture);
        assert!(Cursor::read(&large).is_some());
        let animation = |count: usize| {
            let icons = chunk(b"icon", &large).repeat(count);
            let list = chunk(b"LIST", &[b"fram".to_vec(), icons].concat());
            chunk(b"RIFF", &[b"ACON".to_vec(), list].concat())
        };
        assert!(Cursor::read(&animation(16)).is_some());
        assert!(Cursor::read(&animation(17)).is_none());
    }

    #[test]
    fn refuses_damaged_files() {
        let whole = cur(1, (0, 0));
        for length in 0..whole.len() - 4 {
            assert!(Cursor::read(&whole[..length]).is_none(), "{length}");
        }
        assert!(Cursor::read(b"RIFF\0\0\0\0ACON").is_none());
    }
}
