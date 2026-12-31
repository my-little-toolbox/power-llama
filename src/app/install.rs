//! What `power-llama://` links give to install, and the window that asks before anything from elsewhere is
//! downloaded.

use std::sync::mpsc::{Receiver, TryRecvError};
use std::time::{Duration, Instant};

use eframe::egui::{self, Key, RichText, ScrollArea, Vec2, ViewportCommand};

use super::App;
use super::window::{self, Look};
use crate::link::{self, Content, Error, Target};
use crate::update;

/// The window comes in front once the others are in place.
const SETTLING: Duration = Duration::from_millis(300);
/// A page can open links by itself: the others wait for the user to ask again.
const MOST_DOWNLOADS: usize = 4;

/// What is not ours, until the user answers.
pub(super) struct Question {
    window: window::Window,
    target: Target,
    opened: Instant,
    raised: bool,
}

pub(super) struct Download {
    target: Target,
    content: Receiver<Result<Content, Error>>,
}

impl App {
    pub(super) fn open_link(&mut self, ctx: &egui::Context, link: &str) {
        let Some(target) = Target::read(link) else {
            return self.show(self.i18n.text("display-link-wrong"));
        };
        if target.is_ours() {
            return self.download(ctx, target);
        }
        // Another link never changes what is asked: the user may be about to answer.
        if self.question.is_none() {
            self.question = Some(Question {
                window: window::Window::default(),
                target,
                opened: Instant::now(),
                raised: false,
            });
        }
    }

    fn download(&mut self, ctx: &egui::Context, target: Target) {
        let is_known = self.downloads.iter().any(|known| known.target == target);
        if is_known || self.downloads.len() >= MOST_DOWNLOADS {
            return;
        }
        let site = [("site", target.site())];
        self.show(self.i18n.format("display-link-downloading", &site));
        let ctx = ctx.clone();
        let content = link::receive(&target, move || ctx.request_repaint());
        self.downloads.push(Download { target, content });
    }

    /// Installs what has come.
    pub(super) fn poll_downloads(&mut self) {
        let mut waiting = Vec::new();
        for download in std::mem::take(&mut self.downloads) {
            match download.content.try_recv() {
                Ok(content) => self.downloaded(&download.target, content),
                Err(TryRecvError::Empty) => waiting.push(download),
                Err(TryRecvError::Disconnected) => {}
            }
        }
        self.downloads = waiting;
    }

    fn downloaded(&mut self, target: &Target, content: Result<Content, Error>) {
        let error = match content {
            Ok(Content::Plugin(bytes)) => {
                let added = self.plugins.add(&bytes);
                return self.plugin_added(added);
            }
            Ok(Content::Skin(name, bytes)) => match self.folders.add_skin(&name, &bytes) {
                Ok(path) => return self.load_skin(&path),
                Err(error) => {
                    let error = error.to_string();
                    let error = [("error", &*error)];
                    return self.show(self.i18n.format("display-cannot-save", &error));
                }
            },
            Err(Error::Unknown) => self.i18n.text("link-unknown"),
            Err(Error::Download(update::Error::Status(code))) => {
                let code = code.to_string();
                self.i18n.format("link-status", &[("code", &code)])
            }
            Err(Error::Download(error)) => error.message().1,
        };
        let values = [("site", target.site()), ("error", &*error)];
        self.show(self.i18n.format("display-link-failed", &values));
    }

    pub(super) fn show_question(&mut self, ctx: &egui::Context) {
        let Some(mut question) = self.question.take() else {
            return;
        };
        let look = self.look(ctx);
        let title = self.i18n.text("link-title");
        let frame = ("link", title.as_str(), Vec2::new(420.0, 190.0));
        let mut window = std::mem::take(&mut question.window);
        let (mut accept, mut refuse) = (false, false);
        let open = window::show(ctx, &look, &mut window, frame, |ui| {
            if !question.raised && question.opened.elapsed() >= SETTLING {
                question.raised = true;
                ui.ctx().send_viewport_cmd(ViewportCommand::Focus);
            } else if !question.raised {
                ui.ctx().request_repaint_after(SETTLING);
            }
            (accept, refuse) = self.question_content(ui, &look, &question.target);
        });
        question.window = window;
        if refuse || !open {
            return;
        }
        if accept {
            return self.download(ctx, question.target);
        }
        self.question = Some(question);
    }

    /// Returns whether the user accepts, and refuses.
    fn question_content(&self, ui: &mut egui::Ui, look: &Look, target: &Target) -> (bool, bool) {
        let text = |key: &str| self.i18n.text(key);
        ui.label(text("link-text"));
        ui.add_space(6.0);
        ui.label(RichText::new(target.site()).size(16.0).strong());
        let mut room = ui.available_rect_before_wrap();
        room.max.y -= look.button_height(ui) + 10.0;
        let mut inside = ui.new_child(egui::UiBuilder::new().max_rect(room));
        let scroll = ScrollArea::vertical().auto_shrink(false);
        scroll.show(&mut inside, |ui| {
            ui.add(egui::Label::new(target.address()).wrap_mode(egui::TextWrapMode::Wrap));
        });
        ui.advance_cursor_after_rect(room);
        ui.horizontal(|ui| {
            // Enter only accepts from the button that says so, once it is chosen with Tab.
            let is_chosen = ui.ctx().memory(|memory| memory.focused().is_some());
            let enter = !is_chosen && ui.input(|input| input.key_pressed(Key::Enter));
            let cancel = look.button(ui, &text("link-cancel"));
            (look.button(ui, &text("link-install")), cancel || enter)
        })
        .inner
    }
}
