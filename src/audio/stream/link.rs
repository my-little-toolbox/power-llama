//! Ogg radios start a new sound at each title, on the same connection: a link of a chain. Each one needs
//! its own decoder.

use std::io::{self, Read, Seek, SeekFrom};

use super::Shared;
use super::titles::from_comments;

const MAGIC: &[u8; 4] = b"OggS";
const HEADER: usize = 27;

/// The flag of the first page of a sound.
const FIRST: u8 = 2;

/// Reads a sound, and ends where the next one starts.
pub struct Link {
    connection: Shared,
    page: Vec<u8>,
    at: usize,
    /// The first pages were read.
    started: bool,
    ended: bool,
}

impl Link {
    /// `None` when no page comes.
    pub fn open(connection: Shared) -> Option<Self> {
        let mut link = Self {
            connection,
            page: Vec::new(),
            at: 0,
            started: false,
            ended: false,
        };
        link.load().then_some(link)
    }

    /// The page, without its header.
    pub fn content(&self) -> &[u8] {
        let segments = self.page.get(HEADER - 1).copied().unwrap_or(0);
        let start = HEADER + usize::from(segments);
        self.page.get(start..).unwrap_or_default()
    }

    /// Whether there is another page.
    fn load(&mut self) -> bool {
        self.at = 0;
        let page = read_page(&mut *self.connection.lock());
        self.page = page.unwrap_or_default();
        // Pictures and sounds that play together all have their first page at the start.
        let first = self.page.get(5).is_some_and(|flags| flags & FIRST != 0);
        if first && self.started {
            self.connection.lock().give_back(&self.page);
            self.page.clear();
        }
        // The comments come right after the first pages.
        if !first
            && !self.started
            && let Some(title) = from_comments(self.content())
        {
            self.connection.lock().title = Some(title);
        }
        self.started |= !first;
        self.ended = self.page.is_empty();
        !self.ended
    }
}

/// The next whole page.
fn read_page(source: &mut impl Read) -> Option<Vec<u8>> {
    let mut page = vec![0; MAGIC.len()];
    source.read_exact(&mut page).ok()?;
    while page != MAGIC {
        page.remove(0);
        page.push(0);
        source.read_exact(&mut page[MAGIC.len() - 1..]).ok()?;
    }
    let mut read = |count: usize| {
        let start = page.len();
        page.resize(start + count, 0);
        source.read_exact(&mut page[start..]).ok()?;
        Some(page[start..].iter().map(|&byte| usize::from(byte)).sum())
    };
    read(HEADER - MAGIC.len() - 1)?;
    let segments = read(1)?;
    let length = read(segments)?;
    read(length)?;
    Some(page)
}

impl Read for Link {
    fn read(&mut self, buffer: &mut [u8]) -> io::Result<usize> {
        if self.at >= self.page.len() && (self.ended || !self.load()) {
            return Ok(0);
        }
        let count = buffer.len().min(self.page.len() - self.at);
        buffer[..count].copy_from_slice(&self.page[self.at..self.at + count]);
        self.at += count;
        Ok(count)
    }
}

impl Seek for Link {
    fn seek(&mut self, _: SeekFrom) -> io::Result<u64> {
        Err(io::ErrorKind::Unsupported.into())
    }
}
