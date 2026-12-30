//! Opens the sound output of the system.

use rodio::{DeviceSinkBuilder, MixerDeviceSink};

/// Frames asked for at a time, about 20 ms. rodio asks for twice as many by default, so pause, seek,
/// volume and equalizer are heard later.
#[cfg(target_os = "linux")]
const BUFFER: u32 = 1024;

pub fn open() -> Result<MixerDeviceSink, String> {
    #[cfg(target_os = "linux")]
    if let Some(output) = open_sound_server() {
        return Ok(output);
    }
    DeviceSinkBuilder::open_default_sink().map_err(|e| e.to_string())
}

/// The sound server, through its ALSA plugin.
///
/// The "default" device of ALSA only leads to it when the distribution says so. Otherwise it is the
/// first sound card, taken directly: that ignores the output chosen by the user (a headset, for
/// instance) and its volume, and keeps the other programs from using the card.
#[cfg(target_os = "linux")]
fn open_sound_server() -> Option<MixerDeviceSink> {
    use std::time::{Duration, Instant};

    use rodio::DeviceTrait as _;
    use rodio::cpal::{BufferSize, traits::HostTrait as _};

    let devices: Vec<_> = rodio::cpal::default_host().devices().ok()?.collect();
    // A plugin may be installed without its server: the next one is tried.
    ["pipewire", "pulse"].into_iter().find_map(|name| {
        let device = devices
            .iter()
            .find(|device| device.id().is_ok_and(|id| id.id() == name))?;
        let opened = Instant::now();
        DeviceSinkBuilder::from_device(device.clone())
            .and_then(|builder| {
                builder
                    .with_buffer_size(BufferSize::Fixed(BUFFER))
                    .with_error_callback(move |e| {
                        // The plugin fails until the server tells its latency.
                        if opened.elapsed() > Duration::from_secs(1) {
                            eprintln!("sound output: {e}");
                        }
                    })
                    .open_stream()
            })
            .ok()
    })
}
