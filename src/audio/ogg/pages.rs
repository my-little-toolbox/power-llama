//! The pages of an Ogg file (RFC 3533).

use std::io::{BufReader, Read, Seek, SeekFrom};

const MAGIC: &[u8] = b"OggS";
const HEADER: usize = 27;

/// The largest page.
const LARGEST: u64 = HEADER as u64 + 255 + 255 * 255;

pub struct Page {
    /// It starts with the end of a packet of the page before.
    pub continued: bool,
    pub last: bool,
    /// Time at the end of the last packet that ends here, if one does.
    pub granule: Option<i64>,
    /// Of the segments. A packet ends with one below 255.
    pub lengths: Vec<u8>,
    pub body: Vec<u8>,
}

/// The pages of the first stream in the file.
pub struct Pages<R> {
    source: BufReader<R>,
    /// Offset of the next page.
    position: u64,
    /// `None`: it comes from the network, and only goes forward.
    length: Option<u64>,
    serial: Option<u32>,
}

impl<R: Read + Seek> Pages<R> {
    pub fn new(mut source: R) -> Option<Self> {
        let length = source.seek(SeekFrom::End(0)).ok()?;
        source.rewind().ok()?;
        Some(Self {
            source: BufReader::new(source),
            position: 0,
            length: Some(length),
            serial: None,
        })
    }

    pub fn live(source: R) -> Self {
        Self {
            source: BufReader::new(source),
            position: 0,
            length: None,
            serial: None,
        }
    }

    pub fn position(&self) -> u64 {
        self.position
    }

    /// Of the file.
    pub fn length(&self) -> u64 {
        self.length.unwrap_or(u64::MAX)
    }

    pub fn go_to(&mut self, position: u64) -> Option<()> {
        self.source.seek(SeekFrom::Start(position)).ok()?;
        self.position = position;
        Some(())
    }

    /// The next page, wherever the position is. `None` at the end of the stream.
    pub fn next(&mut self) -> Option<Page> {
        loop {
            self.find()?;
            let start = self.position;
            let Some((serial, first, page)) = self.read() else {
                // It only looked like a page, or it is damaged.
                if self.length.is_some() {
                    self.go_to(start + 1)?;
                }
                continue;
            };
            match self.serial {
                None => self.serial = Some(serial),
                Some(expected) if expected == serial => {}
                // Other streams start together. Later, it is another sound after this one.
                Some(_) if first && start > LARGEST => return None,
                Some(_) => continue,
            }
            return Some(page);
        }
    }

    /// The offset and the time of the next page that has one.
    pub fn next_timed(&mut self) -> Option<(u64, i64)> {
        loop {
            let page = self.next()?;
            let size = HEADER + page.lengths.len() + page.body.len();
            if let Some(granule) = page.granule {
                return Some((self.position - size as u64, granule));
            }
        }
    }

    /// `None` when the file ends with another stream.
    pub fn last_granule(&mut self) -> Option<i64> {
        self.go_to(self.length().saturating_sub(2 * LARGEST))?;
        let mut last = None;
        while let Some((_, granule)) = self.next_timed() {
            last = Some(granule);
        }
        last
    }

    /// Goes to what looks like a page, just after `MAGIC`. `position` is before.
    fn find(&mut self) -> Option<()> {
        let mut matched = 0;
        let mut byte = [0];
        while matched < MAGIC.len() {
            self.source.read_exact(&mut byte).ok()?;
            self.position += 1;
            matched = if byte[0] == MAGIC[matched] {
                matched + 1
            } else {
                usize::from(byte[0] == MAGIC[0])
            };
        }
        self.position -= MAGIC.len() as u64;
        Some(())
    }

    /// The stream of the page, whether it is its first one, and the page.
    fn read(&mut self) -> Option<(u32, bool, Page)> {
        let mut header = [0; HEADER];
        header[..MAGIC.len()].copy_from_slice(MAGIC);
        self.source.read_exact(&mut header[MAGIC.len()..]).ok()?;
        let mut lengths = vec![0; header[26].into()];
        self.source.read_exact(&mut lengths).ok()?;
        let mut body = vec![0; lengths.iter().map(|&l| usize::from(l)).sum()];
        self.source.read_exact(&mut body).ok()?;

        let number = |at: usize| u32::from_le_bytes(header[at..at + 4].try_into().unwrap());
        let (serial, expected) = (number(14), number(22));
        let granule = i64::from_le_bytes(header[6..14].try_into().unwrap());
        let flags = header[5];
        header[22..26].fill(0);
        let sum = [header.as_slice(), &lengths, &body]
            .into_iter()
            .fold(0, checksum);
        if sum != expected {
            return None;
        }
        self.position += (HEADER + lengths.len() + body.len()) as u64;
        let page = Page {
            continued: flags & 1 != 0,
            last: flags & 4 != 0,
            granule: (granule >= 0).then_some(granule),
            lengths,
            body,
        };
        Some((serial, flags & 2 != 0, page))
    }
}

const SUMS: [u32; 256] = {
    let mut sums = [0; 256];
    let mut i = 0;
    while i < 256 {
        let mut sum = (i as u32) << 24;
        let mut bit = 0;
        while bit < 8 {
            sum = (sum << 1) ^ (if sum >> 31 == 1 { 0x04c1_1db7 } else { 0 });
            bit += 1;
        }
        sums[i] = sum;
        i += 1;
    }
    sums
};

fn checksum(sum: u32, data: &[u8]) -> u32 {
    data.iter().fold(sum, |sum, &byte| {
        (sum << 8) ^ SUMS[usize::from((sum >> 24) as u8 ^ byte)]
    })
}

/// A page with short packets, for tests.
#[cfg(test)]
pub fn page(flags: u8, granule: i64, number: u32, packets: &[&[u8]]) -> Vec<u8> {
    let mut page = [MAGIC, &[0, flags]].concat();
    page.extend(granule.to_le_bytes());
    page.extend(1_u32.to_le_bytes());
    page.extend(number.to_le_bytes());
    page.extend([0; 4]);
    page.push(packets.len() as u8);
    page.extend(packets.iter().map(|packet| packet.len() as u8));
    page.extend(packets.concat());
    let sum = checksum(0, &page).to_le_bytes();
    page[22..26].copy_from_slice(&sum);
    page
}
