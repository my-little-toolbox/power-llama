//! The windows about the program and its updates, and those that ask for a text.

use std::path::PathBuf;
use std::time::{Duration, Instant};

use eframe::egui::{self, RichText, Vec2};

use super::command::Command;
use super::window::{self, Look};
use super::{App, ICON, NAME, splash};
use crate::audio::stream::is_address;
use crate::render::main_window::Playback;
use crate::render::{duration_text, read_duration};
use crate::update::State;
use crate::update::release::REPOSITORY;

/// The window that asks for a time in the current file.
#[derive(Default)]
pub struct Jump {
    window: window::Window,
    text: String,
    /// The text was selected: typing replaces it.
    ready: bool,
}

/// The window that asks for the path of an entry of the playlist.
pub struct Editor {
    window: window::Window,
    id: u64,
    text: String,
    /// What the text was: a path that is not Unicode stays as it is when nothing changes.
    before: String,
    ready: bool,
}

/// The window that asks for an address on the Internet.
pub struct Address {
    window: window::Window,
    text: String,
    ready: bool,
    /// Replaces the playlist and plays, or else is added to it.
    plays: bool,
    /// The text is not an address.
    wrong: bool,
}

/// Lets the fields of a window paste. See `input::ClipboardKeys`: eframe only pastes in the main
/// window.
pub(super) struct Paste(Vec<egui::Event>);

impl Paste {
    pub fn new(ctx: &egui::Context) -> Self {
        let is_paste = |event: &&egui::Event| matches!(event, egui::Event::Paste(_));
        let pasted = ctx.input(|input| input.events.iter().filter(is_paste).cloned().collect());
        // It comes a few pictures after the key, also when nothing plays.
        let asked: Option<Instant> = ctx.data(|data| data.get_temp(Self::asked()));
        if asked.is_some_and(|asked| asked.elapsed() < Duration::from_secs(1)) {
            ctx.request_repaint_after(Duration::from_millis(50));
        }
        Self(pasted)
    }

    /// Where egui keeps when the last one was asked.
    fn asked() -> egui::Id {
        egui::Id::unique("paste asked")
    }

    /// Before the fields of the window that has the keyboard.
    pub fn give(&mut self, ui: &egui::Ui) {
        if !ui.input(|input| input.focused) {
            return;
        }
        let paste = egui::KeyboardShortcut::new(egui::Modifiers::COMMAND, egui::Key::V);
        if ui.input_mut(|input| input.consume_shortcut(&paste)) {
            ui.data_mut(|data| data.insert_temp(Self::asked(), Instant::now()));
            let paste = egui::ViewportCommand::RequestPaste;
            ui.ctx().send_viewport_cmd_to(egui::ViewportId::ROOT, paste);
        }
        ui.input_mut(|input| input.events.append(&mut self.0));
    }
}

/// A field that keeps the keyboard. Its text is selected at first: typing replaces it.
pub(super) fn only_field(ui: &mut egui::Ui, text: &mut String, width: f32, ready: &mut bool) {
    let mut field = egui::TextEdit::singleline(text)
        .desired_width(width)
        .show(ui);
    if !*ready {
        let all = egui::text::CCursorRange::select_all(&field.galley);
        field.state.cursor.set_char_range(Some(all));
        field.state.store(ui.ctx(), field.response.id);
        *ready = true;
    }
    field.response.request_focus();
}

/// `https://` may be left out. `None` when it cannot be an address.
fn read_address(text: &str) -> Option<PathBuf> {
    let text = text.trim();
    let text = if text.contains("://") {
        text.to_owned()
    } else {
        format!("https://{text}")
    };
    let is_wrong = text.contains(|c: char| c.is_whitespace() || c.is_control());
    let address = PathBuf::from(text);
    (!is_wrong && is_address(&address)).then_some(address)
}

impl App {
    pub(super) fn show_dialogs(&mut self, ctx: &egui::Context) {
        self.show_about(ctx);
        self.show_info(ctx);
        self.show_jump(ctx);
        self.show_editor(ctx);
        self.show_address(ctx);
        self.show_offer(ctx);
        self.show_question(ctx);
        self.show_search(ctx);
        self.show_source(ctx);
        self.show_browser(ctx);
        self.show_bookmarks(ctx);
        self.show_presets(ctx);
        self.show_preferences(ctx);
    }

    fn show_about(&mut self, ctx: &egui::Context) {
        let Some(mut window) = self.about.take() else {
            return;
        };
        let look = self.look(ctx);
        let picture = self
            .about_picture
            .get_or_insert_with(|| splash::load(ctx, "about", ICON))
            .id();
        let mut command = None;
        let mut height = self.about_height;
        let title = self.i18n.text("about-title");
        let frame = ("about", title.as_str(), Vec2::new(330.0, self.about_height));
        let open = window::show(ctx, &look, &mut window, frame, |ui| {
            ui.vertical_centered(|ui| {
                ui.add_space(12.0);
                ui.image((picture, Vec2::splat(128.0)));
                ui.add_space(20.0);
                let version = env!("CARGO_PKG_VERSION");
                ui.label(
                    RichText::new(format!("{NAME} {version}"))
                        .size(20.0)
                        .strong(),
                );
                ui.label(self.i18n.text("about-description"));
                ui.hyperlink(REPOSITORY);
                ui.add_space(8.0);
                ui.separator();
                ui.add_space(8.0);
                command = self.show_update(ui, &look);
            });
            height = ui.min_rect().height();
        });
        if height != self.about_height {
            self.about_height = height;
            ctx.request_repaint();
        }
        self.about = open.then_some(window);
        if let Some(command) = command {
            self.execute(ctx, command);
        }
    }

    fn show_update(&self, ui: &mut egui::Ui, look: &Look) -> Option<Command> {
        let text = |key: &str| self.i18n.text(key);
        let check = |ui: &mut egui::Ui| {
            look.button(ui, &text("update-check"))
                .then_some(Command::CheckUpdates)
        };
        match self.updater.state() {
            State::Idle => return check(ui),
            State::Checking => _ = ui.label(text("update-checking")),
            State::UpToDate => {
                ui.label(text("update-up-to-date"));
                return check(ui);
            }
            State::NoRelease => {
                ui.label(text("update-none"));
                return check(ui);
            }
            State::Available(release) => {
                let version = [("version", release.version.as_str())];
                ui.label(self.i18n.format("update-available", &version));
                if release.package.is_some() {
                    if look.button(ui, &text("update-install")) {
                        return Some(Command::InstallUpdate(release));
                    }
                } else if look.button(ui, &text("update-page")) {
                    return Some(Command::OpenPage(release.page()));
                }
            }
            State::Downloading(version, percent) => {
                let values = [
                    ("version", version.as_str()),
                    ("percent", &percent.to_string()),
                ];
                ui.label(self.i18n.format("update-downloading", &values));
                ui.add(egui::ProgressBar::new(f32::from(percent) / 100.0));
            }
            State::Installed(version) => {
                ui.label(
                    self.i18n
                        .format("update-installed", &[("version", &version)]),
                );
                if look.button(ui, &text("update-restart")) {
                    return Some(Command::Restart);
                }
            }
            State::Failed(error) => {
                let error = self.i18n.explain(&error.message());
                ui.label(self.i18n.format("update-failed", &[("error", &error)]));
                return check(ui);
            }
        }
        None
    }

    pub(super) fn open_jump(&mut self) {
        if self.playback != Playback::Stopped {
            self.jump = Some(Jump {
                text: duration_text(self.engine.position().as_secs()),
                ..Jump::default()
            });
        }
    }

    fn show_jump(&mut self, ctx: &egui::Context) {
        let Some(mut jump) = self.jump.take() else {
            return;
        };
        if self.playback == Playback::Stopped {
            return;
        }
        let look = self.look(ctx);
        let title = self.i18n.text("jump-title");
        let frame = ("jump", title.as_str(), Vec2::new(250.0, 60.0));
        let duration = self.duration();
        let (mut go, mut cancel) = (false, false);
        let mut paste = Paste::new(ctx);
        let Jump {
            window,
            text,
            ready,
        } = &mut jump;
        let open = window::show(ctx, &look, window, frame, |ui| {
            paste.give(ui);
            go = ui.input(|input| input.key_pressed(egui::Key::Enter));
            ui.horizontal(|ui| {
                ui.label(self.i18n.text("jump-time"));
                only_field(ui, text, 70.0, ready);
                if let Some(duration) = duration {
                    ui.label(format!("/ {}", duration_text(duration)));
                }
            });
            ui.add_space(8.0);
            ui.horizontal(|ui| {
                go |= look.button(ui, &self.i18n.text("jump-go"));
                cancel = look.button(ui, &self.i18n.text("jump-cancel"));
            });
        });
        // Stays open when there is no such time.
        let time = read_duration(text).filter(|time| duration.is_none_or(|end| *time <= end));
        if go && let Some(time) = time {
            self.seek(time as f32);
        } else if open && !cancel {
            self.jump = Some(jump);
        }
    }

    pub(super) fn open_address(&mut self, plays: bool) {
        self.address = Some(Address {
            window: window::Window::default(),
            text: "https://".to_owned(),
            ready: false,
            plays,
            wrong: false,
        });
    }

    fn show_address(&mut self, ctx: &egui::Context) {
        let Some(mut address) = self.address.take() else {
            return;
        };
        let look = self.look(ctx);
        let (title, action) = if address.plays {
            ("address-play-title", "address-play")
        } else {
            ("address-add-title", "address-add")
        };
        let title = self.i18n.text(title);
        let frame = ("address", title.as_str(), Vec2::new(480.0, 100.0));
        let (mut done, mut cancel) = (false, false);
        let mut paste = Paste::new(ctx);
        let Address {
            window,
            text,
            ready,
            wrong,
            ..
        } = &mut address;
        let open = window::show(ctx, &look, window, frame, |ui| {
            paste.give(ui);
            done = ui.input(|input| input.key_pressed(egui::Key::Enter));
            ui.label(self.i18n.text("address-text"));
            only_field(ui, text, f32::INFINITY, ready);
            ui.label(if *wrong {
                self.i18n.text("address-wrong")
            } else {
                String::new()
            });
            ui.horizontal(|ui| {
                done |= look.button(ui, &self.i18n.text(action));
                cancel = look.button(ui, &self.i18n.text("jump-cancel"));
            });
        });
        if done && let Some(path) = read_address(&address.text) {
            if address.plays {
                self.open(&[path]);
            } else {
                self.add(&[path]);
            }
        } else if open && !cancel {
            // Until the text is right.
            address.wrong = (address.wrong || done) && read_address(&address.text).is_none();
            self.address = Some(address);
        }
    }

    /// For the first selected entry, or else the current one.
    pub(super) fn open_editor(&mut self) {
        let entry = self.playlist.selected().or(self.playlist.current());
        self.editor = entry.map(|entry| {
            let text = entry.path.to_string_lossy().into_owned();
            Editor {
                window: window::Window::default(),
                id: entry.id,
                before: text.clone(),
                text,
                ready: false,
            }
        });
    }

    fn show_editor(&mut self, ctx: &egui::Context) {
        let Some(mut editor) = self.editor.take() else {
            return;
        };
        let look = self.look(ctx);
        let title = self.i18n.text("editor-title");
        let frame = ("editor", title.as_str(), Vec2::new(480.0, 80.0));
        let (mut save, mut cancel) = (false, false);
        let mut paste = Paste::new(ctx);
        let Editor {
            window,
            text,
            ready,
            ..
        } = &mut editor;
        let open = window::show(ctx, &look, window, frame, |ui| {
            paste.give(ui);
            save = ui.input(|input| input.key_pressed(egui::Key::Enter));
            ui.label(self.i18n.text("editor-path"));
            only_field(ui, text, f32::INFINITY, ready);
            ui.add_space(8.0);
            ui.horizontal(|ui| {
                save |= look.button(ui, &self.i18n.text("editor-save"));
                cancel = look.button(ui, &self.i18n.text("jump-cancel"));
            });
        });
        // An empty path is not one: the window stays open.
        if save && !editor.text.trim().is_empty() {
            if editor.text != editor.before {
                let path = PathBuf::from(editor.text);
                self.execute(ctx, Command::SetPath(editor.id, path));
            }
        } else if open && !cancel {
            self.editor = Some(editor);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_addresses() {
        let read = |text| read_address(text).map(|path| path.to_string_lossy().into_owned());
        let some = |text: &str| Some(text.to_owned());
        assert_eq!(read(" http://a:8000/b \n"), some("http://a:8000/b"));
        assert_eq!(
            read("radio.example/live"),
            some("https://radio.example/live")
        );
        for wrong in ["", "https://", "mms://a/b", "two words"] {
            assert_eq!(read(wrong), None, "{wrong}");
        }
    }
}
