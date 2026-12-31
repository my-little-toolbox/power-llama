//! Shows what plays to the desktop, whose media keys and controls drive the player.

#[cfg(target_os = "linux")]
mod mpris;
#[cfg(any(windows, target_os = "macos"))]
mod system;

use std::path::{Path, PathBuf};
#[cfg(target_os = "linux")]
use std::sync::mpsc::Sender;
use std::sync::mpsc::{Receiver, channel};
use std::time::{Duration, Instant};

use crate::audio::song;
use crate::audio::stream::{is_address, without_password};
use crate::instance::Action;

/// What the desktop asks.
#[derive(Debug, Clone, PartialEq)]
pub enum Order {
    Act(Action),
    /// In seconds.
    SeekBy(f32),
    SeekTo(f32),
    /// From 0 to 1.
    SetVolume(f32),
    VolumeBy(f32),
    SetShuffle(bool),
    SetRepeat(bool),
    /// A file or an address, in the place of the playlist.
    Open(PathBuf),
    /// The windows.
    ShowOrHide,
    Quit,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum State {
    #[default]
    Stopped,
    Playing,
    Paused,
}

/// What the player does now.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Now {
    pub state: State,
    pub track: Option<Track>,
    pub volume: f32,
    pub shuffle: bool,
    pub repeat: bool,
    /// Something can play.
    pub ready: bool,
}

#[derive(Debug, Clone, PartialEq, Default)]
pub struct Track {
    /// Not the same for two entries of the playlist.
    pub id: u64,
    pub title: String,
    pub artist: Option<String>,
    pub album: Option<String>,
    /// `None` for a stream, in which nothing seeks.
    pub duration: Option<Duration>,
    /// A `file:` or `http:` address.
    pub address: String,
}

/// The address of a file, or that of a stream, without its password.
pub fn address(path: &Path) -> String {
    if is_address(path) {
        return without_password(&path.to_string_lossy());
    }
    let path = song::file(path);
    #[cfg(unix)]
    let (start, bytes) = {
        use std::os::unix::ffi::OsStrExt as _;
        ("file://", path.as_os_str().as_bytes())
    };
    #[cfg(not(unix))]
    let text = path.to_string_lossy().replace('\\', "/");
    #[cfg(not(unix))]
    let (start, bytes) = ("file:///", text.as_bytes());
    let mut address = start.to_owned();
    for &byte in bytes {
        if byte.is_ascii_alphanumeric() || b"/-._~:".contains(&byte) {
            address.push(byte.into());
        } else {
            address += &format!("%{byte:02X}");
        }
    }
    address
}

/// Where a track is. It goes on by itself while it plays.
#[derive(Debug, Clone, Copy)]
struct Progress {
    position: Duration,
    at: Instant,
    playing: bool,
}

impl Progress {
    /// Beyond this, the position was changed, and did not only go on.
    const JUMP: Duration = Duration::from_millis(1500);

    fn new(position: Duration, playing: bool) -> Self {
        Self {
            position,
            at: Instant::now(),
            playing,
        }
    }

    fn position(&self) -> Duration {
        let since = if self.playing {
            self.at.elapsed()
        } else {
            Duration::ZERO
        };
        self.position + since
    }

    fn jumps_to(&self, position: Duration) -> bool {
        self.position().abs_diff(position) > Self::JUMP
    }
}

/// What changed since the last time.
#[derive(Debug, Clone)]
struct Change {
    now: Now,
    progress: Progress,
    /// The position is not the one that was expected. The other systems have no word for it.
    #[cfg(target_os = "linux")]
    jumped: bool,
}

pub struct Controls {
    orders: Receiver<Order>,
    now: Option<Now>,
    progress: Progress,
    #[cfg(target_os = "linux")]
    system: Sender<Change>,
    #[cfg(any(windows, target_os = "macos"))]
    system: Option<system::System>,
}

impl Controls {
    /// `wake` is called after each order, from another thread. `window`: that of Windows, or else null.
    pub fn new(
        window: *mut std::ffi::c_void,
        wake: impl Fn() + Send + Sync + Clone + 'static,
    ) -> Self {
        let (sender, orders) = channel();
        let send = move |order| {
            if sender.send(order).is_ok() {
                wake();
            }
        };
        #[cfg(target_os = "linux")]
        let _ = window;
        Self {
            orders,
            now: None,
            progress: Progress::new(Duration::ZERO, false),
            #[cfg(target_os = "linux")]
            system: mpris::start(send),
            #[cfg(any(windows, target_os = "macos"))]
            system: system::System::new(window, send),
        }
    }

    pub fn next(&self) -> Option<Order> {
        self.orders.try_recv().ok()
    }

    /// To call often: it only tells the desktop what changes.
    pub fn update(&mut self, now: Now, position: Duration) {
        let playing = now.state == State::Playing;
        let id = |now: &Now| now.track.as_ref().map(|track| track.id);
        let same_track = self.now.as_ref().is_some_and(|old| id(old) == id(&now));
        let jumped = same_track && self.progress.jumps_to(position);
        if self.now.as_ref() == Some(&now) && !jumped {
            return;
        }
        self.progress = Progress::new(position, playing);
        self.now = Some(now.clone());
        let change = Change {
            now,
            progress: self.progress,
            #[cfg(target_os = "linux")]
            jumped,
        };
        #[cfg(target_os = "linux")]
        let _ = self.system.send(change);
        #[cfg(any(windows, target_os = "macos"))]
        if let Some(system) = &mut self.system {
            system.show(&change);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn addresses_have_no_password() {
        let address = |path| address(Path::new(path));
        assert_eq!(address("https://me:word@a/b c"), "https://a/b c");
        if cfg!(unix) {
            assert_eq!(address("/a b/é#1.mp3"), "file:///a%20b/%C3%A9%231.mp3");
        }
    }

    #[test]
    fn a_position_that_goes_on_is_no_change() {
        let second = Duration::from_secs(1);
        let paused = Progress::new(second * 10, false);
        assert_eq!(paused.position(), second * 10);
        assert!(!paused.jumps_to(second * 11));
        assert!(paused.jumps_to(second * 13));
        assert!(paused.jumps_to(Duration::ZERO));
        let mut playing = Progress::new(second * 10, true);
        playing.at -= second * 5;
        assert!(!playing.jumps_to(second * 15));
        assert!(playing.jumps_to(second * 10));
    }
}
