//! The window about a file, which also changes its tags.

use std::path::PathBuf;
use std::sync::mpsc::{Receiver, channel};

use eframe::egui::{self, Key, RichText, Vec2};

use super::App;
use super::command::Command;
use super::dialogs::Paste;
use super::window::{self, Window};
use crate::playlist::metadata::{self, Metadata};
use crate::playlist::tags::{self, FIELDS, Texts};
use crate::render::duration_text;

/// Names of `FIELDS`.
const NAMES: [&str; FIELDS.len()] = [
    "info-artist",
    "info-song",
    "info-album",
    "info-date",
    "info-genre",
    "info-track",
    "info-comment",
];

/// What a thread found in the file.
struct Content {
    metadata: Metadata,
    /// `None`: it has no tags to change.
    texts: Option<Texts>,
}

enum Answer {
    Read(Box<Content>),
    Written(Result<(), String>),
}

pub struct Info {
    window: Window,
    /// Of the playlist.
    id: u64,
    path: PathBuf,
    /// Goes to the next file with the player, unless a text changed.
    follows: bool,
    content: Option<Box<Content>>,
    edited: Texts,
    /// The disk may be slow: a thread reads and writes.
    answer: Option<Receiver<Answer>>,
    saving: bool,
    error: Option<String>,
}

impl Info {
    fn is_edited(&self) -> bool {
        let texts = self.content.as_ref().and_then(|c| c.texts.as_ref());
        texts.is_some_and(|texts| *texts != self.edited)
    }

    fn ask(&mut self, ctx: &egui::Context, work: impl FnOnce() -> Answer + Send + 'static) {
        let (sender, receiver) = channel();
        self.answer = Some(receiver);
        let ctx = ctx.clone();
        std::thread::spawn(move || {
            let _ = sender.send(work());
            ctx.request_repaint();
        });
    }

    fn read(&mut self, ctx: &egui::Context) {
        let path = self.path.clone();
        self.ask(ctx, move || {
            Answer::Read(Box::new(Content {
                metadata: metadata::read(&path),
                texts: tags::read(&path),
            }))
        });
    }
}

impl App {
    /// About the selected entry when the keyboard is in the playlist, or else the current one.
    pub(super) fn open_info(&mut self, ctx: &egui::Context) {
        let in_playlist = self.active == super::Panel::Playlist;
        let selected = self.playlist.selected().filter(|_| in_playlist);
        let entry = selected.or(self.playlist.current());
        let mut info = Info {
            window: Window::default(),
            id: entry.map_or(0, |entry| entry.id),
            path: entry.map(|entry| entry.path.clone()).unwrap_or_default(),
            follows: selected.is_none(),
            content: None,
            edited: Texts::default(),
            answer: None,
            saving: false,
            error: None,
        };
        if entry.is_some() {
            info.read(ctx);
        }
        self.info = Some(info);
    }

    /// Follows the player, and takes what the thread did.
    fn update_info(&mut self, ctx: &egui::Context, info: &mut Info) {
        if let Some(answer) = info.answer.as_ref().and_then(|a| a.try_recv().ok()) {
            info.answer = None;
            match answer {
                Answer::Read(content) => {
                    info.edited = content.texts.clone().unwrap_or_default();
                    info.content = Some(content);
                }
                Answer::Written(result) => {
                    info.saving = false;
                    let written = result.is_ok();
                    info.error = result.err();
                    if written {
                        self.tags_changed(&info.path);
                        info.read(ctx);
                    }
                }
            }
        }
        if info.follows
            && !info.saving
            && !info.is_edited()
            && let Some(entry) = self.playlist.current()
            && (entry.id != info.id || entry.path != info.path)
        {
            info.id = entry.id;
            info.path.clone_from(&entry.path);
            info.content = None;
            info.error = None;
            info.read(ctx);
        }
    }

    /// Reads again the entries of a file.
    fn tags_changed(&mut self, path: &std::path::Path) {
        let entries = self.playlist.entries().iter();
        let ids: Vec<u64> = entries
            .filter(|entry| entry.path == path)
            .map(|entry| entry.id)
            .collect();
        for id in ids {
            self.playlist.forget_title(id);
            self.reader.request(id, path);
        }
        self.titles_changed = true;
    }

    pub(super) fn save_tags(&mut self, ctx: &egui::Context) {
        let Some(info) = &mut self.info else {
            return;
        };
        if info.answer.is_some() || !info.is_edited() {
            return;
        }
        if !tags::are_valid(&info.edited) {
            info.error = Some(self.i18n.text("info-not-valid"));
            return;
        }
        let Some(before) = info.content.as_ref().and_then(|c| c.texts.clone()) else {
            return;
        };
        let (path, after) = (info.path.clone(), info.edited.clone());
        info.error = None;
        info.saving = true;
        info.ask(ctx, move || {
            Answer::Written(tags::write(&path, &before, &after))
        });
    }

    pub(super) fn show_info(&mut self, ctx: &egui::Context) {
        let Some(mut info) = self.info.take() else {
            return;
        };
        self.update_info(ctx, &mut info);
        let look = self.look(ctx);
        let title = self.i18n.text("info-title");
        let content = info.content.as_deref();
        let height = match content {
            Some(content) if content.texts.is_some() => 340.0,
            Some(Content { metadata, .. })
                if !metadata.samples.is_empty() || !metadata.instruments.is_empty() =>
            {
                380.0
            }
            Some(content) if content.metadata.copyright.is_some() => 215.0,
            Some(_) => 190.0,
            // Most files have tags: the window keeps its size.
            None => 340.0,
        };
        let frame = ("info", title.as_str(), Vec2::new(440.0, height));
        let mut paste = Paste::new(ctx);
        let mut window = std::mem::take(&mut info.window);
        let mut save = false;
        let open = window::show(ctx, &look, &mut window, frame, |ui| {
            paste.give(ui);
            let Some(entry) = self.playlist.entry(info.id) else {
                ui.label(self.i18n.text("info-none"));
                return;
            };
            let edited = info.is_edited();
            let texts = info.content.as_ref().and_then(|c| c.texts.as_ref());
            let editable = texts.is_some();
            let metadata = info.content.as_ref().map(|content| &content.metadata);
            let mut area = ui.available_rect_before_wrap();
            if editable {
                area.max.y -= look.button_height(ui) + 10.0;
            }
            let mut list = ui.new_child(egui::UiBuilder::new().max_rect(area));
            egui::ScrollArea::vertical().show(&mut list, |ui| {
                egui::Grid::new("info").num_columns(2).show(ui, |ui| {
                    let top = egui::Layout::top_down(egui::Align::Min);
                    let name = |ui: &mut egui::Ui, key: &str| {
                        let name = RichText::new(self.i18n.text(key)).strong();
                        ui.with_layout(top, |ui| ui.add(egui::Label::new(name).extend()));
                    };
                    let line = |ui: &mut egui::Ui, key: &str, value: String| {
                        name(ui, key);
                        ui.with_layout(top, |ui| ui.add(egui::Label::new(value).wrap()));
                        ui.end_row();
                    };
                    line(ui, "info-file", info.path.display().to_string());
                    let Some(metadata) = metadata else {
                        return;
                    };
                    if editable {
                        for (key, text) in NAMES.into_iter().zip(&mut info.edited) {
                            name(ui, key);
                            let field = egui::TextEdit::singleline(text);
                            ui.add_enabled(!info.saving, field.desired_width(f32::INFINITY));
                            ui.end_row();
                        }
                    } else {
                        let text = |text: &Option<String>| text.clone().unwrap_or_default();
                        line(ui, "info-artist", text(&metadata.artist));
                        line(ui, "info-song", text(&metadata.title));
                        line(ui, "info-album", text(&metadata.album));
                    }
                    if let Some(copyright) = &metadata.copyright {
                        line(ui, "info-copyright", copyright.clone());
                    }
                    let seconds = metadata.seconds.or(entry.seconds);
                    let duration = seconds.map(duration_text).unwrap_or_default();
                    line(ui, "info-duration", duration);
                    line(ui, "info-format", self.format_text(metadata));
                    for (key, names) in [
                        ("info-samples", &metadata.samples),
                        ("info-instruments", &metadata.instruments),
                    ] {
                        if !names.is_empty() {
                            line(ui, key, names.join("\n"));
                        }
                    }
                });
            });
            if editable {
                ui.advance_cursor_after_rect(area);
                ui.add_space(6.0);
                ui.horizontal(|ui| {
                    save = look.button(ui, &self.i18n.text("editor-save"));
                    save |= edited && ui.input(|input| input.key_pressed(Key::Enter));
                    let state = match &info.error {
                        Some(error) => {
                            let error = egui::Label::new(error).truncate();
                            ui.add(error)
                                .on_hover_text(info.error.as_deref().unwrap_or(""));
                            return;
                        }
                        None if info.saving => self.i18n.text("info-saving"),
                        None if edited => self.i18n.text("info-edited"),
                        None => return,
                    };
                    ui.label(state);
                });
            }
        });
        info.window = window;
        self.info = open.then_some(info);
        if save {
            self.execute(ctx, Command::SaveTags);
        }
    }

    fn format_text(&self, metadata: &Metadata) -> String {
        let number = |n: Option<u32>| n.map_or("?".to_owned(), |n| n.to_string());
        let format = [
            ("kbps", number(metadata.kbps)),
            ("hertz", number(metadata.hertz)),
            ("channels", number(metadata.channels.map(u32::from))),
        ];
        let format = format.each_ref().map(|(key, value)| (*key, value.as_str()));
        self.i18n.format("info-format-value", &format)
    }
}
