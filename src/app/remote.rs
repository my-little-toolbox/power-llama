//! What comes from outside of the windows: other launches of the program, the desktop.

use eframe::egui::{self, ViewportCommand, ViewportId};

use super::App;
use super::command::Command;
use crate::instance::{Action, Request};
use crate::render::main_window::Playback;

impl App {
    /// What other launches of the program were asked.
    pub(super) fn poll_requests(&mut self, ctx: &egui::Context) {
        while let Some(mut request) = self.instance.next() {
            if request == Request::default() {
                request.actions.push(Action::Raise);
            }
            self.receive(ctx, &request);
        }
    }

    pub(super) fn receive(&mut self, ctx: &egui::Context, request: &Request) {
        let (skins, music): (Vec<_>, Vec<_>) = request
            .paths()
            .into_iter()
            .partition(|path| crate::config::is_skin(path));
        if let Some(skin) = skins.first() {
            self.load_skin(skin);
        }
        if !music.is_empty() {
            if request.add {
                self.add(&music);
            } else {
                self.open(&music);
            }
        }
        for action in &request.actions {
            self.act(ctx, *action);
        }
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

pub(super) fn raise(ctx: &egui::Context) {
    for command in [ViewportCommand::Minimized(false), ViewportCommand::Focus] {
        ctx.send_viewport_cmd_to(ViewportId::ROOT, command);
    }
}
