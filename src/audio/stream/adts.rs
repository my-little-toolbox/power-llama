//! Raw AAC, as radios send it, for a decoder that only knows one of the four headers of its frames: that
//! of MPEG-4 without a checksum.

use std::io::{self, Read, Seek, SeekFrom};

use super::Shared;

const HEADER: usize = 7;
const CHECKSUM: usize = 2;

pub struct Adts {
    connection: Shared,
    frame: Vec<u8>,
    at: usize,
    /// The last frame was where the one before said.
    sure: bool,
}

/// The length of the frame that starts with this, header included. `None` when it is something else.
fn length(header: &[u8]) -> Option<usize> {
    let &[0xff, flags, format, a, b, c, _] = header else {
        return None;
    };
    let length = usize::from(a & 3) << 11 | usize::from(b) << 3 | usize::from(c) >> 5;
    let known = flags & 0xf6 == 0xf0 && (format >> 2) & 0xf < 13;
    (known && length > HEADER + CHECKSUM).then_some(length)
}

pub fn is_adts(start: &[u8]) -> bool {
    matches!(start, [0xff, flags, ..] if flags & 0xf6 == 0xf0)
}

impl Adts {
    pub fn new(connection: Shared) -> Self {
        Self {
            connection,
            frame: Vec::new(),
            at: 0,
            sure: false,
        }
    }

    /// The next frame, with the header that the decoder knows.
    fn load(&mut self) -> io::Result<()> {
        let mut connection = self.connection.lock();
        let mut header = [0; HEADER];
        connection.read_exact(&mut header)?;
        loop {
            if let Some(length) = length(&header) {
                let mut frame = header.to_vec();
                frame.resize(length, 0);
                connection.read_exact(&mut frame[HEADER..])?;
                // Sound may look like a header: another one must follow.
                let mut next = [0; HEADER];
                let followed = self.sure || {
                    let ended = connection.read_exact(&mut next).is_err();
                    if !ended {
                        connection.give_back(&next);
                    }
                    ended || self::length(&next).is_some()
                };
                if followed {
                    self.sure = true;
                    self.at = 0;
                    self.frame = plain(frame);
                    return Ok(());
                }
                connection.give_back(&frame[HEADER..]);
            }
            self.sure = false;
            header.rotate_left(1);
            connection.read_exact(&mut header[HEADER - 1..])?;
        }
    }
}

/// Changes the header of a whole frame.
fn plain(mut frame: Vec<u8>) -> Vec<u8> {
    if frame[1] & 1 == 0 {
        frame.drain(HEADER..HEADER + CHECKSUM);
        let length = frame.len();
        frame[3] = frame[3] & !3 | (length >> 11) as u8;
        frame[4] = (length >> 3) as u8;
        frame[5] = frame[5] & 0x1f | (length << 5) as u8;
    }
    frame[1] = 0xf1;
    frame
}

impl Read for Adts {
    fn read(&mut self, buffer: &mut [u8]) -> io::Result<usize> {
        if self.at >= self.frame.len() {
            match self.load() {
                Err(e) if e.kind() == io::ErrorKind::UnexpectedEof => return Ok(0),
                result => result?,
            }
        }
        let count = buffer.len().min(self.frame.len() - self.at);
        buffer[..count].copy_from_slice(&self.frame[self.at..self.at + count]);
        self.at += count;
        Ok(count)
    }
}

impl Seek for Adts {
    fn seek(&mut self, _: SeekFrom) -> io::Result<u64> {
        Err(io::ErrorKind::Unsupported.into())
    }
}
