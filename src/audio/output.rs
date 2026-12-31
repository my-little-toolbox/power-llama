//! The sound outputs of the system.
//!
//! The sounds are mixed here, and not by the output: another one goes on where the first one stopped.

use std::sync::atomic::{AtomicBool, AtomicU64, Ordering::Relaxed};
use std::sync::{Arc, Mutex, PoisonError, Weak};
use std::time::{Duration, Instant};

use rodio::cpal::{self, ErrorKind, traits::HostTrait as _};
use rodio::mixer::{Mixer, MixerSource, mixer};
use rodio::{
    ChannelCount, DeviceSinkBuilder, DeviceTrait as _, MixerDeviceSink, Player, Sample, SampleRate,
    Source,
};
use serde::{Deserialize, Serialize};

/// Frames asked for at a time, about 20 ms. rodio asks for twice as many by default, so pause, seek,
/// volume and equalizer are heard later.
#[cfg(target_os = "linux")]
const BUFFER: u32 = 1024;

/// An output that asks for nothing during this time does not work any more.
const SILENT: Duration = Duration::from_secs(3);
/// Between two attempts, when none opens.
const RETRY: Duration = Duration::from_secs(1);
/// Between two looks for the chosen output, when it is missing.
const LOOK: Duration = Duration::from_secs(3);

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Device {
    pub id: String,
    /// To show it, also when it is unplugged.
    pub name: String,
}

/// Takes time: not for the thread of the interface.
pub fn devices() -> Vec<Device> {
    let device = |device: cpal::Device| {
        let id = device.id().ok()?.to_string();
        let mut name = device.description().ok()?.name().to_owned();
        // Several outputs of a card may have the same name in ALSA.
        if let Some((_, number)) = id.split_once("plughw:CARD=").and(id.rsplit_once("DEV=")) {
            name = format!("{} ({number})", name.trim_end_matches([',', ' ']));
        }
        Some(Device { id, name })
    };
    let mut devices: Vec<_> = outputs().filter_map(device).collect();
    devices.sort_by_key(|device| device.name.to_lowercase());
    devices
}

fn outputs() -> impl Iterator<Item = cpal::Device> {
    let devices = cpal::default_host().output_devices();
    devices.into_iter().flatten().filter(|device| {
        // Without a sound server, ALSA has many names for each card: those that accept any format.
        device.id().is_ok_and(|id| {
            // Each one also has a name with the number of its card, which may change.
            let card = id.id().strip_prefix("plughw:CARD=");
            id.host().name() != "ALSA"
                || card.is_some_and(|card| !card.starts_with(|c: char| c.is_ascii_digit()))
        })
    })
}

/// Where the sounds are played.
#[derive(Default)]
pub struct Output {
    /// Identifier of the device chosen by the user. `None`: the default one.
    chosen: Option<String>,
    bus: Option<Bus>,
    opened: Option<Opened>,
    /// The last attempt to open the chosen one.
    tried: Option<Instant>,
    /// A sound server was used: if it stops, it comes back. Taking the sound card would prevent it.
    served: bool,
}

struct Bus {
    mixer: Mixer,
    sound: Arc<Mutex<MixerSource>>,
}

struct Opened {
    /// It plays until it is dropped.
    sink: MixerDeviceSink,
    /// The sound is in the chosen output, not in one that replaces it.
    chosen: bool,
    lost: Arc<AtomicBool>,
    /// Counts what the output asks for.
    asked: Arc<AtomicU64>,
    /// The last count, and when it changed.
    seen: (u64, Instant),
}

impl Output {
    /// Where to add sounds. Opens the output if needed.
    pub fn mixer(&mut self) -> Result<Mixer, String> {
        self.watch();
        if self.opened.is_none() {
            self.open()?;
        }
        let config = self.opened.as_ref().map(|opened| opened.sink.config());
        let format = config.map(|config| (config.channel_count(), config.sample_rate()));
        // Nothing is converted twice, after a change.
        let same = |bus: &Bus| {
            let sound = lock(&bus.sound);
            format == Some((sound.channels(), sound.sample_rate()))
        };
        if let Some((channels, rate)) = format
            && !self.bus.as_ref().is_some_and(same)
        {
            let (mixer, sound) = mixer(channels, rate);
            let sound = Arc::new(Mutex::new(sound));
            self.bus = Some(Bus { mixer, sound });
            self.connect();
        }
        let bus = self.bus.as_ref().ok_or("no output")?;
        Ok(bus.mixer.clone())
    }

    /// The sounds go on in this device.
    pub fn choose(&mut self, id: Option<String>) {
        if self.chosen == id {
            return;
        }
        self.chosen = id;
        if self.opened.take().is_some() {
            // Later, if it fails.
            let _ = self.open();
        }
    }

    /// Replaces an output that stopped working, and goes back to the chosen one.
    pub fn watch(&mut self) {
        let Some(opened) = &mut self.opened else {
            if self.bus.is_some() && self.tried.is_none_or(|tried| tried.elapsed() > RETRY) {
                let _ = self.open();
            }
            return;
        };
        if opened.is_lost() {
            self.opened = None;
            let _ = self.open();
        } else if (!opened.chosen || cfg!(target_os = "linux"))
            && self.tried.is_none_or(|tried| tried.elapsed() > LOOK)
            && let Some(id) = &self.chosen
        {
            self.tried = Some(Instant::now());
            if find(id).is_none() {
                // The sound servers of Linux move the sound elsewhere, and leave it there.
                opened.chosen = false;
            } else if !opened.chosen {
                self.opened = None;
                let _ = self.open();
            }
        }
    }

    /// The thread of the sound does it: this waits for it, even if no output works. Some files cannot seek: they go
    /// on from where they are.
    pub fn seek(&self, player: &Player, position: Duration) {
        let started = Instant::now();
        std::thread::scope(|scope| {
            let seek = scope.spawn(|| _ = player.try_seek(position));
            while !seek.is_finished() {
                std::thread::sleep(Duration::from_millis(1));
                if player.empty() {
                    // The sound ended before it saw the order. Another one frees the thread that waits for it.
                    let _ = player.try_seek(position);
                }
                if started.elapsed() > Duration::from_millis(500)
                    && let Some(bus) = &self.bus
                {
                    let mut sound = lock(&bus.sound);
                    // A whole frame: the channels stay in their places.
                    for _ in 0..sound.channels().get() {
                        sound.next();
                    }
                }
            }
        });
    }

    fn open(&mut self) -> Result<(), String> {
        self.tried = Some(Instant::now());
        let chosen = self.chosen.as_deref().and_then(find);
        let chosen = chosen.and_then(|device| Opened::new(true, |watch| open(device, watch)).ok());
        self.opened = Some(match chosen {
            Some(opened) => opened,
            None => {
                let served = &mut self.served;
                Opened::new(self.chosen.is_none(), |lost| open_default(lost, served))?
            }
        });
        self.connect();
        Ok(())
    }

    fn connect(&self) {
        if let (Some(bus), Some(opened)) = (&self.bus, &self.opened) {
            let sound = lock(&bus.sound);
            opened.sink.mixer().add(Tap {
                channels: sound.channels(),
                rate: sound.sample_rate(),
                sound: Arc::downgrade(&bus.sound),
                asked: opened.asked.clone(),
                block: Vec::new(),
                at: 0,
            });
        }
    }
}

fn lock(sound: &Mutex<MixerSource>) -> std::sync::MutexGuard<'_, MixerSource> {
    sound.lock().unwrap_or_else(PoisonError::into_inner)
}

fn find(id: &str) -> Option<cpal::Device> {
    outputs().find(|device| device.id().is_ok_and(|found| found.to_string() == id))
}

impl Opened {
    fn new(
        chosen: bool,
        open: impl FnOnce(&Arc<AtomicBool>) -> Result<MixerDeviceSink, String>,
    ) -> Result<Self, String> {
        let lost = Arc::new(AtomicBool::new(false));
        let mut sink = open(&lost)?;
        sink.log_on_drop(false);
        Ok(Self {
            sink,
            chosen,
            lost,
            asked: Arc::default(),
            seen: (0, Instant::now()),
        })
    }

    fn is_lost(&mut self) -> bool {
        let asked = self.asked.load(Relaxed);
        if asked != self.seen.0 {
            self.seen = (asked, Instant::now());
        }
        self.lost.load(Relaxed) || self.seen.1.elapsed() > SILENT
    }
}

/// Takes the sounds of a `Bus` to an output.
struct Tap {
    /// Without another owner, nothing plays there any more.
    sound: Weak<Mutex<MixerSource>>,
    channels: ChannelCount,
    rate: SampleRate,
    asked: Arc<AtomicU64>,
    block: Vec<Sample>,
    at: usize,
}

impl Iterator for Tap {
    type Item = Sample;

    fn next(&mut self) -> Option<Sample> {
        if self.at >= self.block.len() {
            let sound = self.sound.upgrade()?;
            let mut sound = lock(&sound);
            let samples = 64 * usize::from(self.channels.get());
            self.block.clear();
            // Silence between the sounds.
            self.block
                .extend((0..samples).map(|_| sound.next().unwrap_or(0.0)));
            self.at = 0;
            self.asked.fetch_add(1, Relaxed);
        }
        self.at += 1;
        Some(self.block[self.at - 1])
    }
}

impl Source for Tap {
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
        None
    }
}

/// Tells when the output is gone. The default one of Windows does it when another one replaces it;
/// macOS and the sound servers of Linux move the sound by themselves.
fn on_error(lost: &Arc<AtomicBool>) -> impl FnMut(cpal::Error) + Send + 'static {
    let lost = lost.clone();
    let opened = Instant::now();
    move |error| match error.kind() {
        ErrorKind::DeviceNotAvailable
        | ErrorKind::StreamInvalidated
        | ErrorKind::HostUnavailable => lost.store(true, Relaxed),
        // The plugins of ALSA fail until the server tells its latency, and without end when it stops.
        ErrorKind::BackendError => {
            let started = opened.elapsed() > Duration::from_secs(1);
            lost.fetch_or(started, Relaxed);
        }
        _ => {}
    }
}

fn open(device: cpal::Device, lost: &Arc<AtomicBool>) -> Result<MixerDeviceSink, String> {
    let builder = DeviceSinkBuilder::from_device(device).map_err(|error| error.to_string())?;
    #[cfg(target_os = "linux")]
    let builder = builder.with_buffer_size(cpal::BufferSize::Fixed(BUFFER));
    builder
        .with_error_callback(on_error(lost))
        .open_stream()
        .map_err(|error| error.to_string())
}

fn open_default(lost: &Arc<AtomicBool>, served: &mut bool) -> Result<MixerDeviceSink, String> {
    #[cfg(target_os = "linux")]
    if let Some(output) = open_sound_server(lost) {
        *served = true;
        return Ok(output);
    }
    if *served {
        return Err("the sound server does not answer".to_owned());
    }
    let device = cpal::default_host().default_output_device();
    let opened = device
        .ok_or_else(|| "no sound output".to_owned())
        .and_then(|device| open(device, lost));
    // Better another one, or another format, than no sound.
    opened.or_else(|_| DeviceSinkBuilder::open_default_sink().map_err(|e| e.to_string()))
}

/// The sound server, through its ALSA plugin: the server chooses the output, and may change it.
///
/// The "default" device of ALSA only leads to it when the distribution says so. Otherwise it is the
/// first sound card, taken directly: that ignores the output chosen by the user (a headset, for
/// instance) and its volume, and keeps the other programs from using the card.
#[cfg(target_os = "linux")]
fn open_sound_server(lost: &Arc<AtomicBool>) -> Option<MixerDeviceSink> {
    let host = cpal::host_from_id(cpal::HostId::Alsa).ok()?;
    let devices: Vec<_> = host.devices().ok()?.collect();
    // A plugin may be installed without its server: the next one is tried.
    ["pipewire", "pulse"].into_iter().find_map(|name| {
        let device = devices
            .iter()
            .find(|device| device.id().is_ok_and(|id| id.id() == name))?;
        open(device.clone(), lost).ok()
    })
}

#[cfg(test)]
mod tests {
    use std::sync::mpsc::channel;

    use rodio::buffer::SamplesBuffer;

    use super::*;

    /// Orders are looked at every 441 samples: also in the middle of a frame.
    const RATE: SampleRate = SampleRate::new(44_100).unwrap();
    const STEREO: ChannelCount = ChannelCount::new(2).unwrap();

    #[test]
    fn a_slow_seek_does_not_swap_the_channels() {
        struct Slow(SamplesBuffer);
        impl Iterator for Slow {
            type Item = Sample;

            fn next(&mut self) -> Option<Sample> {
                self.0.next()
            }
        }
        impl Source for Slow {
            fn current_span_len(&self) -> Option<usize> {
                self.0.current_span_len()
            }

            fn channels(&self) -> ChannelCount {
                self.0.channels()
            }

            fn sample_rate(&self) -> SampleRate {
                self.0.sample_rate()
            }

            fn total_duration(&self) -> Option<Duration> {
                None
            }

            fn try_seek(&mut self, _: Duration) -> Result<(), rodio::source::SeekError> {
                Ok(())
            }
        }
        let (mixer, sound) = mixer(STEREO, RATE);
        let sound = Arc::new(Mutex::new(sound));
        let output = Output {
            bus: Some(Bus {
                mixer: mixer.clone(),
                sound: sound.clone(),
            }),
            ..Output::default()
        };
        let player = Player::connect_new(&mixer);
        // Left, then right.
        let samples = [0.25, 0.5].repeat(48_000);
        player.append(Slow(SamplesBuffer::new(STEREO, RATE, samples)));
        // The mixer takes the first samples for the silence that was there before.
        assert_eq!(lock(&sound).by_ref().take(4096).count(), 4096);
        while lock(&sound).next() != Some(0.5) {}
        // Nothing asks for the sound: the seek must do it by itself.
        output.seek(&player, Duration::ZERO);
        let mut sound = lock(&sound);
        assert_eq!([sound.next(), sound.next()], [Some(0.25), Some(0.5)]);
    }

    #[test]
    fn does_not_wait_for_a_sound_that_ended() {
        let (player, mut sound) = Player::new();
        player.append(SamplesBuffer::new(STEREO, RATE, [0.5; 4]));
        // Orders are only looked at from time to time: not before the end of this one.
        while sound.next() != Some(0.5) {}
        let (done, finished) = channel();
        std::thread::spawn(move || {
            Output::default().seek(&player, Duration::ZERO);
            let _ = done.send(());
        });
        std::thread::sleep(Duration::from_millis(50));
        for _ in 0..4 {
            sound.next();
        }
        assert!(finished.recv_timeout(Duration::from_secs(5)).is_ok());
    }
}
