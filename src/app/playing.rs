//! What plays, and what comes after it.

use std::path::PathBuf;
use std::time::{Duration, Instant};

use super::App;
use super::files::Request;
use crate::audio::stream::{self, is_address};
use crate::audio::{Event, Next, bank, decoders, lengths};
use crate::playlist::metadata::Metadata;
use crate::playlist::{Entry, Step};
use crate::render::main_window::Playback;

impl App {
    /// What the engine tells.
    pub(super) fn poll_engine(&mut self) {
        while let Some(event) = self.engine.next_event() {
            let current = self.playlist.current().map(|entry| entry.id);
            match event {
                Event::Stream(id, about) if Some(id) == current => {
                    self.metadata.kbps = about.kbps;
                    self.metadata.hertz = Some(about.hertz);
                    self.metadata.channels = Some(about.channels);
                    if let Some(name) = about.name {
                        self.titles_changed |= self.playlist.name_stream(id, &name);
                    }
                }
                Event::Playlist(id, items) if Some(id) == current => self.expand(id, items),
                Event::Title(id, title) if Some(id) == current => {
                    self.playlist.set_playing(Some(title));
                    // It moves from its start.
                    self.started = Instant::now();
                }
                Event::Started(id, duration) if Some(id) == current => {
                    self.failures = 0;
                    self.lists = 0;
                    if let Some(duration) = duration {
                        self.metadata.seconds = Some(duration.as_secs());
                    }
                }
                Event::Followed(id, duration) if self.playlist.entry(id).is_some() => {
                    self.failures = 0;
                    self.plays(id);
                    if let Some(duration) = duration {
                        self.metadata.seconds = Some(duration.as_secs());
                    }
                }
                // Removed from the list just before it played.
                Event::Followed(..) => self.ended(),
                Event::Finished(id) if Some(id) == current => self.ended(),
                // The current entry was removed from the list while it played.
                Event::Finished(_) if current.is_none() => self.ended(),
                Event::Failed(id, error) if Some(id) == current => self.failed(&error),
                Event::EffectStopped(stopped) => self.effect_stopped(&stopped),
                _ => {}
            }
        }
    }

    pub(super) fn play(&mut self, id: u64) {
        let Some(entry) = self.playlist.entry(id) else {
            return;
        };
        self.engine.play(id, &entry.path);
        self.playback = Playback::Playing;
        self.fading = false;
        self.plays(id);
    }

    /// The engine plays another entry.
    pub(super) fn plays(&mut self, id: u64) {
        let Some(entry) = self.playlist.entry(id) else {
            return;
        };
        if !is_address(&entry.path) {
            self.reader.request(id, &entry.path);
        }
        self.metadata = Metadata {
            seconds: entry.seconds,
            ..Metadata::default()
        };
        self.playlist.set_current(id);
        self.apply_auto_preset();
        self.following = None;
        self.seeking = None;
        self.started = Instant::now();
        self.reveal_current();
        if self.config.random_skin {
            self.load_random_skin();
        }
    }

    /// The current entry, or else the first selected one, or the first.
    pub(super) fn play_current(&mut self) {
        let entries = self.playlist.entries();
        let entry = self
            .playlist
            .current()
            .or_else(|| self.playlist.selected())
            .or_else(|| entries.first());
        match entry.map(|entry| entry.id) {
            Some(id) => self.play(id),
            None => {
                let folder = self.config.folder.as_deref();
                self.dialogs.ask(Request::OpenFiles, &self.i18n, folder, "");
            }
        }
    }

    /// Tells the engine what plays after the current entry, when it changes.
    pub(super) fn follow(&mut self) {
        if self.playback == Playback::Stopped {
            return;
        }
        let (random, repeat) = (self.config.shuffle, self.config.repeat);
        let next = if self.stop_after || self.fading {
            None
        } else {
            self.playlist.neighbor(Step::Next, random, repeat)
        };
        let entry = next.and_then(|id| self.playlist.entry(id));
        let next = entry.map(|entry| (entry.id, self.crossfade(entry)));
        if self.following != Some(next) {
            self.following = Some(next);
            // Its album decides how it follows.
            if let Some(entry) = entry.filter(|entry| !entry.read) {
                self.reader.request(entry.id, &entry.path);
            }
            self.engine
                .follow(entry.zip(next).map(|(entry, (id, fade))| Next {
                    id,
                    path: entry.path.clone(),
                    fade,
                }));
        }
    }

    /// Between the current entry and `next`.
    pub(super) fn crossfade(&self, next: &Entry) -> Duration {
        let album = self
            .playlist
            .current()
            .is_some_and(|current| current.same_album(next));
        if album && !self.config.crossfade_albums {
            return Duration::ZERO;
        }
        Duration::from_secs(self.config.crossfade.into())
    }

    pub(super) fn pause(&mut self, paused: bool) {
        self.engine.pause(paused);
        self.playback = if paused {
            Playback::Paused
        } else {
            Playback::Playing
        };
    }

    pub(super) fn stop(&mut self) {
        self.engine.stop();
        self.playlist.set_playing(None);
        self.playback = Playback::Stopped;
        self.stop_after = false;
        self.fading = false;
        self.failures = 0;
        self.seeking = None;
        self.visualizer.clear();
    }

    pub(super) fn fade_out(&mut self) {
        match self.playback {
            Playback::Playing => {
                self.fading = true;
                self.engine.fade_out();
            }
            // Nothing is heard.
            Playback::Paused => self.stop(),
            Playback::Stopped => {}
        }
    }

    /// The current file does not play anymore.
    pub(super) fn ended(&mut self) {
        if self.stop_after || self.fading {
            self.stop();
        } else {
            self.go(Step::Next);
        }
    }

    pub(super) fn go(&mut self, step: Step) {
        let (random, repeat) = (self.config.shuffle, self.config.repeat);
        if let Some(id) = self.playlist.neighbor(step, random, repeat) {
            self.go_to(id);
        } else if step == Step::Next && self.playback != Playback::Stopped {
            self.stop();
        }
    }

    /// Plays an entry, or only chooses it when nothing plays.
    pub(super) fn go_to(&mut self, id: u64) {
        if self.playback == Playback::Stopped {
            self.playlist.set_current(id);
            self.metadata = Metadata::default();
            self.reveal_current();
        } else {
            self.play(id);
        }
    }

    pub(super) fn failed(&mut self, error: &str) {
        if !self.offer_plugin(error) {
            self.cannot_play(error);
        }
    }

    pub(super) fn cannot_play(&mut self, error: &str) {
        let no_bank = self.i18n.text("display-no-bank");
        let lost = self.i18n.text("display-lost");
        let empty = self.i18n.text("display-empty-list");
        let hls = self.i18n.text("display-hls");
        let error = match error {
            bank::NONE => &no_bank,
            stream::LOST => &lost,
            stream::EMPTY => &empty,
            stream::HLS => &hls,
            _ => error,
        };
        let file = self.playlist.current().map(|entry| entry.title.clone());
        let values = [("file", file.as_deref().unwrap_or("")), ("error", error)];
        self.show(self.i18n.format("display-cannot-play", &values));
        self.failures += 1;
        // Goes on with the next file, unless none of them plays.
        if self.failures < self.playlist.entries().len() {
            self.ended();
        } else {
            self.stop();
        }
    }

    /// Duration of the current file in seconds.
    pub(super) fn duration(&self) -> Option<u64> {
        // Nothing seeks in a stream.
        let current = self.playlist.current()?;
        if is_address(&current.path) {
            return None;
        }
        self.metadata
            .seconds
            .or(current.seconds)
            .filter(|seconds| *seconds > 0)
    }

    pub(super) fn seek(&mut self, seconds: f32) {
        if self.playback == Playback::Stopped {
            return;
        }
        let end = self.duration().map_or(f32::MAX, |d| d as f32);
        let position = Duration::from_secs_f32(seconds.clamp(0.0, end.min(1e6)));
        self.engine.seek(position);
    }

    pub(super) fn apply_sound(&self) {
        self.engine
            .set_volume(self.config.volume, self.config.balance);
        self.engine.set_equalizer(self.config.equalizer.settings());
        self.engine.set_replay_gain(self.config.replay_gain);
    }

    /// The song that plays goes on with this sound bank.
    pub(super) fn set_bank(&mut self, path: Option<PathBuf>) {
        bank::choose(path.clone());
        self.config.sound_bank = path;
        if self.playback == Playback::Playing
            && !self.fading
            && let Some(entry) = self.playlist.current()
            && decoders::plays_with_a_bank(&entry.path)
        {
            let position = self.engine.position();
            self.engine.play(entry.id, &entry.path);
            self.engine.seek(position);
            self.following = None;
        }
    }

    /// What plays keeps the duration that it had.
    pub(super) fn set_song_lengths(&mut self) {
        lengths::choose(self.config.song_lengths());
        for entry in self.playlist.entries() {
            if decoders::has_songs(&entry.path) {
                self.reader.request(entry.id, &entry.path);
            }
        }
    }
}
