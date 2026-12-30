//! The windows about the program, its updates, and the current file.

use std::path::PathBuf;
use std::time::Duration;

use eframe::egui::{self, RichText, Vec2};

use super::command::Command;
use super::window::{self, Look};
use super::{App, NAME, splash};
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

/// Lets the fields of a window paste. See `input::ClipboardKeys`: eframe only pastes in the main
/// window.
pub(super) struct Paste(Vec<egui::Event>);

impl Paste {
    pub fn new(ctx: &egui::Context) -> Self {
        let is_paste = |event: &&egui::Event| matches!(event, egui::Event::Paste(_));
        let pasted = ctx.input(|input| input.events.iter().filter(is_paste).cloned().collect());
        // It comes a few pictures after the key, also when nothing plays.
        ctx.request_repaint_after(Duration::from_millis(50));
        Self(pasted)
    }

    /// Before the fields of the window that has the keyboard.
    pub fn give(&mut self, ui: &egui::Ui) {
        if !ui.input(|input| input.focused) {
            return;
        }
        let paste = egui::KeyboardShortcut::new(egui::Modifiers::COMMAND, egui::Key::V);
        if ui.input_mut(|input| input.consume_shortcut(&paste)) {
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

impl App {
    pub(super) fn show_dialogs(&mut self, ctx: &egui::Context) {
        self.show_about(ctx);
        self.show_info(ctx);
        self.show_jump(ctx);
        self.show_editor(ctx);
        self.show_search(ctx);
        self.show_browser(ctx);
    }

    fn show_about(&mut self, ctx: &egui::Context) {
        let Some(mut window) = self.about.take() else {
            return;
        };
        let look = self.look(ctx);
        let picture = self
            .about_picture
            .get_or_insert_with(|| splash::load(ctx, "about", splash::ABOUT_PICTURE))
            .id();
        let mut command = None;
        let title = self.i18n.text("about-title");
        let frame = ("about", title.as_str(), Vec2::new(380.0, 390.0));
        let open = window::show(ctx, &self.skin, &look, &mut window, frame, |ui| {
            ui.vertical_centered(|ui| {
                ui.image((picture, splash::ABOUT_SIZE));
                ui.add_space(8.0);
                let version = env!("CARGO_PKG_VERSION");
                ui.label(
                    RichText::new(format!("{NAME} {version}"))
                        .size(20.0)
                        .strong(),
                );
                ui.label(self.i18n.text("about-description"));
                ui.hyperlink(REPOSITORY);
                ui.add_space(4.0);
                ui.label(RichText::new(self.i18n.text("about-disclaimer")).weak());
                ui.add_space(8.0);
                ui.separator();
                ui.add_space(8.0);
                command = self.show_update(ui, &look);
            });
        });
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
                let (key, detail) = error.message();
                let error = self.i18n.format(key, &[("detail", &detail)]);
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
        let open = window::show(ctx, &self.skin, &look, window, frame, |ui| {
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
        let open = window::show(ctx, &self.skin, &look, window, frame, |ui| {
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

    fn show_info(&mut self, ctx: &egui::Context) {
        let Some(mut window) = self.info.take() else {
            return;
        };
        let look = self.look(ctx);
        let title = self.i18n.text("info-title");
        let names = !self.metadata.samples.is_empty() || !self.metadata.instruments.is_empty();
        let height = if names { 380.0 } else { 190.0 };
        let frame = ("info", title.as_str(), Vec2::new(440.0, height));
        let open = window::show(ctx, &self.skin, &look, &mut window, frame, |ui| match self
            .playlist
            .current()
        {
            None => _ = ui.label(self.i18n.text("info-none")),
            Some(entry) => {
                let metadata = &self.metadata;
                let number = |n: Option<u32>| n.map_or("?".to_owned(), |n| n.to_string());
                let format = [
                    ("kbps", number(metadata.kbps)),
                    ("hertz", number(metadata.hertz)),
                    ("channels", number(metadata.channels.map(u32::from))),
                ];
                let format = format.each_ref().map(|(key, value)| (*key, value.as_str()));
                let mut lines = vec![
                    ("info-file", entry.path.display().to_string()),
                    ("info-artist", metadata.artist.clone().unwrap_or_default()),
                    ("info-song", metadata.title.clone().unwrap_or_default()),
                    ("info-album", metadata.album.clone().unwrap_or_default()),
                    (
                        "info-duration",
                        self.duration().map(duration_text).unwrap_or_default(),
                    ),
                    (
                        "info-format",
                        self.i18n.format("info-format-value", &format),
                    ),
                ];
                for (key, names) in [
                    ("info-samples", &metadata.samples),
                    ("info-instruments", &metadata.instruments),
                ] {
                    if !names.is_empty() {
                        lines.push((key, names.join("\n")));
                    }
                }
                egui::ScrollArea::vertical().show(ui, |ui| {
                    egui::Grid::new("info").num_columns(2).show(ui, |ui| {
                        for (key, value) in lines {
                            let key = RichText::new(self.i18n.text(key)).strong();
                            let top = egui::Layout::top_down(egui::Align::Min);
                            ui.with_layout(top, |ui| ui.add(egui::Label::new(key).extend()));
                            ui.with_layout(top, |ui| ui.add(egui::Label::new(value).wrap()));
                            ui.end_row();
                        }
                    });
                });
            }
        });
        self.info = open.then_some(window);
    }
}
