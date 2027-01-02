//! The window of the settings: a tree of pages, and the page that is chosen.

use std::path::PathBuf;

use eframe::egui::{self, Event, Key, Modifiers, Rect, Slider, Vec2};

use super::App;
use super::command::Command;
use super::files::Request;
use super::menu::{FONT_SIZES, end_of};
use super::plugin_page;
use super::sound_effects;
use super::window::{self, Look, Outputs, Window, find_outputs, moved};
use crate::audio::decoders;
use crate::audio::equalizer::Frequencies;
use crate::audio::gain::{self, MAX_PREAMP, Settings};
use crate::config::{Config, Place, TitleScroll};
use crate::i18n::{I18n, languages};
use crate::update::release::is_prerelease;
use crate::visualizer::{Mode, Options, Speed, Style, Wave};

const SIZE: Vec2 = Vec2::new(580.0, 330.0);
/// Of the tree, at least, as the next ones: longer texts make them wider.
const TREE: f32 = 165.0;
/// Of the names of the settings.
const LABELS: f32 = 150.0;
const CHOICES: f32 = 200.0;
/// For names that are not ours, such as those of outputs: the list shows them whole.
const LONG_CHOICES: f32 = 260.0;
const SLIDER: f32 = 130.0;
/// In seconds.
const LONGEST_CROSSFADE: u32 = 12;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Page {
    #[default]
    General,
    Taskbar,
    Shortcuts,
    Playback,
    Output,
    ReplayGain,
    Equalizer,
    Effects,
    Midi,
    Songs,
    Display,
    Skins,
    Themes,
    Visualizer,
    Plugins,
}

/// Each page, how deep it is, and its name.
const PAGES: [(Page, usize, &str); 15] = [
    (Page::General, 0, "prefs-general"),
    (Page::Taskbar, 1, "prefs-taskbar"),
    (Page::Shortcuts, 1, "prefs-shortcuts"),
    (Page::Playback, 0, "prefs-playback"),
    (Page::Output, 1, "menu-output"),
    (Page::ReplayGain, 1, "prefs-replay-gain"),
    (Page::Equalizer, 1, "menu-equalizer"),
    (Page::Effects, 1, "prefs-effects"),
    (Page::Midi, 1, "prefs-bank"),
    (Page::Songs, 1, "prefs-songs"),
    (Page::Display, 0, "prefs-display"),
    (Page::Skins, 1, "menu-skins"),
    (Page::Themes, 1, "prefs-themes"),
    (Page::Visualizer, 1, "menu-visualizer"),
    (Page::Plugins, 0, "prefs-plugins"),
];

/// Durations of the songs that never end by themselves.
const SONG_MINUTES: [u32; 6] = [1, 2, 3, 5, 10, 20];

/// Of a theme, shown at once.
const MOST_PROBLEMS: usize = 5;

/// What the list of the skins shows, or that of the themes. `now` may be out of their folder.
fn looks(
    default: String,
    known: &[(String, PathBuf)],
    now: Option<&PathBuf>,
) -> Vec<(Option<PathBuf>, String)> {
    let mut choices = vec![(None, default)];
    let known = known.iter().cloned();
    choices.extend(known.map(|(name, path)| (Some(path), name)));
    if let Some(path) = now
        && !choices.iter().any(|(other, _)| other.as_ref() == now)
    {
        let name = path.file_stem().unwrap_or(path.as_os_str());
        choices.push((Some(path.clone()), name.to_string_lossy().into_owned()));
    }
    choices
}

pub struct Preferences {
    window: Window,
    page: Page,
    reveal: bool,
    /// Empty until the system answers.
    outputs: Outputs,
    lists: Lists,
    /// The languages, or one of them.
    downloading: bool,
    /// The global shortcut whose keys are being chosen.
    choosing: Option<&'static str>,
    plugins: plugin_page::State,
    effects: sound_effects::State,
}

impl Preferences {
    pub fn is_choosing(&self) -> bool {
        self.choosing.is_some()
    }
}

/// What the user may add in folders: read again when the window gets the keyboard.
struct Lists {
    skins: Vec<(String, PathBuf)>,
    themes: Vec<(String, PathBuf)>,
    languages: Vec<(String, String)>,
}

/// The settings of a page, one under the other.
struct Form<'a> {
    ui: &'a mut egui::Ui,
    look: &'a Look,
    i18n: &'a I18n,
    commands: &'a mut Vec<Command>,
}

impl Form<'_> {
    fn label(&mut self, key: &str) {
        let height = self.ui.spacing().interact_size.y;
        let text = self.i18n.text(key);
        let width = window::widest(self.ui, [&text]);
        let width = self.column("labels", width.max(LABELS));
        window::cell(self.ui, width, height, &text);
    }

    /// The width of a column of all the pages, once it has room for `width`.
    fn column(&self, name: &str, width: f32) -> f32 {
        let id = egui::Id::unique(("preferences", name, self.i18n.code()));
        let before = self.ui.data(|data| data.get_temp(id)).unwrap_or(0.0);
        if width > before {
            self.ui.data_mut(|data| data.insert_temp(id, width));
            // For the lines above.
            self.ui.ctx().request_repaint_of(egui::ViewportId::ROOT);
        }
        width.max(before)
    }

    /// Of a button that shows each of these choices whole.
    fn choices_width<T>(&self, choices: &[(T, String)]) -> f32 {
        let spacing = self.ui.spacing();
        let around = 2.0 * spacing.button_padding.x + spacing.icon_width + spacing.icon_spacing;
        window::widest(self.ui, choices.iter().map(|(_, name)| name)) + around
    }

    fn check(&mut self, key: &str, mut on: bool, command: Command) {
        if self.ui.checkbox(&mut on, self.i18n.text(key)).changed() {
            self.commands.push(command);
        }
    }

    fn button(&mut self, key: &str, command: Command) {
        if self.look.button(self.ui, &self.i18n.text(key)) {
            self.commands.push(command);
        }
    }

    fn choose<T: Clone + PartialEq>(
        &mut self,
        key: &str,
        choices: &[(T, String)],
        now: &T,
        command: impl FnOnce(T) -> Command,
    ) {
        let ui = &mut *self.ui;
        ui.horizontal(|ui| {
            let mut form = Form {
                ui,
                look: self.look,
                i18n: self.i18n,
                commands: self.commands,
            };
            form.label(key);
            let mut chosen = now.clone();
            let look = form.look;
            let width = form.choices_width(choices).clamp(CHOICES, LONG_CHOICES);
            let width = form.column("choices", width);
            if look.choose(form.ui, key, width, choices, &mut chosen) {
                form.commands.push(command(chosen));
            }
        });
    }

    /// Whether the windows stay together, and how, on the same line.
    fn together(&mut self, config: &Config) {
        let key = "menu-together";
        let spacing = self.ui.spacing();
        let (height, mark) = (
            spacing.interact_size.y,
            spacing.icon_width + spacing.icon_spacing,
        );
        let width = window::widest(self.ui, [&self.i18n.text(key)]) + mark;
        let width = self.column("labels", width.max(LABELS));
        let choices = [
            (false, self.i18n.text("prefs-together-stacked")),
            (true, self.i18n.text("prefs-together-as-is")),
        ];
        let choices_width = self.choices_width(&choices).max(CHOICES);
        let choices_width = self.column("choices", choices_width);
        self.ui.horizontal(|ui| {
            let mut form = Form {
                ui,
                look: self.look,
                i18n: self.i18n,
                commands: self.commands,
            };
            let left = egui::Layout::left_to_right(egui::Align::Center);
            let size = egui::Vec2::new(width, height);
            form.ui.allocate_ui_with_layout(size, left, |ui| {
                ui.set_min_width(width);
                let mut on = config.is_together();
                if ui.checkbox(&mut on, self.i18n.text(key)).changed() {
                    form.commands.push(Command::ToggleTogether);
                }
            });
            // Before the windows are together too: they are first put where they will stay. On Wayland, only a single
            // window keeps them together.
            form.enabled(!config.system_places, |form| {
                let mut keep = config.keep_arrangement && !config.system_places;
                let look = form.look;
                if look.choose(form.ui, key, choices_width, &choices, &mut keep) {
                    form.commands.push(Command::SetKeepArrangement(keep));
                }
            });
        });
    }

    /// Among choices that have a text each.
    fn choose_text<T: Clone + PartialEq>(
        &mut self,
        key: &str,
        choices: &[(&str, T)],
        now: &T,
        command: impl FnOnce(T) -> Command,
    ) {
        let choices = choices.iter();
        let choices: Vec<_> = choices
            .map(|(key, choice)| (choice.clone(), self.i18n.text(key)))
            .collect();
        self.column("choices", self.choices_width(&choices));
        self.choose(key, &choices, now, command);
    }

    /// Whole numbers.
    fn slide(
        &mut self,
        key: &str,
        now: f32,
        range: std::ops::RangeInclusive<f32>,
        text: impl Fn(f64) -> String,
        command: impl FnOnce(f32) -> Command,
    ) {
        self.ui.horizontal(|ui| {
            let mut form = Form {
                ui,
                look: self.look,
                i18n: self.i18n,
                commands: self.commands,
            };
            form.label(key);
            let mut value = now;
            let slider = Slider::new(&mut value, range)
                .step_by(1.0)
                .show_value(false);
            form.ui.add(slider);
            form.ui.label(text(f64::from(value)));
            if value != now {
                form.commands.push(command(value));
            }
        });
    }

    fn space(&mut self) {
        self.ui.add_space(8.0);
    }

    /// Settings in gray, which cannot be changed, unless they are `on`.
    fn enabled(&mut self, on: bool, settings: impl FnOnce(&mut Form)) {
        self.ui.add_enabled_ui(on, |ui| {
            settings(&mut Form {
                ui,
                look: self.look,
                i18n: self.i18n,
                commands: self.commands,
            });
        });
    }
}

impl App {
    fn languages(&self) -> Vec<(String, String)> {
        let others = self.translations.languages().into_iter();
        let others = others.map(|language| (language.code, language.name));
        languages(&self.folders.texts(), others)
    }

    fn preference_lists(&self) -> Lists {
        Lists {
            skins: self.folders.installed_skins(),
            themes: self.folders.installed_themes(),
            languages: self.languages(),
        }
    }

    pub(super) fn open_preferences(&mut self, ctx: &egui::Context) {
        self.translations.list();
        let outputs = find_outputs(ctx);
        self.preferences = Some(Preferences {
            window: Window::default(),
            page: self.last_page,
            downloading: self.translations.is_working(),
            reveal: true,
            outputs,
            lists: self.preference_lists(),
            choosing: None,
            plugins: plugin_page::State::default(),
            effects: sound_effects::State::default(),
        });
    }

    pub(super) fn show_preferences(&mut self, ctx: &egui::Context) {
        let Some(mut state) = self.preferences.take() else {
            return;
        };
        let look = self.look(ctx);
        let title = self.i18n.text("prefs-title");
        let frame = ("preferences", title.as_str(), SIZE);
        let mut window = std::mem::take(&mut state.window);
        let mut commands = Vec::new();
        let open = window::show_whole(ctx, &look, &mut window, frame, |ui| {
            if ui.input(|input| input.events.contains(&Event::WindowFocused(true))) {
                state.lists = self.preference_lists();
            }
            let downloading = self.translations.is_working();
            if std::mem::replace(&mut state.downloading, downloading) && !downloading {
                state.lists.languages = self.languages();
            }
            // The page of what only a plugin uses leaves with it.
            let with_bank = decoders::use_a_bank();
            let with_songs = decoders::have_songs();
            let with_effects = !self.sound_effects.is_empty();
            let pages: Vec<_> = PAGES
                .iter()
                .filter(|(page, ..)| match page {
                    Page::Midi => with_bank,
                    Page::Songs => with_songs,
                    Page::Effects => with_effects,
                    _ => true,
                })
                .collect();
            let mut row = pages
                .iter()
                .position(|(page, ..)| *page == state.page)
                .unwrap_or(0);
            let busy = state.is_choosing()
                || ui.ctx().memory(|memory| memory.focused().is_some())
                || egui::Popup::is_any_open(ui.ctx());
            for key in [Key::ArrowUp, Key::ArrowDown] {
                if !busy
                    && !state.plugins.has_keys
                    && ui.input_mut(|input| input.consume_key(Modifiers::NONE, key))
                    && let Some(target) = moved(key, row, pages.len())
                {
                    row = target;
                    state.reveal = true;
                }
            }
            let area = ui.available_rect_before_wrap();
            let name = |row: usize| {
                let (_, depth, key) = *pages[row];
                format!("{}{}", "      ".repeat(depth), self.i18n.text(key))
            };
            let width = look.list_width(ui, (0..pages.len()).map(name)).max(TREE);
            let tree = Rect::from_min_size(area.min, Vec2::new(width, area.height()));
            let mut tree_ui = ui.new_child(egui::UiBuilder::new().max_rect(tree));
            let reveal = &mut state.reveal;
            let clicked = look.list(&mut tree_ui, tree, pages.len(), row, reveal, name);
            let page = pages[clicked.map_or(row, |(row, _)| row)].0;
            if page != state.page || !ui.input(|input| input.focused) {
                state.choosing = None;
            }
            if clicked.is_some() || page != Page::Plugins {
                state.plugins.has_keys = false;
            }
            state.page = page;

            let mut room = area;
            room.min.x = tree.max.x + 14.0;
            let mut inside = ui.new_child(egui::UiBuilder::new().max_rect(room));
            inside.spacing_mut().item_spacing = Vec2::new(6.0, 7.0);
            inside.spacing_mut().slider_width = SLIDER;
            match state.page {
                Page::Shortcuts => {
                    let choosing = &mut state.choosing;
                    self.shortcuts_page(&mut inside, &look, choosing, &mut commands);
                }
                Page::Effects => {
                    self.effects_page(&mut inside, &look, &mut state.effects, &mut commands);
                }
                Page::Plugins => {
                    let plugins = &mut state.plugins;
                    self.plugins_page(&mut inside, &look, plugins, busy, &mut commands);
                }
                _ => {
                    let mut form = Form {
                        ui: &mut inside,
                        look: &look,
                        i18n: &self.i18n,
                        commands: &mut commands,
                    };
                    self.preference_page(&state, &mut form);
                    // The others have a list, which takes the height that is left.
                    ui.expand_to_include_y(inside.min_rect().bottom());
                }
            }
            // At least the whole window: its size does not go back and forth between the pages.
            ui.expand_to_include_rect(area);
            ui.expand_to_include_x(inside.min_rect().right());
        });
        state.window = window;
        self.last_page = state.page;
        if open {
            self.preferences = Some(state);
        }
        if !commands.is_empty() {
            ctx.request_repaint();
        }
        for command in commands {
            self.execute(ctx, command);
        }
    }

    fn preference_page(&self, state: &Preferences, form: &mut Form) {
        let config = &self.config;
        let text = |key: &str| self.i18n.text(key);
        match state.page {
            Page::General => {
                let mut choices = vec![(None, text("prefs-language-system"))];
                let known = state.lists.languages.iter().cloned();
                choices.extend(known.map(|(code, name)| (Some(code), name)));
                let command = Command::SetLanguage;
                form.choose("prefs-language", &choices, &config.language, command);
                form.button("prefs-languages-folder", Command::OpenLanguagesFolder);
                let command = Command::ToggleAutoUpdateTranslations;
                let on = config.auto_update_translations;
                form.check("prefs-auto-update-translations", on, command);
                form.button("prefs-check-translations", Command::CheckTranslations);
                if let Some(message) = self.translations.message() {
                    form.ui.label(self.i18n.explain(&message));
                }
                form.space();
                let command = Command::ToggleAutoUpdate;
                form.check("prefs-auto-update", config.auto_update, command);
                // One of them goes on with the next ones, whatever the setting.
                let is_one = is_prerelease();
                let shown = form.ui.add_enabled_ui(!is_one, |ui| {
                    let mut on = config.prereleases || is_one;
                    ui.checkbox(&mut on, text("prefs-prereleases")).changed()
                });
                if shown.inner {
                    form.commands.push(Command::TogglePrereleases);
                }
                if is_one {
                    form.ui.label(text("prefs-prereleases-now"));
                }
                form.button("menu-check-updates", Command::CheckUpdates);
            }
            Page::Taskbar => {
                let mut places = vec![
                    ("prefs-place-taskbar", Place::Taskbar),
                    ("prefs-place-tray", Place::Tray),
                    ("prefs-place-both", Place::Both),
                ];
                // Wayland does not let windows leave the taskbar.
                places.retain(|(_, place)| *place != Place::Tray || !config.system_places);
                form.choose_text("prefs-place", &places, &config.place, Command::SetPlace);
                let scrolls = [
                    ("prefs-title-scroll-off", TitleScroll::Off),
                    ("prefs-title-scroll-loop", TitleScroll::Loop),
                    ("prefs-title-scroll-bounce", TitleScroll::Bounce),
                ];
                let (now, command) = (&config.title_scroll, Command::SetTitleScroll);
                // Without an icon, or on Wayland, the window stays in the taskbar whatever its place.
                let in_taskbar = !self.out_of_taskbar || config.system_places;
                form.enabled(in_taskbar, |form| {
                    form.choose_text("prefs-title-scroll", &scrolls, now, command);
                });
            }
            // Not forms: `shortcuts_page`, `effects_page` and `plugins_page`.
            Page::Shortcuts | Page::Effects | Page::Plugins => {}
            Page::Playback => {
                let name = |seconds: f64| match seconds as u32 {
                    0 => text("prefs-crossfade-off"),
                    seconds => {
                        let seconds = [("seconds", &*seconds.to_string())];
                        self.i18n.format("prefs-crossfade-seconds", &seconds)
                    }
                };
                let (now, range) = (config.crossfade as f32, 0.0..=LONGEST_CROSSFADE as f32);
                let command = |seconds| Command::SetCrossfade(seconds as u32);
                form.slide("prefs-crossfade", now, range, name, command);
                let command = Command::ToggleCrossfadeAlbums;
                form.check("prefs-crossfade-albums", !config.crossfade_albums, command);
            }
            Page::Output => {
                let mut choices = vec![(None, text("menu-output-system"))];
                let found = state.outputs.get().map_or(&[][..], Vec::as_slice);
                let found = found
                    .iter()
                    .map(|device| (Some(device.id.clone()), end_of(&device.name)));
                choices.extend(found);
                // The chosen one may be unplugged: it is used again once it is back.
                let now = config.output.as_ref().map(|device| device.id.clone());
                if let Some(device) = &config.output
                    && !choices.iter().any(|(id, _)| *id == now)
                {
                    choices.push((now.clone(), end_of(&device.name)));
                }
                form.choose("menu-output", &choices, &now, |id| {
                    let outputs = state.outputs.get().into_iter().flatten();
                    let chosen = outputs
                        .chain(&config.output)
                        .find(|d| Some(&d.id) == id.as_ref());
                    Command::SetOutput(chosen.cloned())
                });
            }
            Page::ReplayGain => {
                let now = config.replay_gain;
                let modes = [
                    ("prefs-replay-gain-off", gain::Mode::Off),
                    ("prefs-replay-gain-track", gain::Mode::Track),
                    ("prefs-replay-gain-album", gain::Mode::Album),
                ];
                form.choose_text("prefs-replay-gain", &modes, &now.mode, |mode| {
                    Command::SetReplayGain(Settings { mode, ..now })
                });
                let name = |decibels: f64| match decibels as i32 {
                    0 => "0 dB".to_owned(),
                    decibels => format!("{decibels:+} dB"),
                };
                let range = -MAX_PREAMP..=MAX_PREAMP;
                form.slide(
                    "prefs-replay-gain-preamp",
                    now.preamp,
                    range,
                    name,
                    |preamp| Command::SetReplayGain(Settings { preamp, ..now }),
                );
                let settings = Settings {
                    prevent_clipping: !now.prevent_clipping,
                    ..now
                };
                let command = Command::SetReplayGain(settings);
                form.check("prefs-replay-gain-clipping", now.prevent_clipping, command);
            }
            Page::Equalizer => {
                let now = &config.equalizer;
                form.check("prefs-equalizer-on", now.on, Command::ToggleEqualizerOn);
                form.check(
                    "prefs-equalizer-auto",
                    now.auto,
                    Command::ToggleEqualizerAuto,
                );
                let (other, iso) = match now.frequencies {
                    Frequencies::Classic => (Frequencies::Iso, false),
                    Frequencies::Iso => (Frequencies::Classic, true),
                };
                form.check("menu-iso", iso, Command::SetFrequencies(other));
                form.button("menu-presets", Command::ShowPresets);
            }
            Page::Midi => {
                let mut choices = vec![(None, text("prefs-bank-system"))];
                if let Some(path) = &config.sound_bank {
                    let name = path.file_stem().unwrap_or(path.as_os_str());
                    choices.push((Some(path.clone()), name.to_string_lossy().into_owned()));
                }
                let now = &config.sound_bank;
                form.choose("prefs-bank", &choices, now, Command::SetBank);
                form.button("prefs-bank-load", Command::Ask(Request::LoadBank));
            }
            Page::Songs => {
                let name = |seconds: u32| {
                    let minutes = (seconds / 60).to_string();
                    let minutes = [("minutes", minutes.as_str())];
                    self.i18n.format("prefs-songs-minutes", &minutes)
                };
                let mut lengths = SONG_MINUTES.map(|minutes| 60 * minutes).to_vec();
                let now = config.song_seconds;
                if !lengths.contains(&now) {
                    // Written by hand.
                    lengths.push(now);
                    lengths.sort_unstable();
                }
                let lengths: Vec<_> = lengths.iter().map(|time| (*time, name(*time))).collect();
                form.choose("prefs-songs-usual", &lengths, &now, Command::SetSongSeconds);
                let mut lists = vec![(None, text("prefs-songs-collection"))];
                if let Some(path) = &config.song_list {
                    let name = path.file_name().unwrap_or(path.as_os_str());
                    lists.push((Some(path.clone()), name.to_string_lossy().into_owned()));
                }
                let now = &config.song_list;
                form.choose("prefs-songs-list", &lists, now, Command::SetSongList);
                form.button("prefs-bank-load", Command::Ask(Request::LoadSongList));
            }
            Page::Display => {
                let views = [(false, text("first-classic")), (true, text("first-modern"))];
                form.choose("prefs-view", &views, &config.modern.on, Command::SetModern);
                form.space();
                let classic = !config.modern.on;
                form.enabled(classic, |form| {
                    let command = Command::ToggleDoubleSize;
                    form.check("menu-double-size", config.double_size, command);
                    form.together(config);
                });
                let command = Command::ToggleOnTop;
                form.check("menu-always-on-top", config.always_on_top, command);
                let command = Command::ToggleTime;
                form.check("menu-time-remaining", config.time_remaining, command);
                form.space();
                let mut sizes = FONT_SIZES.to_vec();
                let now = config.playlist.font_size;
                if !sizes.contains(&now) {
                    // Written by hand.
                    sizes.push(now);
                    sizes.sort_unstable();
                }
                let sizes: Vec<_> = sizes.iter().map(|size| (*size, size.to_string())).collect();
                form.enabled(classic, |form| {
                    form.choose("prefs-font-size", &sizes, &now, Command::SetFontSize);
                });
            }
            Page::Skins => {
                let default = text("menu-skin-default");
                let choices = looks(default, &state.lists.skins, config.skin.as_ref());
                if config.modern.on {
                    form.ui.label(text("prefs-classic-only"));
                    form.space();
                }
                form.enabled(!config.modern.on, |form| {
                    form.choose("prefs-skin", &choices, &config.skin, Command::SetSkin);
                    let command = Command::ToggleRandomSkin;
                    form.check("skins-random-on-play", config.random_skin, command);
                    form.space();
                    form.button("menu-skin-load", Command::Ask(Request::LoadSkin));
                    form.button("menu-skin-browser", Command::ShowSkins);
                    form.button("menu-skins-folder", Command::OpenSkinsFolder);
                });
            }
            Page::Themes => {
                let now = &config.modern.theme;
                let choices = looks(text("themes-dark"), &state.lists.themes, now.as_ref());
                form.choose("prefs-theme", &choices, now, Command::SetTheme);
                form.space();
                form.button("menu-theme-load", Command::Ask(Request::LoadTheme));
                form.button("menu-theme-new", Command::NewTheme);
                form.button("themes-copy", Command::CopyTheme);
                form.button("themes-export", Command::Ask(Request::ExportTheme));
                form.button("menu-themes-folder", Command::OpenThemesFolder);
                let problems = self.themes.problems();
                if !problems.is_empty() {
                    form.space();
                }
                for problem in problems.iter().take(MOST_PROBLEMS) {
                    let line = problem.line.to_string();
                    let values = [("line", line.as_str()), ("problem", &problem.text)];
                    let text = self.i18n.format("themes-line", &values);
                    let width = LABELS + CHOICES;
                    form.ui.allocate_ui(Vec2::new(width, 0.0), |ui| {
                        ui.add(egui::Label::new(text).wrap());
                    });
                }
            }
            Page::Visualizer => self.visualizer_page(form),
        }
    }

    fn visualizer_page(&self, form: &mut Form) {
        let config = &self.config;
        let now = config.visualizer_options;
        let set = Command::SetVisualizerOptions;
        let modes = [
            ("menu-visualizer-spectrum", Mode::Spectrum),
            ("menu-visualizer-oscilloscope", Mode::Oscilloscope),
            ("menu-visualizer-meter", Mode::Meter),
            ("menu-visualizer-off", Mode::Off),
        ];
        // The meter is only for the small one.
        let large = [modes[0], modes[1], modes[3]];
        let command = Command::SetVisualizer;
        form.choose_text("menu-main-window", &large, &config.visualizer, command);
        let command = Command::SetShadeVisualizer;
        let classic = !config.modern.on;
        form.enabled(classic, |form| {
            form.choose_text("menu-shade", &modes, &config.shade_visualizer, command);
        });
        let styles = [
            ("prefs-bars-normal", Style::Normal),
            ("prefs-bars-fire", Style::Fire),
            ("prefs-bars-line", Style::Line),
        ];
        form.enabled(classic, |form| {
            form.choose_text("prefs-bars", &styles, &now.style, |style| {
                set(Options { style, ..now })
            });
        });
        let speeds = [
            "menu-fall-slowest",
            "menu-fall-slow",
            "menu-fall-medium",
            "menu-fall-fast",
            "menu-fall-fastest",
        ];
        let speeds: Vec<_> = speeds.into_iter().zip(Speed::ALL).collect();
        form.choose_text("menu-bar-fall", &speeds, &now.bar_fall, |bar_fall| {
            set(Options { bar_fall, ..now })
        });
        form.choose_text("menu-peak-fall", &speeds, &now.peak_fall, |peak_fall| {
            set(Options { peak_fall, ..now })
        });
        let waves = [
            ("prefs-wave-dots", Wave::Dots),
            ("prefs-wave-lines", Wave::Lines),
            ("prefs-wave-solid", Wave::Solid),
        ];
        form.enabled(classic, |form| {
            form.choose_text("prefs-wave", &waves, &now.wave, |wave| {
                set(Options { wave, ..now })
            });
        });
        let (thin, peaks) = (!now.thin, !now.peaks);
        form.enabled(classic, |form| {
            form.check("menu-bars-thin", now.thin, set(Options { thin, ..now }));
        });
        form.check("menu-bars-peaks", now.peaks, set(Options { peaks, ..now }));
        if !self.scenes.is_empty() {
            let command = Command::ToggleSceneChanges;
            form.check("prefs-scenes-auto", config.visuals.auto, command);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_page_is_once_in_the_tree() {
        for (index, (page, depth, key)) in PAGES.iter().enumerate() {
            let same = PAGES.iter().filter(|(other, ..)| other == page).count();
            assert_eq!(same, 1, "{key}");
            // One level deeper than the page before, at most.
            let before = index.checked_sub(1).map_or(0, |before| PAGES[before].1 + 1);
            assert!(*depth <= before, "{key}");
        }
    }
}
