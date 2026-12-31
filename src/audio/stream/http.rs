//! Connects to servers, and again when they stop.

use std::io::{self, BufRead as _, BufReader, Read, Seek, SeekFrom, Write as _};
use std::net::{TcpStream, ToSocketAddrs as _};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};
use std::time::Duration;

use ureq::ResponseExt as _;
use ureq::http::{HeaderMap, HeaderName, HeaderValue, Uri};

use super::Shared;
use super::titles::{from_icy, text};

/// It says nothing about the user.
const USER_AGENT: &str = "power-llama";

/// To connect, and then without receiving anything.
const TIMEOUT: Duration = Duration::from_secs(15);

/// Seconds before each attempt to connect again.
const DELAYS: [u64; 7] = if cfg!(test) {
    [0; 7]
} else {
    [0, 1, 2, 5, 10, 20, 20]
};

/// The largest answer before the sound, in bytes.
const LARGEST_ANSWER: u64 = 64 << 10;

struct Answer {
    /// Where it comes from: servers may lead elsewhere.
    address: String,
    headers: HeaderMap,
    /// The server only sends what was asked for, and not the whole.
    partial: bool,
    body: Box<dyn Read + Send>,
}

impl Answer {
    fn header(&self, name: &str) -> Option<&str> {
        self.headers.get(name)?.to_str().ok().map(str::trim)
    }
}

pub struct Connection {
    address: String,
    cancelled: Arc<AtomicBool>,
    body: Box<dyn Read + Send>,
    /// To read before the body.
    front: Vec<u8>,
    /// A radio, which has no start nor end.
    live: bool,
    /// Of a file.
    length: Option<u64>,
    /// Bytes received of a file.
    at: u64,
    /// The body ended.
    ended: bool,
    lost: bool,
    /// To connect again, since something came.
    attempts: usize,
    pub kbps: Option<u32>,
    /// `Answer::address` of the first one.
    pub place: String,
    /// As the server says, in lower case.
    pub kind: String,
    /// Name of the radio.
    pub name: Option<String>,
    /// What plays from here on, once it was read. Empty when the radio does not know anymore.
    pub title: Option<String>,
    titles: Option<Titles>,
}

/// Where the server of a radio puts titles in the sound.
struct Titles {
    /// Bytes of sound between them.
    interval: usize,
    /// Bytes of sound before the next one.
    left: usize,
}

impl Titles {
    fn new(answer: &Answer) -> Option<Self> {
        let interval = answer.header("icy-metaint")?.parse().ok()?;
        (interval > 0).then_some(Self {
            interval,
            left: interval,
        })
    }
}

impl Connection {
    pub fn open(address: String, cancelled: Arc<AtomicBool>) -> Result<Self, String> {
        let answer = ask(&address, 0)?;
        let length = answer.header("content-length").and_then(|n| n.parse().ok());
        let radio = answer.headers.keys().any(|name| {
            let name = name.as_str();
            name.starts_with("icy-") || name.starts_with("ice-")
        });
        // Some servers write it twice: `128, 128`.
        let kbps = answer.header("icy-br").and_then(|text| {
            let number = text.split(',').next()?.trim();
            number.parse().ok().filter(|kbps| *kbps > 0)
        });
        let kind = answer.header("content-type").unwrap_or_default();
        let kind = kind.to_lowercase();
        let name = answer.headers.get("icy-name");
        let name = name.map(|name| text(name.as_bytes()));
        Ok(Self {
            name: name.filter(|name| !name.is_empty()),
            title: None,
            titles: Titles::new(&answer),
            place: answer.address.clone(),
            kind,
            address,
            cancelled,
            body: answer.body,
            front: Vec::new(),
            live: radio,
            length: length.filter(|_| !radio),
            at: 0,
            ended: false,
            lost: false,
            attempts: 0,
            kbps,
        })
    }

    /// As the server says.
    pub fn is_aac(&self) -> bool {
        ["audio/aac", "audio/x-aac"]
            .iter()
            .any(|kind| self.kind.starts_with(kind))
    }

    pub fn is_live(&self) -> bool {
        self.live
    }

    /// Nothing more will come.
    pub fn is_finished(&self) -> bool {
        self.lost || (!self.live && self.ended && self.front.is_empty())
    }

    pub fn is_lost(&self) -> bool {
        self.lost
    }

    /// The server of a radio stopped.
    pub fn is_cut(&self) -> bool {
        self.live && self.ended && self.front.is_empty()
    }

    /// Puts back what was just read.
    pub fn give_back(&mut self, data: &[u8]) {
        self.front.splice(..0, data.iter().copied());
    }

    /// Whether it worked, after some attempts.
    pub fn reconnect(&mut self) -> bool {
        while let Some(delay) = DELAYS.get(self.attempts) {
            self.attempts += 1;
            for _ in 0..delay * 10 {
                std::thread::sleep(Duration::from_millis(100));
                if self.cancelled.load(Relaxed) {
                    return false;
                }
            }
            if let Ok(answer) = ask(&self.address, self.at) {
                let missing = if answer.partial { 0 } else { self.at };
                self.titles = Titles::new(&answer);
                self.body = answer.body;
                self.ended = false;
                // Without it, this server starts the file again.
                let mut skipped = self.body.by_ref().take(missing);
                if io::copy(&mut skipped, &mut io::sink()).is_ok_and(|n| n == missing) {
                    return true;
                }
            }
        }
        self.ended = true;
        self.lost = true;
        false
    }

    /// Reads the sound, without the titles in it.
    fn receive(&mut self, buffer: &mut [u8]) -> io::Result<usize> {
        let Some(titles) = &mut self.titles else {
            return self.body.read(buffer);
        };
        if titles.left == 0 {
            titles.left = titles.interval;
            let mut length = [0];
            self.body.read_exact(&mut length)?;
            let mut data = vec![0; usize::from(length[0]) * 16];
            self.body.read_exact(&mut data)?;
            // Without a title, it is the same as before.
            self.title = from_icy(&data).or(self.title.take());
        }
        let room = buffer.len().min(titles.left);
        let count = self.body.read(&mut buffer[..room])?;
        titles.left -= count;
        Ok(count)
    }
}

impl Read for Connection {
    fn read(&mut self, buffer: &mut [u8]) -> io::Result<usize> {
        if !self.front.is_empty() {
            let count = buffer.len().min(self.front.len());
            buffer[..count].copy_from_slice(&self.front[..count]);
            self.front.drain(..count);
            return Ok(count);
        }
        if buffer.is_empty() {
            return Ok(0);
        }
        while !self.ended && !self.cancelled.load(Relaxed) {
            let result = self.receive(buffer);
            if let Ok(count @ 1..) = result {
                self.attempts = 0;
                self.at += if self.live { 0 } else { count as u64 };
                return Ok(count);
            }
            self.ended = true;
            // A radio may start with something else when it comes back: its decoder must end first.
            let whole = match self.length {
                Some(length) => self.at >= length,
                None => result.is_ok(),
            };
            if self.live || whole || !self.reconnect() {
                break;
            }
        }
        Ok(0)
    }
}

/// `from`: the first byte wanted.
fn ask(address: &str, from: u64) -> Result<Answer, String> {
    let agent: ureq::Agent = ureq::Agent::config_builder()
        .timeout_connect(Some(TIMEOUT))
        .timeout_recv_response(Some(TIMEOUT))
        .timeout_per_read(Some(TIMEOUT))
        .build()
        .into();
    let mut request = agent
        .get(address)
        .header("User-Agent", USER_AGENT)
        .header("Icy-MetaData", "1");
    if from > 0 {
        request = request.header("Range", format!("bytes={from}-"));
    }
    match request.call() {
        Ok(response) => {
            let partial = response.status().as_u16() == 206;
            let address = response.get_uri().to_string();
            let (parts, body) = response.into_parts();
            Ok(Answer {
                address,
                headers: parts.headers,
                partial,
                body: Box::new(body.into_reader()),
            })
        }
        // What old SHOUTcast servers answer is not quite HTTP.
        Err(ureq::Error::Protocol(e)) => ask_old(address).ok_or_else(|| e.to_string()),
        Err(e) => Err(e.to_string()),
    }
}

/// An answer that starts with `ICY 200 OK`.
fn ask_old(text: &str) -> Option<Answer> {
    let address: Uri = text.parse().ok()?;
    if address.scheme_str() != Some("http") {
        return None;
    }
    let (host, port) = (address.host()?, address.port_u16().unwrap_or(80));
    let path = address.path_and_query().map_or("/", |path| path.as_str());
    let places = (host.trim_matches(['[', ']']), port)
        .to_socket_addrs()
        .ok()?;
    let mut socket = places
        .into_iter()
        .find_map(|place| TcpStream::connect_timeout(&place, TIMEOUT).ok())?;
    socket.set_read_timeout(Some(TIMEOUT)).ok()?;
    let request = format!(
        "GET {path} HTTP/1.0\r\nHost: {host}:{port}\r\nUser-Agent: {USER_AGENT}\r\n\
         Icy-MetaData: 1\r\n\r\n"
    );
    socket.write_all(request.as_bytes()).ok()?;

    let mut body = BufReader::new(socket);
    let mut start = body.by_ref().take(LARGEST_ANSWER);
    let mut line = || {
        let mut line = Vec::new();
        start.read_until(b'\n', &mut line).ok()?;
        line.ends_with(b"\n").then(|| line.trim_ascii().to_vec())
    };
    if !line()?.starts_with(b"ICY 200") {
        return None;
    }
    // It is a radio, whatever comes next.
    let mut headers = HeaderMap::new();
    headers.insert("icy-old", HeaderValue::from_static("1"));
    loop {
        let line = line()?;
        if line.is_empty() {
            break;
        }
        let Some(colon) = line.iter().position(|&byte| byte == b':') else {
            continue;
        };
        let (name, value) = (&line[..colon], line[colon + 1..].trim_ascii());
        if let (Ok(name), Ok(value)) =
            (HeaderName::from_bytes(name), HeaderValue::from_bytes(value))
        {
            headers.insert(name, value);
        }
    }
    Some(Answer {
        address: text.to_owned(),
        headers,
        partial: false,
        body: Box::new(body),
    })
}

/// For the decoders, which demand `Seek` even when they do not use it.
pub struct Reader(pub Shared);

impl Read for Reader {
    fn read(&mut self, buffer: &mut [u8]) -> io::Result<usize> {
        self.0.lock().read(buffer)
    }
}

impl Seek for Reader {
    fn seek(&mut self, _: SeekFrom) -> io::Result<u64> {
        Err(io::ErrorKind::Unsupported.into())
    }
}
