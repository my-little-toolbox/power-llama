//! Formats that plugins play. Their code is given the bytes of a file, and answers with samples: see
//! `plugins::machine`. What it says is never trusted.

use std::path::Path;
use std::sync::{Arc, OnceLock, PoisonError, RwLock};
use std::time::Duration;
use std::{fs, io};

use rodio::{ChannelCount, Sample, SampleRate};
use serde::Deserialize;

use super::bank;
use super::replay::{Performer, Replay};
use crate::plugins::machine::{Code, Machine};
use crate::plugins::package::Plugin;
use crate::plugins::{Files, start_of};

/// Larger files are something else: `.mod` is also the extension of videos.
const LARGEST: u64 = 128 << 20;
/// The time that a plugin has for a whole file, or for a sound bank.
const LONG: Duration = Duration::from_secs(10);
/// For a block of sound.
const SHORT: Duration = Duration::from_secs(2);
const MOST_CHANNELS: u16 = 8;

/// A plugin in use. Its code is read when it first serves.
struct Decoder {
    plugin: Arc<Plugin>,
    code: OnceLock<Result<Code, String>>,
}

#[derive(Default)]
struct Known {
    used: Vec<Arc<Decoder>>,
    /// Extensions of what they play.
    extensions: Vec<String>,
    /// Those of the plugins that could be installed.
    offered: Vec<String>,
}

static KNOWN: RwLock<Known> = RwLock::new(Known {
    used: Vec::new(),
    extensions: Vec::new(),
    offered: Vec::new(),
});

/// The plugins of formats that play from now on. `offered`: what others could play, for their files to be
/// in the playlist. What plays goes on.
pub fn change(plugins: Vec<Arc<Plugin>>, offered: Vec<String>) {
    let mut known = KNOWN.write().unwrap_or_else(PoisonError::into_inner);
    let extensions = Files::of(plugins.iter().map(|plugin| &plugin.description)).extensions;
    let used = plugins.into_iter().map(|plugin| {
        let same = known.used.iter().find(|used| used.plugin == plugin);
        same.cloned().unwrap_or_else(|| {
            Arc::new(Decoder {
                plugin,
                code: OnceLock::new(),
            })
        })
    });
    let used = used.collect();
    *known = Known {
        used,
        extensions,
        offered,
    };
}

/// Of what the plugins play, then could play.
pub fn extensions() -> Vec<String> {
    let known = KNOWN.read().unwrap_or_else(PoisonError::into_inner);
    [&known.extensions[..], &known.offered[..]].concat()
}

/// `extension`: in lower case.
pub fn may_play(extension: &str) -> bool {
    let known = KNOWN.read().unwrap_or_else(PoisonError::into_inner);
    let mut all = known.extensions.iter().chain(&known.offered);
    all.any(|other| other == extension)
}

fn find(is_wanted: impl Fn(&Decoder) -> bool) -> Option<Arc<Decoder>> {
    let known = KNOWN.read().unwrap_or_else(PoisonError::into_inner);
    known.used.iter().find(|used| is_wanted(used)).cloned()
}

/// Whether one of them plays with a sound bank.
pub fn use_a_bank() -> bool {
    find(Decoder::uses_a_bank).is_some()
}

pub fn plays_with_a_bank(path: &Path) -> bool {
    find(|used| used.plugin.description.has_extension(path) && used.uses_a_bank()).is_some()
}

/// What a plugin says of a file.
#[derive(Debug, Default, Clone, PartialEq, Deserialize)]
#[serde(default)]
pub struct About {
    pub rate: u32,
    pub channels: u16,
    /// Until the end, if it is known.
    pub frames: Option<u64>,
    pub title: String,
    pub samples: Vec<String>,
    pub instruments: Vec<String>,
    needs_bank: bool,
}

impl About {
    pub fn duration(&self) -> Option<Duration> {
        let rate = SampleRate::new(self.rate)?;
        let seconds = self.frames? as f64 / f64::from(rate.get());
        Duration::try_from_secs_f64(seconds).ok()
    }
}

/// The answers of a plugin may be an error.
#[derive(Deserialize)]
struct Failure {
    error: String,
}

fn answer<T: for<'a> Deserialize<'a>>(machine: &mut Machine, answer: u64) -> Result<T, String> {
    let bytes = machine.read(answer)?;
    if let Ok(failure) = serde_json::from_slice::<Failure>(bytes) {
        return Err(failure.error);
    }
    serde_json::from_slice(bytes).map_err(|_| damaged())
}

fn damaged() -> String {
    "the file is damaged".to_owned()
}

fn format(rate: u32, channels: u16) -> Result<(ChannelCount, SampleRate), String> {
    let channels = ChannelCount::new(channels).filter(|count| count.get() <= MOST_CHANNELS);
    let rate = SampleRate::new(rate).filter(|rate| rate.get() <= 768_000);
    channels.zip(rate).ok_or_else(damaged)
}

/// Adds the samples that a plugin answered.
fn listen(machine: &mut Machine, answer: u64, block: &mut Vec<Sample>) -> Result<(), String> {
    let (samples, _) = machine.read(answer)?.as_chunks();
    let samples = samples.iter().map(|bytes| f32::from_le_bytes(*bytes));
    // One that is not a number would stay in the equalizer.
    block.extend(samples.map(|sample| if sample.is_finite() { sample } else { 0.0 }));
    Ok(())
}

impl Decoder {
    fn code(&self) -> Result<&Code, String> {
        let code = self.code.get_or_init(|| self.plugin.code());
        code.as_ref().map_err(Clone::clone)
    }

    fn has(&self, function: &str) -> bool {
        self.code().is_ok_and(|code| code.has(function))
    }

    fn uses_a_bank(&self) -> bool {
        self.has("power_bank")
    }

    fn open(&self, data: &[u8]) -> Result<(Machine, About), String> {
        let mut machine = self.code()?.start()?;
        let place = machine.give(data)?;
        let text = machine.call("power_open", place, LONG);
        let about = answer(&mut machine, text.map_err(|_| damaged())?)?;
        Ok((machine, about))
    }

    fn play(&self, data: &[u8]) -> Result<Replay, String> {
        let (mut machine, about) = self.open(data)?;
        let (channels, rate) = format(about.rate, about.channels)?;
        if about.needs_bank {
            machine = self.with_bank(machine, data)?;
        }
        Replay::new(Played { machine }, channels, rate, about.frames)
    }

    /// Gives the best sound bank that the plugin reads.
    fn with_bank(&self, machine: Machine, data: &[u8]) -> Result<Machine, String> {
        let give = |mut machine: Machine, path: &Path| {
            let bank = bank::read(path)?;
            let place = machine.give(&bank)?;
            let text = machine.call("power_bank", place, LONG);
            let text = text.map_err(|_| "the sound bank is damaged")?;
            answer::<serde_json::Value>(&mut machine, text).map(|_| machine)
        };
        let (paths, is_chosen) = bank::candidates();
        let mut machine = Some(machine);
        for path in paths {
            // A plugin that failed cannot be called again.
            let ready = match machine.take() {
                Some(machine) => machine,
                None => self.open(data)?.0,
            };
            match give(ready, &path) {
                Ok(machine) => return Ok(machine),
                Err(error) if is_chosen => {
                    let name = path.file_name().unwrap_or(path.as_os_str());
                    return Err(format!("{}: {error}", name.display()));
                }
                Err(_) => {}
            }
        }
        Err(bank::NONE.to_owned())
    }
}

/// The plugin for a file, and its bytes. The first ones tell, and else its name.
fn of_file(path: &Path) -> Option<(Arc<Decoder>, io::Result<Vec<u8>>)> {
    let start = start_of(path);
    // The program reads their packets, which `packets` decodes.
    if start.starts_with(b"OggS") {
        return None;
    }
    let decoder = find(|used| used.plugin.description.recognizes(&start))
        .or_else(|| find(|used| used.plugin.description.has_extension(path)))
        .filter(|decoder| decoder.has("power_open"))?;
    if path.metadata().ok()?.len() > LARGEST {
        return None;
    }
    Some((decoder, fs::read(path)))
}

/// Plays a file. `None`: it is not for a plugin.
pub fn open(path: &Path) -> Option<Result<Replay, String>> {
    let (decoder, data) = of_file(path)?;
    let data = data.map_err(|error| error.to_string());
    Some(data.and_then(|data| decoder.play(&data)))
}

/// What a file says. `None`: it is not for a plugin.
pub fn about(path: &Path) -> Option<Result<About, String>> {
    let (decoder, data) = of_file(path)?;
    let data = data.map_err(|error| error.to_string());
    Some(data.and_then(|data| Ok(decoder.open(&data)?.1)))
}

/// A file that plays.
struct Played {
    machine: Machine,
}

impl Performer for Played {
    fn render(&mut self, block: &mut Vec<Sample>) {
        // Nothing after an error: it ends there.
        if let Ok(samples) = self.machine.call("power_render", (), SHORT) {
            let _ = listen(&mut self.machine, samples, block);
        }
    }

    fn seek(&mut self, now: &dyn Fn() -> Option<u64>) -> Option<u64> {
        let mut last = None;
        loop {
            let there: u64 = self.machine.call("power_seek", now()?, SHORT).ok()?;
            if there >= now()? {
                return Some(there);
            }
            if last.replace(there) == Some(there) {
                return None;
            }
        }
    }
}

/// Before the first packet of an Ogg file: signatures are places in a file.
const PAGE: &[u8; 28] = b"OggS\0\0\0\0\0\0\0\0\0\0\0\0\0\0\0\0\0\0\0\0\0\0\0\0";

fn of_packets(header: &[u8]) -> Option<Arc<Decoder>> {
    let start = [PAGE, header].concat();
    find(|used| used.plugin.description.recognizes(&start))
        .filter(|decoder| decoder.has("power_packets"))
}

pub fn knows_packets(header: &[u8]) -> bool {
    of_packets(header).is_some()
}

/// What a plugin says of the packets of an Ogg file.
#[derive(Deserialize)]
struct Stream {
    rate: u32,
    channels: u16,
    headers: usize,
    packet: u32,
}

/// Decodes the packets of an Ogg file.
pub struct Packets {
    code: Code,
    header: Vec<u8>,
    /// None after too many errors.
    machine: Option<Machine>,
    failures: u32,
    pub channels: ChannelCount,
    pub rate: SampleRate,
    /// Packets between the first one and the sound.
    pub headers: usize,
    /// Frames in each packet.
    pub frames: u32,
}

/// From the first packet. `None`: no plugin knows it.
pub fn packets(header: &[u8]) -> Option<Result<Packets, String>> {
    let decoder = of_packets(header)?;
    Some(decoder.code().cloned().and_then(|code| {
        let (machine, stream) = begin(&code, header)?;
        let (channels, rate) = format(stream.rate, stream.channels)?;
        Ok(Packets {
            code,
            header: header.to_owned(),
            machine: Some(machine),
            failures: 0,
            channels,
            rate,
            headers: stream.headers.min(32),
            // More than a second is not a packet.
            frames: stream.packet.min(rate.get()),
        })
    }))
}

fn begin(code: &Code, header: &[u8]) -> Result<(Machine, Stream), String> {
    let mut machine = code.start()?;
    let place = machine.give(header)?;
    let text = machine.call("power_packets", place, LONG);
    let stream = answer(&mut machine, text.map_err(|_| damaged())?)?;
    Ok((machine, stream))
}

impl Packets {
    /// Forgets the packets before.
    pub fn reset(&mut self) {
        self.machine = begin(&self.code, &self.header)
            .ok()
            .map(|(machine, _)| machine);
    }

    /// Adds nothing when the packet is damaged.
    pub fn decode(&mut self, packet: &[u8], block: &mut Vec<Sample>) {
        let Some(machine) = &mut self.machine else {
            return;
        };
        let place = machine.give(packet);
        let samples = place.and_then(|place| machine.call("power_decode", place, SHORT));
        let length = block.len();
        if samples
            .and_then(|samples| listen(machine, samples, block))
            .is_err()
        {
            block.truncate(length);
            self.failures += 1;
            self.machine = None;
            if self.failures < 4 {
                self.reset();
            }
        }
    }
}

#[cfg(test)]
pub(super) mod tests {
    use super::*;
    use crate::audio::ogg::page;
    use crate::plugins::tests::{folder, plugin_with};
    use rodio::Source as _;
    use serde_json::json;
    use std::path::PathBuf;

    /// Plays 100 blocks of 0.25, and says that it is a little shorter. Its packets have two frames.
    const CODE: &str = r#"(module
        (memory (export "memory") 2)
        (global $time (mut i64) (i64.const 0))
        (data (i32.const 1024) "{\"rate\":48000,\"channels\":2,\"frames\":102000,\"title\":\"Steps\",\"needs_bank\":false}")
        (data (i32.const 1280) "{\"error\":\"no llama\"}")
        (data (i32.const 1536) "{\"rate\":16000,\"channels\":1,\"headers\":1,\"packet\":2}")
        (func (export "power_alloc") (param i32) (result i32) (i32.const 65536))
        (func (export "power_open") (param i32 i32) (result i64)
            (if (i32.eq (i32.load8_u offset=8 (local.get 0)) (i32.const 88))
                (then (return (i64.const 0x50000000014))))
            (if (i32.eq (i32.load8_u offset=8 (local.get 0)) (i32.const 89)) (then unreachable))
            (i64.const 0x4000000004e))
        (func (export "power_render") (result i64)
            (local $at i32)
            (if (i64.ge_u (global.get $time) (i64.const 102400)) (then (return (i64.const 0))))
            (loop $next
                (f32.store offset=8192 (local.get $at) (f32.const 0.25))
                (local.set $at (i32.add (local.get $at) (i32.const 4)))
                (br_if $next (i32.lt_u (local.get $at) (i32.const 8192))))
            (f32.store offset=8192 (i32.const 0) (f32.const nan))
            (global.set $time (i64.add (global.get $time) (i64.const 1024)))
            (i64.const 0x200000002000))
        (func (export "power_seek") (param i64) (result i64)
            (global.set $time (local.get 0))
            (local.get 0))
        (func (export "power_packets") (param i32 i32) (result i64) (i64.const 0x60000000032))
        (func (export "power_decode") (param i32 i32) (result i64)
            (if (i32.eqz (local.get 1)) (then unreachable))
            (f32.store (i32.const 0) (f32.const 0.5))
            (f32.store (i32.const 4) (f32.const -0.5))
            (i64.const 8)))"#;

    /// The plugin of these tests. The other tests keep those of the program: nothing else has its files.
    pub fn install(name: &str) -> PathBuf {
        static ONCE: OnceLock<()> = OnceLock::new();
        ONCE.get_or_init(|| {
            let folder = folder("decoders");
            let description = json!({
                "id": "tests", "kind": "formats", "name": "Tests", "description": "Tests",
                "version": "1.0.0", "interface": 2, "license": "MIT",
                "formats": [
                    { "name": "Test", "extensions": ["llamatest"],
                      "signatures": [{ "at": 0, "bytes": "54455354" }] },
                    { "name": "Packets", "extensions": ["llamaogg"],
                      "signatures": [{ "at": 28, "bytes": "4c4c414d41" }] },
                ],
            });
            let path = folder.join("tests.llama");
            fs::write(&path, plugin_with(&description, CODE.as_bytes())).unwrap();
            change(
                vec![Arc::new(Plugin::open(&path).unwrap())],
                vec!["later".to_owned()],
            );
        });
        folder(name)
    }

    #[test]
    fn plays_and_describes_files() {
        let folder = install("decoder-files");
        let path = folder.join("a.bin");
        fs::write(&path, b"TEST    good").unwrap();
        let about = about(&path).unwrap().unwrap();
        assert_eq!(about.title, "Steps");
        assert_eq!(about.duration().unwrap().as_millis(), 2125);
        let mut sound = open(&path).unwrap().unwrap();
        assert_eq!(sound.total_duration(), about.duration());
        // What is not a number is silent.
        assert_eq!((sound.next(), sound.next()), (Some(0.0), Some(0.25)));
        assert_eq!(sound.by_ref().count(), 2 * 102_000 - 2);
        sound.try_seek(Duration::from_secs(1)).unwrap();
        assert_eq!(sound.count(), 2 * (102_000 - 48_000));

        for (data, error) in [
            ("TEST    X", "no llama"),
            ("TEST    Y", "the file is damaged"),
        ] {
            fs::write(&path, data).unwrap();
            assert_eq!(open(&path).unwrap().err().as_deref(), Some(error));
        }
        fs::write(&path, b"something else").unwrap();
        assert!(open(&path).is_none());
        // The name of the file is enough.
        let named = folder.join("b.LlamaTest");
        fs::write(&named, b"something else").unwrap();
        assert!(open(&named).unwrap().is_ok());
        assert!(open(&folder.join("missing.llamatest")).is_none());
        assert!(may_play("llamatest") && may_play("later") && !may_play("jpg"));
        assert!(!use_a_bank() && !plays_with_a_bank(&named));
        let _ = fs::remove_dir_all(folder);
    }

    /// A second of an Ogg file for this plugin. Some start a little before zero.
    pub fn ogg_file(before: i64) -> Vec<u8> {
        let mut file = page(2, 0, 0, &[b"LLAMA"]);
        file.append(&mut page(0, 0, 1, &[b"tags"]));
        for number in 0..32 {
            let flags = if number == 31 { 4 } else { 0 };
            file.append(&mut page(
                flags,
                500 * (number + 1) - before,
                number as u32 + 2,
                &[&b"x"[..]; 250],
            ));
        }
        file
    }

    #[test]
    fn plays_ogg_files() {
        let folder = install("decoder-ogg");
        let path = folder.join("a.bin");
        fs::write(&path, ogg_file(0)).unwrap();
        // The program reads what they say.
        assert!(about(&path).is_none());
        let mut sound = crate::audio::open(&path).unwrap();
        assert_eq!(sound.total_duration(), Some(Duration::from_secs(1)));
        assert_eq!(sound.next(), Some(0.5));
        assert_eq!(sound.by_ref().count(), 15_999);
        sound.try_seek(Duration::from_millis(750)).unwrap();
        assert_eq!(sound.count(), 4000);
        let _ = fs::remove_dir_all(folder);
    }

    #[test]
    fn decodes_packets() {
        install("decoder-packets");
        assert!(packets(b"OpusHead").is_none());
        let mut packets = packets(b"LLAMA").unwrap().unwrap();
        assert_eq!((packets.headers, packets.frames), (1, 2));
        let mut block = vec![1.0];
        packets.decode(b"sound", &mut block);
        assert_eq!(block, [1.0, 0.5, -0.5]);
        // It starts again after errors, but not for ever.
        for _ in 0..3 {
            packets.decode(b"", &mut block);
            assert!(packets.machine.is_some());
        }
        packets.decode(b"", &mut block);
        packets.decode(b"sound", &mut block);
        assert_eq!(block.len(), 3);
    }
}
