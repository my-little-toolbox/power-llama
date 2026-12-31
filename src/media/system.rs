//! The media controls of Windows and macOS.

use std::ffi::c_void;
use std::path::PathBuf;

use souvlaki::{
    MediaControlEvent, MediaControls, MediaMetadata, MediaPlayback, MediaPosition, PlatformConfig,
    SeekDirection,
};

use super::{Change, Order, State};
use crate::instance::Action;

/// For the buttons that do not say how far.
const STEP: f32 = 5.0;

pub struct System {
    controls: MediaControls,
}

impl System {
    pub fn new(window: *mut c_void, send: impl Fn(Order) + Send + 'static) -> Option<Self> {
        let config = PlatformConfig {
            display_name: "Power Llama",
            dbus_name: "power_llama",
            hwnd: (!window.is_null()).then_some(window),
        };
        // Without a window, the library would stop the program.
        if cfg!(windows) && config.hwnd.is_none() {
            return None;
        }
        let mut controls = MediaControls::new(config).ok()?;
        let answer = move |event| {
            if let Some(order) = order(event) {
                send(order);
            }
        };
        controls.attach(answer).ok()?;
        Some(Self { controls })
    }

    /// The desktop does without what it refuses.
    pub fn show(&mut self, change: &Change) {
        let now = &change.now;
        let track = now.track.clone().unwrap_or_default();
        let _ = self.controls.set_metadata(MediaMetadata {
            title: Some(&track.title),
            // Windows keeps what it is not given: that of the file before.
            album: Some(track.album.as_deref().unwrap_or_default()),
            artist: Some(track.artist.as_deref().unwrap_or_default()),
            cover_url: None,
            duration: track.duration,
        });
        let progress = Some(MediaPosition(change.progress.position()));
        let _ = self.controls.set_playback(match now.state {
            State::Stopped => MediaPlayback::Stopped,
            State::Playing => MediaPlayback::Playing { progress },
            State::Paused => MediaPlayback::Paused { progress },
        });
    }
}

fn order(event: MediaControlEvent) -> Option<Order> {
    let signed = |direction, seconds: f32| match direction {
        SeekDirection::Forward => seconds,
        SeekDirection::Backward => -seconds,
    };
    Some(match event {
        MediaControlEvent::Play => Order::Act(Action::Play),
        MediaControlEvent::Pause => Order::Act(Action::Pause),
        MediaControlEvent::Toggle => Order::Act(Action::PlayPause),
        MediaControlEvent::Next => Order::Act(Action::Next),
        MediaControlEvent::Previous => Order::Act(Action::Previous),
        MediaControlEvent::Stop => Order::Act(Action::Stop),
        MediaControlEvent::Raise => Order::Act(Action::Raise),
        MediaControlEvent::Seek(direction) => Order::SeekBy(signed(direction, STEP)),
        MediaControlEvent::SeekBy(direction, by) => {
            Order::SeekBy(signed(direction, by.as_secs_f32()))
        }
        MediaControlEvent::SetPosition(position) => Order::SeekTo(position.0.as_secs_f32()),
        MediaControlEvent::SetVolume(volume) => Order::SetVolume(volume as f32),
        MediaControlEvent::SetShuffle(on) => Order::SetShuffle(on),
        MediaControlEvent::OpenUri(address) => Order::Open(PathBuf::from(address)),
        MediaControlEvent::Quit => Order::Quit,
        _ => return None,
    })
}
