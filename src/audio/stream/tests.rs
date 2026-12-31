use std::io::{BufRead as _, BufReader, Write as _};
use std::net::TcpListener;
use std::sync::mpsc::channel;
use std::time::Instant;

use super::*;

const MP3: &[u8] = include_bytes!("../../../tests/fixtures/sine.mp3");
const AAC: &[u8] = include_bytes!("../../../tests/fixtures/sine.aac");
const VORBIS: &[u8] = include_bytes!("../../../tests/fixtures/sine.ogg");
const OPUS: &[u8] = include_bytes!("../../../tests/fixtures/sine.opus");

/// A server that gives `answers` one after the other, then no longer exists. Its address, and what it
/// was asked.
fn serve(answers: Vec<Vec<u8>>) -> (String, Receiver<String>) {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let address = format!("http://{}/sound", listener.local_addr().unwrap());
    let (sender, requests) = channel();
    std::thread::spawn(move || {
        for answer in answers {
            let (mut socket, _) = listener.accept().unwrap();
            let lines = BufReader::new(socket.try_clone().unwrap()).lines();
            let lines = lines.map_while(Result::ok).take_while(|l| !l.is_empty());
            let _ = sender.send(lines.collect::<Vec<_>>().join("\n").to_lowercase());
            let _ = socket.write_all(&answer);
        }
    });
    (address, requests)
}

fn answer(status: &str, headers: &[&str], body: &[u8]) -> Vec<u8> {
    let headers: String = headers.iter().map(|line| format!("{line}\r\n")).collect();
    let start = format!("{status}\r\nConnection: close\r\n{headers}\r\n");
    [start.as_bytes(), body].concat()
}

fn radio(body: &[u8]) -> Vec<u8> {
    answer("HTTP/1.0 200 OK", &["icy-br: 128"], body)
}

fn open(address: &str, cancel: &Cancel) -> Result<Opened, String> {
    let (sender, opened) = channel();
    super::open(address.to_owned(), cancel, move |result| {
        let _ = sender.send(result);
    });
    let found = opened.recv_timeout(Duration::from_secs(20)).unwrap();
    found.map(|found| match found {
        Found::Sound(opened) => opened,
        Found::Playlist(items) => panic!("a playlist: {items:?}"),
    })
}

fn open_list(address: &str) -> Result<Vec<Item>, String> {
    let (sender, opened) = channel();
    let cancel = Cancel::default();
    super::open(address.to_owned(), &cancel, move |result| {
        let _ = sender.send(result);
    });
    let found = opened.recv_timeout(Duration::from_secs(20)).unwrap();
    found.map(|found| match found {
        Found::Sound(_) => panic!("a sound"),
        Found::Playlist(items) => items,
    })
}

/// Seconds of sound, once the silences are removed, and whether the stream was lost.
fn play(address: &str) -> (f32, bool) {
    let cancel = Cancel::default();
    let mut opened = open(address, &cancel).unwrap();
    let start = Instant::now();
    let mut seconds = 0.0;
    while let Some(sample) = opened.stream.next() {
        assert!(start.elapsed() < Duration::from_secs(20), "it never ends");
        // A sine wave is hardly ever at zero.
        if sample != 0.0 {
            let format = (opened.stream.channels(), opened.stream.sample_rate());
            seconds += 1.0 / f32::from(format.0.get()) / format.1.get() as f32;
        } else {
            std::thread::sleep(Duration::from_micros(5));
        }
    }
    (seconds, opened.status.is_lost())
}

#[track_caller]
fn assert_seconds(played: f32, expected: f32) {
    assert!((played - expected).abs() < 0.2, "{played} s");
}

#[test]
fn knows_addresses() {
    for address in ["http://a/b.mp3", "HTTPS://radio.example:8000/"] {
        assert!(is_address(Path::new(address)), "{address}");
    }
    for path in [
        "http://",
        "/music/http:/a.mp3",
        "a.mp3",
        "ftp://a/b.mp3",
        "é",
    ] {
        assert!(!is_address(Path::new(path)), "{path}");
    }
    assert_eq!(without_password("http://me:p@ss@a/b@c"), "http://a/b@c");
    assert_eq!(without_password("http://a/b@c"), "http://a/b@c");
}

#[test]
fn plays_files() {
    for file in [MP3, AAC, VORBIS, OPUS] {
        let length = format!("Content-Length: {}", file.len());
        let (address, _) = serve(vec![answer("HTTP/1.1 200 OK", &[&length], file)]);
        let (seconds, lost) = play(&address);
        assert_seconds(seconds, 1.0);
        assert!(!lost);
    }
}

#[test]
fn plays_formats_of_plugins() {
    let _ = crate::audio::decoders::tests::install("decoder-stream");
    for before in [0, 100] {
        let file = crate::audio::decoders::tests::ogg_file(before);
        let length = format!("Content-Length: {}", file.len());
        let (address, _) = serve(vec![answer("HTTP/1.1 200 OK", &[&length], &file)]);
        let (seconds, lost) = play(&address);
        assert_seconds(seconds, 1.0);
        assert!(!lost);
    }
}

#[test]
fn goes_on_with_a_file_that_was_cut() {
    let half = MP3.len() / 2;
    let length = format!("Content-Length: {}", MP3.len());
    let cut = answer("HTTP/1.1 200 OK", &[&length], &MP3[..half]);
    let left = format!("Content-Length: {}", MP3.len() - half);
    let rest = answer("HTTP/1.1 206 Partial Content", &[&left], &MP3[half..]);
    let whole = answer("HTTP/1.1 200 OK", &[&length], MP3);
    for second in [rest, whole] {
        let (address, requests) = serve(vec![cut.clone(), second]);
        let (seconds, lost) = play(&address);
        assert_seconds(seconds, 1.0);
        assert!(!lost);
        assert!(!requests.recv().unwrap().contains("range:"));
        let asked = requests.recv().unwrap();
        assert!(asked.contains(&format!("range: bytes={half}-")), "{asked}");
    }
}

#[test]
fn gives_up_when_nothing_more_comes() {
    let length = format!("Content-Length: {}", MP3.len());
    let cut = answer("HTTP/1.1 200 OK", &[&length], &MP3[..MP3.len() / 2]);
    let empty = answer("HTTP/1.1 206 Partial Content", &["Content-Length: 0"], b"");
    let mut answers = vec![empty; 50];
    answers.insert(0, cut);
    let (address, requests) = serve(answers);
    let (_, lost) = play(&address);
    assert!(lost);
    let asked = requests.try_iter().count();
    assert!(asked <= 8, "asked {asked} times");
}

#[test]
fn connects_to_radios_again() {
    for (name, sound) in [
        ("mp3", MP3),
        ("aac", AAC),
        ("vorbis", VORBIS),
        ("opus", OPUS),
    ] {
        // The second one stops in the middle, where Vorbis has a single page, which is then lost.
        let answers = vec![radio(sound), radio(&sound[..sound.len() / 2]), radio(sound)];
        let (address, _) = serve(answers);
        let (seconds, lost) = play(&address);
        assert!((1.9..2.9).contains(&seconds), "{name}: {seconds} s");
        assert!(lost);
    }
}

#[test]
fn plays_chained_sounds() {
    let body = [VORBIS, VORBIS, OPUS, VORBIS].concat();
    let (address, _) = serve(vec![radio(&body)]);
    assert_seconds(play(&address).0, 4.0);
}

/// Radios use all the headers that raw AAC may have, and start anywhere.
#[test]
fn plays_every_kind_of_aac() {
    let frames = |change: &dyn Fn(&mut Vec<u8>)| {
        let (mut left, mut changed) = (AAC, Vec::new());
        while !left.is_empty() {
            let length = usize::from(left[3] & 3) << 11
                | usize::from(left[4]) << 3
                | usize::from(left[5]) >> 5;
            let mut frame = left[..length].to_vec();
            change(&mut frame);
            changed.extend(frame);
            left = &left[length..];
        }
        changed
    };
    let old = frames(&|frame| frame[1] = 0xf9);
    let checked = frames(&|frame| {
        frame[1] = 0xf0;
        frame.splice(7..7, [0xff, 0xf1]);
        let length = frame.len();
        frame[3] = frame[3] & !3 | (length >> 11) as u8;
        frame[4] = (length >> 3) as u8;
        frame[5] = frame[5] & 0x1f | (length << 5) as u8;
    });
    for sound in [&old[..], &checked, &old[50..], &checked[50..]] {
        let headers = ["icy-br: 64", "Content-Type: audio/aacp"];
        let (address, _) = serve(vec![answer("HTTP/1.0 200 OK", &headers, sound)]);
        assert_seconds(play(&address).0, 1.0);
    }
}

#[test]
fn understands_old_servers() {
    let old = answer("ICY 200 OK", &["icy-br:96", "icy-name:Été"], MP3);
    // It is asked a second time, in its own way.
    let (address, _) = serve(vec![old.clone(), old]);
    let opened = open(&address, &Cancel::default()).unwrap();
    assert_eq!(opened.about.kbps, Some(96));
    assert_eq!((opened.about.hertz, opened.about.channels), (44100, 2));
}

#[test]
fn tells_titles_when_they_are_heard() {
    // 16 bytes for each unit of the length.
    let title = |text: &str| {
        let mut data = format!("StreamTitle='{text}';").into_bytes();
        data.resize(data.len().next_multiple_of(16), 0);
        [vec![(data.len() / 16) as u8], data].concat()
    };
    let sound = MP3.repeat(4);
    let interval = sound.len().div_ceil(4);
    let mut parts = sound.chunks(interval);
    let mut next = || parts.next().unwrap().to_vec();
    let body = [
        next(),
        title("A - B"),
        next(),
        vec![0],
        next(),
        title("C"),
        next(),
    ];
    let interval = format!("icy-metaint: {interval}");
    let headers = [&interval, "icy-name: Radio"];
    let (address, requests) = serve(vec![answer("HTTP/1.0 200 OK", &headers, &body.concat())]);
    let cancel = Cancel::default();
    let mut opened = open(&address, &cancel).unwrap();
    assert!(requests.recv().unwrap().contains("icy-metadata: 1"));
    assert_eq!(opened.about.name.as_deref(), Some("Radio"));
    // Nothing is heard yet.
    assert!(opened.titles.try_recv().is_err());
    let start = Instant::now();
    while opened.stream.next().is_some() {
        assert!(start.elapsed() < Duration::from_secs(20));
    }
    // No byte of the titles was taken for sound.
    let seconds = opened.status.position.load(Relaxed) as f32 / 1000.0;
    assert!((3.8..4.2).contains(&seconds), "{seconds} s");
    drop(opened.stream);
    assert_eq!(opened.titles.iter().collect::<Vec<_>>(), ["A - B", "C"]);
}

#[test]
fn opens_playlists() {
    let list = |body: &str| {
        let length = format!("Content-Length: {}", body.len());
        let headers = [&length, "Content-Type: audio/x-mpegurl"];
        let (address, _) = serve(vec![answer("HTTP/1.1 200 OK", &headers, body.as_bytes())]);
        (open_list(&address), address)
    };
    let (items, _) =
        list("[playlist]\nFile1=http://a/b\nTitle1=A\nLength1=-1\nFile2=/etc/passwd\n");
    let items = items.unwrap();
    assert_eq!(items[0].path, Path::new("http://a/b"));
    assert_eq!(items[0].title.as_deref(), Some("A"));
    assert!(is_address(&items[1].path));
    let (items, address) = list("#EXTM3U\nlive.mp3\nfile:///a.mp3\n");
    let items = items.unwrap();
    assert_eq!(items.len(), 1);
    let expected = address.replace("/sound", "/live.mp3");
    assert_eq!(items[0].path, Path::new(&expected));
    assert_eq!(list("#EXTM3U\n").0.unwrap_err(), EMPTY);
    let hls = "#EXTM3U\n#EXT-X-TARGETDURATION:6\n1.ts\n";
    assert_eq!(list(hls).0.unwrap_err(), HLS);
}

#[test]
fn tells_what_fails() {
    let missing = answer("HTTP/1.1 404 Not Found", &["Content-Length: 0"], b"");
    let (address, _) = serve(vec![missing]);
    let error = open(&address, &Cancel::default()).err().unwrap();
    assert!(error.contains("404"), "{error}");
    let page = answer("HTTP/1.1 200 OK", &["Content-Length: 13"], b"<html></html>");
    let (address, _) = serve(vec![page]);
    assert!(open(&address, &Cancel::default()).is_err());
    let (address, _) = serve(Vec::new());
    assert!(open(&address, &Cancel::default()).is_err());
}

#[test]
fn stops_with_its_reader() {
    let (address, _) = serve(vec![radio(&MP3.repeat(30))]);
    let cancel = Cancel::default();
    let opened = open(&address, &cancel).unwrap();
    let status = opened.status.clone();
    drop(opened);
    drop(cancel);
    let start = Instant::now();
    while !status.ended.load(Relaxed) {
        assert!(start.elapsed() < Duration::from_secs(5));
        std::thread::sleep(Duration::from_millis(10));
    }
}

/// What reads a stream may ask again after its end.
#[test]
fn stays_at_its_end() {
    let length = format!("Content-Length: {}", MP3.len());
    let (address, _) = serve(vec![answer("HTTP/1.1 200 OK", &[&length], MP3)]);
    let cancel = Cancel::default();
    let mut opened = open(&address, &cancel).unwrap();
    let start = Instant::now();
    while opened.stream.next().is_some() {
        assert!(start.elapsed() < Duration::from_secs(20), "it never ends");
    }
    assert_eq!(opened.stream.current_span_len(), Some(0));
    assert_eq!(opened.stream.next(), None);
}
