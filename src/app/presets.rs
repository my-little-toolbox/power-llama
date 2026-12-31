//! The presets of the user: their window, and what is done with them.

use std::path::Path;

use eframe::egui::{self, Key, Modifiers, Vec2};

use super::App;
use super::browser::moved;
use super::command::Command;
use super::dialogs::{Paste, only_field};
use super::window::{self, Window};
use crate::audio::presets::{self, Library, Preset};
use crate::audio::song;
use crate::audio::stream::is_address;
use crate::playlist::metadata;

const SIZE: Vec2 = Vec2::new(320.0, 260.0);

/// The name in its field is also the selection in the list.
#[derive(Default)]
pub struct Presets {
    window: Window,
    name: String,
    ready: bool,
    reveal: bool,
    /// The button that removes was clicked once.
    removing: bool,
}

impl Presets {
    fn select(&mut self, name: &str) {
        self.name = name.to_owned();
        self.ready = false;
        self.removing = false;
    }
}

impl App {
    pub(super) fn load_presets(&mut self) {
        match Library::load(&self.folders.presets_file()) {
            Ok(presets) => self.presets = presets,
            Err(e) => {
                let error = [("error", &*e.to_string())];
                self.show(self.i18n.format("display-cannot-read-presets", &error));
            }
        }
    }

    pub(super) fn set_preset(&mut self, preset: &Preset) {
        self.config.equalizer.preamp = preset.preamp;
        self.config.equalizer.bands = preset.bands;
        self.apply_sound();
    }

    fn current_preset(&self, name: String) -> Preset {
        Preset {
            name,
            preamp: self.config.equalizer.preamp,
            bands: self.config.equalizer.bands,
        }
    }

    /// Written at once: they are precious, and change rarely.
    fn write_presets(&mut self) -> bool {
        let result = self.presets.save(&self.folders.presets_file());
        let written = result.is_ok();
        self.report(result);
        written
    }

    pub(super) fn save_preset(&mut self, name: String) {
        self.presets.set(self.current_preset(name.clone()));
        if self.write_presets() {
            self.show(self.i18n.format("display-preset-saved", &[("name", &name)]));
        }
    }

    /// Name of the current file, or a whole address: many radios have the same end.
    pub(super) fn current_file(&self) -> Option<String> {
        let path = &self.playlist.current()?.path;
        if is_address(path) {
            return Some(metadata::file_title(path));
        }
        let name = song::file(path).file_name()?;
        Some(name.to_string_lossy().into_owned())
    }

    fn file_preset(&self) -> Option<Preset> {
        self.presets.for_file(&self.current_file()?).cloned()
    }

    /// When a file starts: its preset, or else the default one, or else the gains that the user had
    /// before those of another file.
    pub(super) fn apply_auto_preset(&mut self) {
        if self.config.equalizer.auto {
            if let Some(preset) = self.file_preset() {
                self.use_file_preset(&preset);
            } else {
                let before = self.config.equalizer.before_auto.take();
                if let Some(preset) = self.presets.default.clone().or(before) {
                    self.set_preset(&preset);
                }
            }
        }
        self.first_gains = self.current_preset(String::new());
    }

    fn use_file_preset(&mut self, preset: &Preset) {
        let gains = self.current_preset(String::new());
        self.config.equalizer.before_auto.get_or_insert(gains);
        self.set_preset(preset);
    }

    pub(super) fn toggle_auto(&mut self) {
        self.config.equalizer.auto ^= true;
        let auto = self.config.equalizer.auto;
        let preset = self.file_preset();
        if auto {
            if let Some(preset) = preset {
                self.use_file_preset(&preset);
            }
        } else {
            let before = self.config.equalizer.before_auto.take();
            // Gains that were changed since are those that the user wants.
            let same = |file: Preset| self.current_preset(file.name.clone()) == file;
            if let Some(before) = before
                && preset.is_some_and(same)
            {
                self.set_preset(&before);
            }
        }
        self.show_state("display-auto", auto);
    }

    pub(super) fn save_file_preset(&mut self) {
        let Some(file) = self.current_file() else {
            return;
        };
        self.presets.set_for_file(self.current_preset(file.clone()));
        let equalizer = &mut self.config.equalizer;
        let key = if equalizer.auto {
            // The next files do not keep these gains.
            let first = self.first_gains.clone();
            equalizer.before_auto.get_or_insert(first);
            "display-preset-saved"
        } else {
            "display-preset-saved-no-auto"
        };
        if self.write_presets() {
            self.show(self.i18n.format(key, &[("name", &file)]));
        }
    }

    pub(super) fn remove_file_preset(&mut self) {
        if let Some(file) = self.current_file() {
            self.presets.remove_for_file(&file);
            self.write_presets();
        }
    }

    /// The current gains, or none.
    pub(super) fn set_default_preset(&mut self, some: bool) {
        self.presets.default = some.then(|| self.current_preset(String::new()));
        if self.write_presets() && some {
            self.show(self.i18n.text("display-preset-default"));
        }
    }

    pub(super) fn remove_preset(&mut self, name: &str) {
        self.presets.remove(name);
        self.write_presets();
    }

    /// Uses the preset of a file. If it has several, they join those of the user instead.
    pub(super) fn load_preset(&mut self, path: &Path) {
        let bytes = std::fs::read(path).ok();
        let presets = bytes.and_then(|bytes| presets::read_eqf(&bytes));
        match presets.unwrap_or_default() {
            none if none.is_empty() => self.show(self.i18n.text("display-cannot-read")),
            one if one.len() == 1 => self.set_preset(&one[0]),
            several => {
                let count = self.presets.import(several);
                if count == 0 || self.write_presets() {
                    let count = [("count", &*count.to_string())];
                    self.show(self.i18n.format("display-presets-added", &count));
                }
            }
        }
    }

    pub(super) fn export_preset(&mut self, path: &Path) {
        let name = path.file_stem().unwrap_or_default().to_string_lossy();
        let bytes = presets::write_eqf(&self.current_preset(name.into_owned()));
        self.report(std::fs::write(path, bytes));
    }

    pub(super) fn open_presets(&mut self) {
        self.preset_window = Some(Presets::default());
    }

    pub(super) fn show_presets(&mut self, ctx: &egui::Context) {
        let Some(mut state) = self.preset_window.take() else {
            return;
        };
        let look = self.look(ctx);
        let title = self.i18n.text("presets-title");
        let frame = ("presets", title.as_str(), SIZE);
        let text = |key: &str| self.i18n.text(key);
        let presets = self.presets.presets();
        let mut paste = Paste::new(ctx);
        let mut window = std::mem::take(&mut state.window);
        let mut command = None;
        let mut close = false;
        let open = window::show(ctx, &look, &mut window, frame, |ui| {
            paste.give(ui);
            let selected = self.presets.position(state.name.trim());
            // Before the field, which has another use for some of these keys.
            let mut save = false;
            ui.input_mut(|input| {
                // Nothing is replaced without a click.
                save = input.consume_key(Modifiers::NONE, Key::Enter) && selected.is_none();
                for key in [Key::ArrowUp, Key::ArrowDown, Key::PageUp, Key::PageDown] {
                    if input.consume_key(Modifiers::NONE, key) {
                        let target = match selected {
                            Some(row) => moved(key, row, presets.len()),
                            None => Some(0),
                        };
                        if let Some(preset) = target.and_then(|row| presets.get(row)) {
                            state.select(&preset.name);
                            state.reveal = true;
                        }
                    }
                }
            });
            ui.horizontal(|ui| {
                ui.label(text("presets-name"));
                let before = state.name.clone();
                only_field(ui, &mut state.name, f32::INFINITY, &mut state.ready);
                if state.name != before {
                    state.removing = false;
                    state.reveal = true;
                }
            });
            ui.add_space(6.0);
            let mut list = ui.available_rect_before_wrap();
            list.max.y -= look.button_height(ui) + 12.0;
            let selected = self.presets.position(state.name.trim());
            let row = selected.unwrap_or(usize::MAX);
            let name = |row: usize| presets[row].name.clone();
            let clicked = look.list(ui, list, presets.len(), row, &mut state.reveal, name);
            if let Some((row, double)) = clicked {
                if selected != Some(row) {
                    state.select(&presets[row].name);
                }
                if double {
                    command = Some(Command::SetPreset(presets[row].clone()));
                }
            }
            ui.add_space(8.0);
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 6.0;
                let selected = selected.map(|row| &presets[row]);
                let key = match selected {
                    Some(_) => "presets-replace",
                    None => "presets-save",
                };
                save |= look.button(ui, &text(key));
                let Some(preset) = selected else {
                    return;
                };
                if look.button(ui, &text("presets-load")) {
                    command = Some(Command::SetPreset(preset.clone()));
                }
                let key = if state.removing {
                    "presets-remove-sure"
                } else {
                    "presets-remove"
                };
                if look.button(ui, &text(key)) {
                    if state.removing {
                        command = Some(Command::RemovePreset(preset.name.clone()));
                        state.select("");
                    } else {
                        state.removing = true;
                    }
                }
            });
            let name = state.name.trim();
            if save && !name.is_empty() {
                command = Some(Command::SavePreset(name.to_owned()));
                close = true;
            }
        });
        state.window = window;
        if open && !close {
            self.preset_window = Some(state);
        }
        if let Some(command) = command {
            self.execute(ctx, command);
            ctx.request_repaint();
        }
    }
}
