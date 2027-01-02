//! The plugins that are added and used, and the page of the preferences that installs them, removes them and
//! turns them off.

use std::path::PathBuf;
use std::sync::Arc;

use eframe::egui::{self, CornerRadius, Key, Modifiers, Rect, ScrollArea, Stroke, StrokeKind};

use super::App;
use super::command::Command;
use super::view;
use super::window::{Look, moved};
use crate::audio::{decoders, song};
use crate::desktop;
use crate::plugins::package::{Description, Format, Kind, Plugin, is_plugin};
use crate::plugins::{self, Files, Job, Known};

const LIST: f32 = 90.0;

#[derive(Default)]
pub struct State {
    /// The identifier of the selected one.
    selected: String,
    /// The arrows move in this list rather than in the pages.
    pub has_keys: bool,
    reveal: bool,
    /// The catalog was asked for since the window opened.
    asked: bool,
}

impl App {
    /// Installs the plugins among the files that were opened, and returns the others.
    pub(super) fn install_plugins(&mut self, mut paths: Vec<PathBuf>) -> Vec<PathBuf> {
        for path in paths.extract_if(.., |path| is_plugin(path)) {
            self.plugins.open(move |plugins| plugins.add_file(&path));
        }
        paths
    }

    pub(super) fn plugin_added(&mut self, added: Result<Description, plugins::Error>) {
        match added {
            Ok(plugin) => {
                if self.config.plugins_off.remove(&plugin.id) {
                    self.take_plugins();
                }
                let name = plugin.texts(&self.i18n.code()).name;
                self.show(self.i18n.format("display-plugin", &[("name", &name)]));
            }
            Err(error) => self.show_plugin_error(error),
        }
    }

    pub(super) fn show_plugin_error(&mut self, error: plugins::Error) {
        self.show(match error {
            plugins::Error::Damaged => self.i18n.text("display-plugin-damaged"),
            plugins::Error::Interface(_) => self.i18n.text("display-plugin-version"),
            plugins::Error::Write(error) => self
                .i18n
                .format("display-cannot-save", &[("error", &error)]),
        });
    }

    /// Those that are installed and not turned off.
    pub(super) fn plugins_in_use(&self) -> Vec<Arc<Plugin>> {
        let mut plugins = self.plugins.installed();
        plugins.retain(|plugin| !self.config.plugins_off.contains(&plugin.description.id));
        plugins
    }

    /// Uses the plugins that are there now.
    pub(super) fn take_plugins(&mut self) {
        self.read_scenes();
        self.check_source();
        self.read_sound_effects();
        let mut plugins = self.plugins_in_use();
        plugins.retain(|plugin| plugin.description.kind == Kind::Formats);
        let files = Files::of(plugins.iter().map(|plugin| &plugin.description));
        let mut others = self.plugins.known();
        // Not those that the user turned off.
        others.retain(|plugin| !plugin.installed && plugin.description.fits());
        let offered = Files::of(others.iter().map(|plugin| &plugin.description));
        decoders::change(plugins, offered.extensions);
        if self.files.as_ref() == Some(&files) {
            return;
        }
        // What was read without them said nothing.
        let extensions = &files.extensions;
        self.playlist.read_again(|path| {
            let extension = song::file(path).extension().and_then(|e| e.to_str());
            extension.is_some_and(|e| extensions.contains(&e.to_lowercase()))
        });
        self.reader.read_later(self.playlist.unknown());
        if let Some(program) = &self.updater.program
            && let Err(error) = desktop::register(program, &files)
        {
            let error = error.to_string();
            let error = [("error", &*error)];
            self.show(self.i18n.format("display-cannot-register", &error));
        }
        self.files = Some(files);
    }

    /// Once, when no update can help any more.
    pub(super) fn tell_unfit(&mut self) {
        if self.unfit_told || self.plugins.is_updating() {
            return;
        }
        self.unfit_told = true;
        let code = self.i18n.code();
        let unfit = self.plugins.unfit().into_iter();
        let names: Vec<_> = unfit.map(|p| p.description.texts(&code).name).collect();
        if !names.is_empty() {
            let names = [("names", &*names.join(", "))];
            self.show(self.i18n.format("display-plugins-unfit", &names));
        }
    }

    pub(super) fn toggle_plugin(&mut self, id: String) {
        if !self.config.plugins_off.remove(&id) {
            self.config.plugins_off.insert(id);
        }
        self.take_plugins();
    }

    pub(super) fn remove_plugin(&mut self, id: &str) {
        match self.plugins.remove(id) {
            Ok(()) => {
                self.config.plugins_off.remove(id);
            }
            Err(error) => self.show_plugin_error(error),
        }
    }

    /// `busy`: the keys are for something else.
    pub(super) fn plugins_page(
        &self,
        ui: &mut egui::Ui,
        look: &Look,
        state: &mut State,
        busy: bool,
        commands: &mut Vec<Command>,
    ) {
        if !std::mem::replace(&mut state.asked, true) {
            commands.push(Command::ListPlugins);
        }
        let known = self.plugins.known();
        let position = known
            .iter()
            .position(|plugin| plugin.description.id == state.selected);
        let mut row = position.unwrap_or(0);
        let mut pressed = None;
        if !busy {
            let keys = [
                Key::ArrowRight,
                Key::ArrowLeft,
                Key::ArrowUp,
                Key::ArrowDown,
                Key::Enter,
                Key::Space,
                Key::Delete,
            ];
            for key in keys {
                let is_wanted = state.has_keys || key == Key::ArrowRight;
                if !is_wanted || !ui.input_mut(|input| input.consume_key(Modifiers::NONE, key)) {
                    continue;
                }
                match key {
                    Key::ArrowRight => state.has_keys = true,
                    Key::ArrowLeft => state.has_keys = false,
                    _ => pressed = Some(key),
                }
                if let Some(target) = moved(key, row, known.len()) {
                    row = target;
                    state.reveal = true;
                }
            }
        }

        let mut place = ui.available_rect_before_wrap();
        place.max.y = place.min.y + LIST;
        let line = |row: usize| {
            let plugin = &known[row];
            let texts = plugin.description.texts(&self.i18n.code());
            (texts.name, self.plugin_state(plugin))
        };
        let reveal = &mut state.reveal;
        let clicked = ui.push_id("plugins", |ui| {
            look.detailed_list(ui, place, known.len(), row, reveal, line)
        });
        let clicked = clicked.inner;
        if let Some((target, _)) = clicked {
            row = target;
            state.has_keys = true;
        }
        if state.has_keys {
            let edge = Stroke::new(1.0, view::color(look.colors.window_fg));
            let painter = ui.painter();
            painter.rect_stroke(place, CornerRadius::ZERO, edge, StrokeKind::Inside);
        }
        let mut below = ui.available_rect_before_wrap();
        below.min.y = below.max.y - look.button_height(ui) - ui.spacing().interact_size.y - 8.0;
        let above = ui.available_rect_before_wrap().with_max_y(below.min.y);
        let mut foot = ui.new_child(egui::UiBuilder::new().max_rect(below));
        foot.style_mut().wrap_mode = Some(egui::TextWrapMode::Extend);
        self.update_lines(&mut foot, look, commands);
        let mut details = ui.new_child(egui::UiBuilder::new().max_rect(above));
        self.catalog_line(&mut details, look, known.is_empty(), commands);
        if let Some(plugin) = known.get(row) {
            state.selected.clone_from(&plugin.description.id);
            self.plugin_details(&mut details, look, plugin, pressed, commands);
        }
        for part in [foot, details] {
            ui.expand_to_include_x(part.min_rect().right());
        }
    }

    fn update_lines(&self, ui: &mut egui::Ui, look: &Look, commands: &mut Vec<Command>) {
        let mut on = self.config.auto_update_plugins;
        let name = self.i18n.text("prefs-auto-update-plugins");
        if ui.checkbox(&mut on, name).changed() {
            commands.push(Command::ToggleAutoUpdatePlugins);
        }
        ui.horizontal(|ui| {
            if look.button(ui, &self.i18n.text("update-check")) {
                commands.push(Command::UpdatePlugins);
            }
            if let Some(message) = self.plugins.update_message() {
                let message = self.i18n.explain(&message);
                ui.add(egui::Label::new(&message).truncate())
                    .on_hover_text(&message);
            }
        });
    }

    /// What there is to say about the list.
    fn catalog_line(
        &self,
        ui: &mut egui::Ui,
        look: &Look,
        is_empty: bool,
        commands: &mut Vec<Command>,
    ) {
        match self.plugins.catalog_state() {
            (true, _) => {
                ui.label(self.i18n.text("prefs-plugins-loading"));
            }
            (false, Some(error)) => {
                let error = self.i18n.explain(&error.message());
                ui.horizontal(|ui| {
                    if look.button(ui, &self.i18n.text("sources-again")) {
                        commands.push(Command::ListPlugins);
                    }
                    ui.add(egui::Label::new(&error).truncate())
                        .on_hover_text(&error);
                });
            }
            (false, None) if is_empty => {
                ui.label(self.i18n.text("prefs-plugins-none"));
            }
            _ => {}
        }
    }

    /// At the right of its name.
    fn plugin_state(&self, plugin: &Known) -> String {
        let id = &plugin.description.id;
        let key = match plugin.job {
            Some(Job::Downloading(percent)) => {
                let percent = [("percent", &*percent.to_string())];
                return self.i18n.format("prefs-plugin-percent", &percent);
            }
            _ if !plugin.description.fits() => "prefs-plugin-unfit",
            _ if !plugin.installed => return self.size(plugin.size),
            _ if self.config.plugins_off.contains(id) => "prefs-plugin-off",
            _ => "prefs-plugin-installed",
        };
        self.i18n.text(key)
    }

    fn size(&self, bytes: u64) -> String {
        let thousands = bytes as f64 / 1000.0;
        let (key, size) = if thousands < 1000.0 {
            ("prefs-size-kb", format!("{:.0}", thousands.max(1.0)))
        } else {
            ("prefs-size-mb", format!("{:.1}", thousands / 1000.0))
        };
        self.i18n.format(key, &[("size", &size)])
    }

    /// `pressed`: a key for this plugin.
    fn plugin_details(
        &self,
        ui: &mut egui::Ui,
        look: &Look,
        plugin: &Known,
        pressed: Option<Key>,
        commands: &mut Vec<Command>,
    ) {
        let description = &plugin.description;
        let id = || description.id.clone();
        ui.horizontal(|ui| {
            if plugin.installed {
                if description.fits() {
                    let mut on = !self.config.plugins_off.contains(&description.id);
                    let name = self.i18n.text("prefs-plugin-use");
                    if ui.checkbox(&mut on, name).changed() || pressed == Some(Key::Space) {
                        commands.push(Command::TogglePlugin(id()));
                    }
                }
                let remove = self.i18n.text("prefs-plugin-remove");
                if look.button(ui, &remove) || pressed == Some(Key::Delete) {
                    commands.push(Command::RemovePlugin(id()));
                }
            } else if description.fits() && !matches!(plugin.job, Some(Job::Downloading(_))) {
                let install = self.i18n.text("update-install");
                if look.button(ui, &install) || pressed == Some(Key::Enter) {
                    commands.push(Command::InstallPlugin(id()));
                }
            }
        });
        let rest = ui.available_rect_before_wrap();
        let mut inside = ui.new_child(egui::UiBuilder::new().max_rect(rest));
        ScrollArea::vertical()
            .id_salt("details")
            .auto_shrink(false)
            .show(&mut inside, |ui| self.describe(ui, plugin, rest));
    }

    fn describe(&self, ui: &mut egui::Ui, plugin: &Known, room: Rect) {
        ui.set_max_width(room.width() - 12.0);
        let description = &plugin.description;
        if let Some(Job::Failed(error)) = &plugin.job {
            let error = self.i18n.explain(&error.message());
            let error = [("error", error.as_str())];
            ui.label(self.i18n.format("prefs-plugin-failed", &error));
        }
        let texts = description.texts(&self.i18n.code());
        ui.label(&texts.description);
        for (key, list) in supports(&description.formats, &texts.offers) {
            ui.label(self.i18n.format(key, &[("list", &list)]));
        }
        if !description.servers.is_empty() {
            let list = [("list", &*description.servers.join(", "))];
            ui.label(self.i18n.format("prefs-plugin-servers", &list));
        }
        let values = [
            ("version", &*description.version.to_string()),
            ("size", &self.size(plugin.size)),
            ("license", &description.license),
        ];
        ui.label(self.i18n.format("prefs-plugin-about", &values));
    }
}

/// What a plugin plays, and what else it has: keys of the texts, and the lists.
fn supports(formats: &[Format], offers: &[String]) -> Vec<(&'static str, String)> {
    let formats = formats.iter().map(|format| {
        let extensions = format.extensions.join(", ");
        format!("{} ({extensions})", format.name)
    });
    let formats = formats.collect::<Vec<_>>().join(", ");
    let lists = [
        ("prefs-plugin-formats", formats),
        ("prefs-plugin-offers", offers.join(", ")),
    ];
    let lists = lists.into_iter();
    lists.filter(|(_, list)| !list.is_empty()).collect()
}
