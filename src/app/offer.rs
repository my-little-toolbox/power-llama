//! The window that offers the plugin of a file that nothing plays. A plugin that was refused is not offered
//! again until the next launch: once is enough for a whole playlist.

use std::time::{Duration, Instant};

use eframe::egui::{self, Event, Key, RichText, Vec2, ViewportCommand};

use super::window::{self, Look};
use super::{App, Playback};
use crate::audio::song;
use crate::plugins::{Job, Known};

/// Nobody asked for this window: it comes in front once the others are in place.
const SETTLING: Duration = Duration::from_millis(300);

pub struct Offer {
    window: window::Window,
    /// Identifier of the plugin.
    plugin: String,
    /// The entry of the playlist that waits for it.
    entry: u64,
    file: String,
    /// Why the file does not play.
    error: String,
    accepted: bool,
    opened: Instant,
    raised: bool,
}

impl App {
    /// Whether a plugin would play the current file: the player waits for the answer of the user.
    pub(super) fn offer_plugin(&mut self, error: &str) -> bool {
        let Some(entry) = self.playlist.current() else {
            return false;
        };
        let (id, path) = (entry.id, song::file(&entry.path).to_owned());
        let file = path.file_name().unwrap_or(path.as_os_str());
        let file = file.to_string_lossy().into_owned();
        let Some(plugin) = self.plugins.which_plays(&path) else {
            return false;
        };
        let plugin = plugin.description;
        let is_used = |id: &str| {
            let mut used = self.plugins_in_use().into_iter();
            used.any(|used| used.description.id == id)
        };
        if !plugin.fits() || self.declined.contains(&plugin.id) || is_used(&plugin.id) {
            return false;
        }
        self.stop();
        self.offer = Some(Offer {
            window: window::Window::default(),
            plugin: plugin.id,
            entry: id,
            file,
            error: error.to_owned(),
            accepted: false,
            opened: Instant::now(),
            raised: false,
        });
        true
    }

    /// Plays the file once its plugin is there.
    pub(super) fn follow_offer(&mut self) {
        let Some(offer) = &self.offer else {
            return;
        };
        let mut used = self.plugins_in_use().into_iter();
        if !used.any(|used| used.description.id == offer.plugin) {
            // The user went on with another file, whose plugin may be another one.
            if !offer.accepted && !self.is_waiting(offer.entry) {
                self.offer = None;
            }
            return;
        }
        let entry = offer.entry;
        self.offer = None;
        if self.is_waiting(entry) {
            self.play(entry);
        }
    }

    /// The user did not play something else meanwhile.
    fn is_waiting(&self, entry: u64) -> bool {
        let current = self.playlist.current();
        self.playback == Playback::Stopped && current.is_some_and(|current| current.id == entry)
    }

    pub(super) fn show_offer(&mut self, ctx: &egui::Context) {
        let Some(mut offer) = self.offer.take() else {
            return;
        };
        let known = self.plugins.known();
        let known = known.into_iter().find(|p| p.description.id == offer.plugin);
        let Some(plugin) = known else {
            return;
        };
        let look = self.look(ctx);
        let title = self.i18n.text("offer-title");
        let frame = ("offer", title.as_str(), Vec2::new(380.0, 140.0));
        let mut window = std::mem::take(&mut offer.window);
        let (mut accept, mut refuse) = (false, false);
        let open = window::show(ctx, &look, &mut window, frame, |ui| {
            if !offer.raised && offer.opened.elapsed() >= SETTLING {
                offer.raised = true;
                ui.ctx().send_viewport_cmd(ViewportCommand::Focus);
            } else if !offer.raised {
                ui.ctx().request_repaint_after(SETTLING);
            }
            (accept, refuse) = self.offer_content(ui, &look, &offer, &plugin);
        });
        offer.window = window;
        if refuse || !open {
            self.declined.insert(offer.plugin);
            // After a yes, the download goes on, but the file no longer waits for it.
            if !offer.accepted && self.is_waiting(offer.entry) {
                // It was stopped for the question: the next file plays, as after any error.
                self.playback = Playback::Playing;
                self.cannot_play(&offer.error);
            }
            return;
        }
        if accept {
            offer.accepted = true;
            if plugin.installed {
                self.toggle_plugin(offer.plugin.clone());
            } else {
                self.config.plugins_off.remove(&offer.plugin);
                self.plugins.install(&offer.plugin);
            }
            ctx.request_repaint();
        }
        self.offer = Some(offer);
    }

    /// Returns whether the user accepts, and refuses.
    fn offer_content(
        &self,
        ui: &mut egui::Ui,
        look: &Look,
        offer: &Offer,
        plugin: &Known,
    ) -> (bool, bool) {
        let text = |key: &str| self.i18n.text(key);
        let (question, answer) = if plugin.installed {
            ("offer-text-off", "offer-use")
        } else {
            ("offer-text", "offer-install")
        };
        let file = [("file", offer.file.as_str())];
        ui.label(self.i18n.format(question, &file));
        ui.add_space(6.0);
        let texts = plugin.description.texts(&self.i18n.code());
        ui.label(RichText::new(texts.name).size(16.0).strong());
        ui.label(texts.description);
        ui.add_space(8.0);
        if let Some(Job::Downloading(percent)) = plugin.job {
            ui.add(egui::ProgressBar::new(f32::from(percent) / 100.0));
            return (false, false);
        }
        if let Some(Job::Failed(error)) = &plugin.job {
            let (key, detail) = error.message();
            let error = self.i18n.format(key, &[("detail", &detail)]);
            let error = [("error", error.as_str())];
            ui.label(self.i18n.format("prefs-plugin-failed", &error));
        }
        ui.horizontal(|ui| {
            // Not the key that is still down since it played the file.
            let is_enter = |event: &Event| {
                matches!(
                    event,
                    Event::Key {
                        key: Key::Enter,
                        pressed: true,
                        repeat: false,
                        ..
                    }
                )
            };
            let enter = ui.input(|input| input.events.iter().any(is_enter));
            let accept = look.button(ui, &text(answer)) || enter;
            (accept, look.button(ui, &text("offer-cancel")))
        })
        .inner
    }
}
