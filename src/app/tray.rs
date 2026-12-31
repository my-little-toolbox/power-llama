//! The icon in the notification area, and the place of the window in the taskbar.

use eframe::egui::{self, ViewportCommand, ViewportId};

use super::{App, NAME};
use crate::config::Place;
use crate::instance::Action;
use crate::media::Order;
use crate::render::main_window::Playback;
use crate::tray::{Face, Line, Status, Tray};

/// Of a title in the menu, in characters.
const LONGEST: usize = 50;

impl App {
    pub(super) fn set_place(&mut self, place: Place) {
        self.config.place = place;
        self.tray_asked = place != Place::Taskbar;
    }

    pub(super) fn update_tray(&mut self, ctx: &egui::Context) {
        if self.config.place == Place::Taskbar {
            self.tray = None;
            return;
        }
        let face = self.face();
        let tray = self.tray.get_or_insert_with(|| {
            let wake = ctx.clone();
            Tray::new(face.clone(), move || wake.request_repaint())
        });
        tray.update(face);
        let status = tray.status();
        let orders: Vec<_> = std::iter::from_fn(|| tray.next()).collect();
        for order in orders {
            self.obey(ctx, order);
        }
        match status {
            Status::Waiting => {}
            Status::Shown => self.tray_asked = false,
            Status::Absent => {
                if std::mem::take(&mut self.tray_asked) {
                    self.show(self.i18n.text("display-no-tray"));
                }
                // Nothing else could show it again.
                if self.out_of_taskbar {
                    self.raise(ctx);
                }
            }
        }
    }

    fn face(&self) -> Face {
        let text = |key: &str| self.i18n.text(key);
        let title = self.playlist.current().map(|e| self.playlist.title(e));
        let act = |key, action| Line::Action(text(key), Order::Act(action));
        let play = if self.playback == Playback::Playing {
            "menu-pause"
        } else {
            "menu-play"
        };
        let short = |title: &String| match title.char_indices().nth(LONGEST) {
            Some((end, _)) => format!("{}...", title[..end].trim_end()),
            None => title.clone(),
        };
        let mut menu = Vec::new();
        if let Some(title) = &title {
            menu.extend([Line::Title(short(title)), Line::Separator]);
        }
        menu.extend([
            act(play, Action::PlayPause),
            act("menu-stop", Action::Stop),
            act("menu-previous", Action::Previous),
            act("menu-next", Action::Next),
            Line::Separator,
            Line::Action(text("menu-show-or-hide"), Order::ShowOrHide),
            Line::Action(text("menu-exit"), Order::Quit),
        ]);
        Face {
            tip: title.unwrap_or_else(|| NAME.to_owned()),
            menu,
        }
    }

    pub(super) fn show_or_hide(&mut self, ctx: &egui::Context) {
        if self.is_minimized(ctx) {
            self.raise(ctx);
        } else {
            self.minimize(ctx);
        }
    }

    /// Or hidden.
    pub(super) fn is_minimized(&self, ctx: &egui::Context) -> bool {
        let minimized = ctx.input_for(ViewportId::ROOT, |input| input.viewport().minimized);
        self.hidden || minimized == Some(true)
    }

    pub(super) fn minimize(&mut self, ctx: &egui::Context) {
        // Out of the taskbar, a minimized window leaves its title on the desktop of Windows, and its
        // picture in the Dock of macOS.
        self.hidden = self.out_of_taskbar && cfg!(not(target_os = "linux"));
        let command = if self.hidden {
            ViewportCommand::Visible(false)
        } else {
            ViewportCommand::Minimized(true)
        };
        ctx.send_viewport_cmd_to(ViewportId::ROOT, command);
    }

    /// The window only leaves the taskbar for an icon that can be seen.
    pub(super) fn update_taskbar(&mut self, frame: &eframe::Frame) {
        let shown = self.tray.as_ref().map(Tray::status) == Some(Status::Shown);
        let out = shown && self.config.place == Place::Tray;
        if out != self.out_of_taskbar
            && let Some(handles) = self.handles
        {
            self.out_of_taskbar = out;
            handles.set_in_taskbar(frame, !out);
        }
    }
}
