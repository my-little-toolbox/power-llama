//! What comes from outside of the windows: other launches of the program, the desktop.

use std::time::Duration;

use eframe::egui::{self, ViewportCommand, ViewportId};

use super::App;
use super::command::Command;
use super::shape::Handles;
use crate::audio::stream::is_address;
use crate::instance::{Action, Request};
use crate::media::{self, Controls, Now, Order, State, Track};
use crate::render::main_window::Playback;
use crate::theme::package::is_theme;
use crate::{desktop, link};

impl App {
    /// What other launches of the program were asked.
    pub(super) fn poll_requests(&mut self, ctx: &egui::Context) {
        while let Some(mut request) = self.instance.next() {
            if request == Request::default() {
                request.actions.push(Action::Raise);
            }
            self.receive(ctx, &request);
        }
        let files = desktop::take_opened();
        if !files.is_empty() {
            let request = Request {
                files: files.into_iter().map(link::opened).collect(),
                ..Request::default()
            };
            self.receive(ctx, &request);
        }
        self.poll_downloads();
    }

    pub(super) fn receive(&mut self, ctx: &egui::Context, request: &Request) {
        let (links, paths): (Vec<_>, Vec<_>) = request
            .paths()
            .into_iter()
            .partition(|path| link::is_link(path.as_os_str()));
        for link in links {
            self.open_link(ctx, &link.to_string_lossy());
        }
        let paths = self.install_plugins(paths);
        let (skins, music): (Vec<_>, Vec<_>) = paths
            .into_iter()
            .partition(|path| crate::config::is_skin(path) || is_theme(path));
        self.take_look(ctx, &skins);
        if !music.is_empty() {
            if request.add {
                self.add(&music);
            } else {
                self.open(&music);
            }
        }
        if let Some(coming) = self.coming.back_mut() {
            return coming.actions.extend(&request.actions);
        }
        for action in &request.actions {
            self.act(ctx, *action);
        }
    }

    /// What the desktop asks, and what it shows of the player.
    pub(super) fn update_media(&mut self, ctx: &egui::Context) {
        if self.media.is_none()
            && let Some(handles) = self.handles
        {
            let wake = ctx.clone();
            let window = window_of(handles);
            self.media = Some(Controls::new(window, move || wake.request_repaint()));
        }
        while let Some(order) = self.media.as_ref().and_then(Controls::next) {
            self.obey(ctx, order);
        }
        let (now, position) = (self.now(), self.engine.position());
        if let Some(media) = &mut self.media {
            media.update(now, position);
        }
    }

    fn now(&self) -> Now {
        let state = match self.playback {
            Playback::Stopped => State::Stopped,
            Playback::Playing => State::Playing,
            Playback::Paused => State::Paused,
        };
        let track = self.playlist.current().map(|entry| {
            let said = (!is_address(&entry.path)).then_some(&self.metadata);
            let title = said.and_then(|said| said.title.clone());
            Track {
                id: entry.id,
                title: title.unwrap_or_else(|| self.playlist.title(entry)),
                artist: said.and_then(|said| said.artist.clone()),
                album: said.and_then(|said| said.album.clone()),
                duration: self.duration().map(Duration::from_secs),
                address: media::address(&entry.path),
            }
        });
        Now {
            state,
            track,
            volume: self.config.volume,
            shuffle: self.config.shuffle,
            repeat: self.config.repeat,
            ready: !self.playlist.entries().is_empty(),
        }
    }

    pub(super) fn obey(&mut self, ctx: &egui::Context, order: Order) {
        let command = match order {
            Order::Act(action) => return self.act(ctx, action),
            Order::SeekBy(seconds) => Command::SeekBy(seconds),
            Order::SeekTo(seconds) => Command::SeekTo(seconds),
            Order::SetVolume(volume) => Command::ChangeVolume(volume - self.config.volume),
            Order::VolumeBy(change) => Command::ChangeVolume(change),
            Order::ShowOrHide => return self.show_or_hide(ctx),
            Order::SetShuffle(on) if on == self.config.shuffle => return,
            Order::SetShuffle(_) => Command::ToggleShuffle,
            Order::SetRepeat(on) if on == self.config.repeat => return,
            Order::SetRepeat(_) => Command::ToggleRepeat,
            Order::Open(path) => {
                let files = vec![path.into_os_string()];
                let request = Request {
                    files,
                    ..Request::default()
                };
                return self.receive(ctx, &request);
            }
            Order::Quit => Command::Exit,
        };
        self.execute(ctx, command);
    }

    pub(super) fn act(&mut self, ctx: &egui::Context, action: Action) {
        let playing = self.playback == Playback::Playing;
        let command = match action {
            Action::Play if playing => return,
            Action::Play => Command::Play,
            Action::Pause if !playing => return,
            Action::PlayPause if !playing => Command::Play,
            Action::Pause | Action::PlayPause => Command::Pause,
            Action::Stop => Command::Stop,
            Action::Next => Command::Next,
            Action::Previous => Command::Previous,
            Action::Raise => Command::Raise,
        };
        self.execute(ctx, command);
    }
}

/// Only Windows needs it.
fn window_of(handles: Handles) -> *mut std::ffi::c_void {
    match handles.window {
        raw_window_handle::RawWindowHandle::Win32(window) => window.hwnd.get() as _,
        _ => std::ptr::null_mut(),
    }
}

impl App {
    pub(super) fn raise(&mut self, ctx: &egui::Context) {
        self.hidden = false;
        for command in [
            // It may have been hidden: see `App::minimize`.
            ViewportCommand::Visible(true),
            ViewportCommand::Minimized(false),
            ViewportCommand::Focus,
        ] {
            ctx.send_viewport_cmd_to(ViewportId::ROOT, command);
        }
    }
}
