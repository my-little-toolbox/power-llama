//! The media controls of Linux desktops, on D-Bus: <https://specifications.freedesktop.org/mpris-spec>.

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::mpsc::{Receiver, Sender, channel};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use zbus::object_server::{InterfaceRef, SignalEmitter};
use zbus::zvariant::{ObjectPath, OwnedObjectPath, Value};
use zbus::{block_on, blocking, interface};

use super::{Change, Now, Order, Progress, State, Track};
use crate::audio::stream::is_address;
use crate::instance::Action;

const NAME: &str = "org.mpris.MediaPlayer2.power_llama";
const PATH: &str = "/org/mpris/MediaPlayer2";
const TRACKS: &str = "/io/github/my_little_toolbox/PowerLlama/track";
const NO_TRACK: &str = "/org/mpris/MediaPlayer2/TrackList/NoTrack";
const LAUNCHER: &str = include_str!("../../packaging/linux/power-llama.desktop");

type Send = Box<dyn Fn(Order) + std::marker::Send + Sync>;

/// From a thread of its own: the player never waits for the desktop. Without D-Bus, nothing happens.
pub fn start(send: impl Fn(Order) + std::marker::Send + Sync + 'static) -> Sender<Change> {
    let (sender, changes) = channel();
    std::thread::spawn(move || {
        let _ = serve(Box::new(send), &changes);
    });
    sender
}

struct Shared {
    now: Now,
    progress: Progress,
}

fn serve(send: Send, changes: &Receiver<Change>) -> zbus::Result<()> {
    let Ok(first) = changes.recv() else {
        return Ok(());
    };
    let send = Arc::new(send);
    let shared = Arc::new(Mutex::new(Shared {
        now: first.now,
        progress: first.progress,
    }));
    let player = Player {
        shared: shared.clone(),
        send: send.clone(),
    };
    let connection = blocking::connection::Builder::session()?
        .serve_at(PATH, Program { send })?
        .serve_at(PATH, player)?
        .name(NAME)?
        .build()?;
    let server = connection.inner().object_server();
    let player = block_on(server.interface::<_, Player>(PATH))?;
    while let Ok(change) = changes.recv() {
        let old = {
            let mut shared = lock(&shared);
            shared.progress = change.progress;
            std::mem::replace(&mut shared.now, change.now.clone())
        };
        // A change that the desktop misses does not stop the next ones.
        let _ = block_on(tell(&player, &old, &change));
    }
    Ok(())
}

fn lock(shared: &Mutex<Shared>) -> MutexGuard<'_, Shared> {
    shared.lock().unwrap_or_else(PoisonError::into_inner)
}

async fn tell(
    player: &InterfaceRef<Player>,
    old: &Now,
    Change { now, jumped, .. }: &Change,
) -> zbus::Result<()> {
    let to = player.signal_emitter();
    let player = player.get().await;
    if old.state != now.state {
        player.playback_status_changed(to).await?;
    }
    if old.track != now.track {
        player.metadata_changed(to).await?;
        player.can_seek_changed(to).await?;
    }
    if old.volume != now.volume {
        player.volume_changed(to).await?;
    }
    if old.shuffle != now.shuffle {
        player.shuffle_changed(to).await?;
    }
    if old.repeat != now.repeat {
        player.loop_status_changed(to).await?;
    }
    if old.ready != now.ready {
        player.can_play_changed(to).await?;
        player.can_pause_changed(to).await?;
        player.can_go_next_changed(to).await?;
        player.can_go_previous_changed(to).await?;
    }
    if *jumped {
        Player::seeked(to, player.position()).await?;
    }
    Ok(())
}

struct Program {
    send: Arc<Send>,
}

#[interface(name = "org.mpris.MediaPlayer2")]
impl Program {
    fn raise(&self) {
        (self.send)(Order::Act(Action::Raise));
    }

    fn quit(&self) {
        (self.send)(Order::Quit);
    }

    #[zbus(property)]
    fn can_quit(&self) -> bool {
        true
    }

    #[zbus(property)]
    fn can_raise(&self) -> bool {
        true
    }

    #[zbus(property)]
    fn has_track_list(&self) -> bool {
        false
    }

    #[zbus(property)]
    fn identity(&self) -> &str {
        "Power Llama"
    }

    #[zbus(property)]
    fn desktop_entry(&self) -> &str {
        "power-llama"
    }

    #[zbus(property)]
    fn supported_uri_schemes(&self) -> Vec<&str> {
        vec!["file", "http", "https"]
    }

    /// Those of the launcher.
    #[zbus(property)]
    fn supported_mime_types(&self) -> Vec<&str> {
        let types = LAUNCHER
            .lines()
            .find_map(|line| line.strip_prefix("MimeType="));
        let types = types.unwrap_or_default().split(';');
        types.filter(|kind| !kind.is_empty()).collect()
    }
}

struct Player {
    shared: Arc<Mutex<Shared>>,
    send: Arc<Send>,
}

impl Player {
    fn act(&self, action: Action) {
        (self.send)(Order::Act(action));
    }

    fn now<T>(&self, read: impl FnOnce(&Now) -> T) -> T {
        read(&lock(&self.shared).now)
    }

    /// Before the player does it: the desktop is told the new value as soon as it sets it.
    fn set(&self, change: impl FnOnce(&mut Now)) {
        change(&mut lock(&self.shared).now);
    }
}

fn microseconds(duration: Duration) -> i64 {
    duration.as_micros().try_into().unwrap_or(i64::MAX)
}

fn track_path(track: Option<&Track>) -> OwnedObjectPath {
    let path = track.map(|track| ObjectPath::try_from(format!("{TRACKS}/{}", track.id)));
    match path {
        Some(Ok(path)) => path.into(),
        _ => ObjectPath::from_static_str_unchecked(NO_TRACK).into(),
    }
}

#[interface(name = "org.mpris.MediaPlayer2.Player")]
impl Player {
    fn next(&self) {
        self.act(Action::Next);
    }

    fn previous(&self) {
        self.act(Action::Previous);
    }

    fn pause(&self) {
        self.act(Action::Pause);
    }

    fn play_pause(&self) {
        self.act(Action::PlayPause);
    }

    fn stop(&self) {
        self.act(Action::Stop);
    }

    fn play(&self) {
        self.act(Action::Play);
    }

    /// In microseconds, as all that follows.
    fn seek(&self, offset: i64) {
        (self.send)(Order::SeekBy((offset as f64 / 1e6) as f32));
    }

    fn set_position(&self, track_id: ObjectPath<'_>, position: i64) {
        // Another one may play since.
        let (path, duration) = self.now(|now| {
            let track = now.track.as_ref();
            (track_path(track), track.and_then(|track| track.duration))
        });
        let within = duration.is_some_and(|end| (0..=microseconds(end)).contains(&position));
        if path.as_ref() == track_id && within {
            (self.send)(Order::SeekTo((position as f64 / 1e6) as f32));
        }
    }

    fn open_uri(&self, uri: &str) {
        if let Some(path) = path_of(uri) {
            (self.send)(Order::Open(path));
        }
    }

    #[zbus(signal)]
    async fn seeked(to: &SignalEmitter<'_>, position: i64) -> zbus::Result<()>;

    #[zbus(property)]
    fn playback_status(&self) -> &str {
        match self.now(|now| now.state) {
            State::Stopped => "Stopped",
            State::Playing => "Playing",
            State::Paused => "Paused",
        }
    }

    #[zbus(property)]
    fn loop_status(&self) -> &str {
        if self.now(|now| now.repeat) {
            "Playlist"
        } else {
            "None"
        }
    }

    #[zbus(property)]
    fn set_loop_status(&self, status: &str) {
        let on = status != "None";
        self.set(|now| now.repeat = on);
        (self.send)(Order::SetRepeat(on));
    }

    #[zbus(property)]
    fn shuffle(&self) -> bool {
        self.now(|now| now.shuffle)
    }

    #[zbus(property)]
    fn set_shuffle(&self, on: bool) {
        self.set(|now| now.shuffle = on);
        (self.send)(Order::SetShuffle(on));
    }

    #[zbus(property)]
    fn rate(&self) -> f64 {
        1.0
    }

    #[zbus(property)]
    fn set_rate(&self, _rate: f64) {}

    #[zbus(property)]
    fn minimum_rate(&self) -> f64 {
        1.0
    }

    #[zbus(property)]
    fn maximum_rate(&self) -> f64 {
        1.0
    }

    #[zbus(property)]
    fn metadata(&self) -> HashMap<&str, Value<'static>> {
        self.now(|now| {
            let track = now.track.as_ref();
            let mut values = HashMap::from([("mpris:trackid", track_path(track).into())]);
            let Some(track) = track else {
                return values;
            };
            values.insert("xesam:title", track.title.clone().into());
            values.insert("xesam:url", track.address.clone().into());
            if let Some(artist) = &track.artist {
                values.insert("xesam:artist", vec![artist.clone()].into());
            }
            if let Some(album) = &track.album {
                values.insert("xesam:album", album.clone().into());
            }
            if let Some(duration) = track.duration {
                values.insert("mpris:length", microseconds(duration).into());
            }
            values
        })
    }

    #[zbus(property)]
    fn volume(&self) -> f64 {
        // Without the digits that a conversion adds.
        (f64::from(self.now(|now| now.volume)) * 1000.0).round() / 1000.0
    }

    #[zbus(property)]
    fn set_volume(&self, volume: f64) {
        if volume.is_finite() {
            let volume = volume.clamp(0.0, 1.0) as f32;
            self.set(|now| now.volume = volume);
            (self.send)(Order::SetVolume(volume));
        }
    }

    #[zbus(property(emits_changed_signal = "false"))]
    fn position(&self) -> i64 {
        let shared = lock(&self.shared);
        if shared.now.state == State::Stopped {
            return 0;
        }
        let duration = shared.now.track.as_ref().and_then(|track| track.duration);
        let position = shared.progress.position();
        microseconds(duration.map_or(position, |end| position.min(end)))
    }

    #[zbus(property)]
    fn can_go_next(&self) -> bool {
        self.now(|now| now.ready)
    }

    #[zbus(property)]
    fn can_go_previous(&self) -> bool {
        self.now(|now| now.ready)
    }

    #[zbus(property)]
    fn can_play(&self) -> bool {
        self.now(|now| now.ready)
    }

    #[zbus(property)]
    fn can_pause(&self) -> bool {
        self.now(|now| now.ready)
    }

    #[zbus(property)]
    fn can_seek(&self) -> bool {
        self.now(|now| now.track.as_ref().is_some_and(|t| t.duration.is_some()))
    }

    #[zbus(property(emits_changed_signal = "const"))]
    fn can_control(&self) -> bool {
        true
    }
}

/// The file or the address of a URI.
fn path_of(uri: &str) -> Option<PathBuf> {
    use std::os::unix::ffi::OsStringExt as _;

    let Some(path) = uri.strip_prefix("file://") else {
        let address = PathBuf::from(uri);
        return is_address(&address).then_some(address);
    };
    // The name of this computer may come before.
    let path = &path[path.find('/')?..];
    let mut bytes = Vec::new();
    let mut rest = path.bytes();
    while let Some(byte) = rest.next() {
        bytes.push(match byte {
            b'%' => {
                let digits = [rest.next()?, rest.next()?];
                u8::from_str_radix(std::str::from_utf8(&digits).ok()?, 16).ok()?
            }
            byte => byte,
        });
    }
    Some(PathBuf::from(std::ffi::OsString::from_vec(bytes)))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_the_addresses_of_files() {
        let path = |uri| path_of(uri).map(|path| path.to_string_lossy().into_owned());
        assert_eq!(path("file:///a%20b/%C3%A9.mp3").unwrap(), "/a b/é.mp3");
        assert_eq!(path("file://host/a.mp3").unwrap(), "/a.mp3");
        assert_eq!(path("https://a/b%20c").unwrap(), "https://a/b%20c");
        for wrong in ["file://host", "file:///a%2", "file:///a%zz", "ftp://a/b"] {
            assert_eq!(path(wrong), None);
        }
    }
}
