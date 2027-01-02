//! The menu. It is a window of its own: the others are too small to contain it.

use std::path::PathBuf;
use std::time::{Duration, Instant};

use eframe::egui::{self, Color32, CornerRadius, FontId, Pos2, RichText, Sense, Stroke, Vec2};

use super::App;
use super::command::Command;
use super::files::Request;
use super::view::color;
use super::window::{Outputs, find_outputs, text_width};
use crate::audio::equalizer::Frequencies;
use crate::audio::output::Device;
use crate::audio::presets::{self, Preset};
use crate::skin::GenericColors;
use crate::visualizer::{Mode, Options, Speed, Style, Wave};

/// How long the system may take to place the window, and how often it is asked.
const SETTLING: Duration = Duration::from_secs(2);
const RETRY: Duration = Duration::from_millis(10);

/// Of the font of the playlist.
pub const FONT_SIZES: [u32; 8] = [8, 10, 12, 14, 16, 18, 20, 24];

/// At least, and at most: the names of files may be very long.
const WIDTH: f32 = 250.0;
const MAX_WIDTH: f32 = 450.0;
/// Before and after the texts, for the marks and the arrows.
const BEFORE: f32 = 22.0;
const AFTER: f32 = 18.0;
const FONT_SIZE: f32 = 13.0;
const ITEM: f32 = 22.0;
const SEPARATOR: f32 = 7.0;
const BORDER: f32 = 3.0;
const MAX_HEIGHT: f32 = 562.0;
/// The pointer must not be on an item when the menu opens on its other side.
const GAP: f32 = 4.0;

struct Colors {
    face: Color32,
    edge: Color32,
    text: Color32,
    /// Under the pointer.
    lit_face: Color32,
    lit_text: Color32,
}

impl Colors {
    fn new(skin: &GenericColors) -> Self {
        let (face, text) = (color(skin.item_bg), color(skin.item_fg));
        let (mut lit_face, mut lit_text) = (color(skin.selected_bg), color(skin.selected_fg));
        // Skins may give both the same color.
        if lit_face == face || lit_face == lit_text {
            (lit_face, lit_text) = (text, face);
        }
        Self {
            face,
            edge: color(skin.divider),
            text,
            lit_face,
            lit_text,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Page {
    Main,
    Playback,
    Bookmarks,
    Skins,
    Themes,
    Visualizer,
    /// Speeds of the visualizer.
    BarFall,
    PeakFall,
    ShadeVisualizer,
    /// The effects of the window of the visualizations.
    Scenes,
    Output,
    Presets,
    Sort,
    Remove,
    /// To the playlist.
    Add,
    /// What can be done with the selected lines of the modern view.
    Lines,
    /// The options of the playlist.
    Entries,
}

/// The outputs of a card have long names, which only differ at their end.
pub fn end_of(name: &str) -> String {
    const LONGEST: usize = 30;
    let hidden = name.chars().count().saturating_sub(LONGEST);
    if hidden == 0 {
        return name.to_owned();
    }
    let end: String = name.chars().skip(hidden + 1).collect();
    format!("…{}", end.trim_start())
}

pub struct Menu {
    page: Page,
    /// Names its window, for the system too. A menu that replaces another needs a new one: the click
    /// that opens it raises the player, and the window of the other would stay below, without the
    /// keyboard.
    title: String,
    opened: Instant,
    in_front: bool,
    /// On the screen. `None`: the system decides (Wayland).
    position: Option<Pos2>,
    /// It closes when it loses the focus, which it does not have at first.
    had_focus: bool,
    skins: Vec<(String, PathBuf)>,
    themes: Vec<(String, PathBuf)>,
    /// Empty until the system answers.
    outputs: Outputs,
}

enum Item {
    Separator,
    Action(String, Command),
    Check(String, bool, Command),
    Submenu(String, Page),
    /// To the page that led to this one.
    Back(String, Page),
}

impl Item {
    fn label(&self) -> Option<&str> {
        match self {
            Self::Separator => None,
            Self::Action(label, _)
            | Self::Check(label, ..)
            | Self::Submenu(label, _)
            | Self::Back(label, _) => Some(label),
        }
    }
}

impl App {
    pub(super) fn open_menu(&mut self, ctx: &egui::Context, page: Page) {
        let position = ctx.input(|input| {
            let origin = input.viewport().inner_rect?.min;
            Some(origin + input.pointer.latest_pos()?.to_vec2())
        });
        self.open_menu_at(ctx, page, position);
    }

    /// `position`: on the screen.
    pub(super) fn open_menu_at(&mut self, ctx: &egui::Context, page: Page, position: Option<Pos2>) {
        let outputs = find_outputs(ctx);
        self.menus_opened += 1;
        self.menu = Some(Menu {
            page,
            title: format!("Menu {} - Power Llama", self.menus_opened),
            opened: Instant::now(),
            in_front: false,
            position,
            had_focus: false,
            skins: self.folders.installed_skins(),
            themes: self.folders.installed_themes(),
            outputs,
        });
    }

    /// Those of the classic windows.
    fn window_items(&self) -> Vec<Item> {
        use Item::*;
        let text = |key: &str| self.i18n.text(key);
        let config = &self.config;
        vec![
            Check(
                text("menu-main-window"),
                config.main_visible,
                Command::ToggleMain,
            ),
            Check(
                text("menu-equalizer"),
                config.equalizer.visible,
                Command::ToggleEqualizer,
            ),
            Check(
                text("menu-playlist"),
                config.playlist.visible,
                Command::TogglePlaylist,
            ),
            Check(
                text("menu-shade"),
                config.main_shade,
                Command::ToggleMainShade,
            ),
            Check(
                text("menu-double-size"),
                config.double_size,
                Command::ToggleDoubleSize,
            ),
            Check(
                text("menu-together"),
                config.is_together(),
                Command::ToggleTogether,
            ),
        ]
    }

    fn menu_items(&self, menu: &Menu) -> Vec<Item> {
        use Item::*;
        let text = |key: &str| self.i18n.text(key);
        let config = &self.config;
        let mut items = match menu.page {
            Page::Main => {
                let sources = self.sources().into_iter().map(|plugin| {
                    let description = &plugin.description;
                    let name = description.texts(&self.i18n.code()).name;
                    let command = Command::ShowSource(description.id.clone());
                    Action(format!("{name}..."), command)
                });
                let windows = if config.modern.on {
                    let small = config.modern.small;
                    vec![
                        Check(text("menu-small"), small, Command::ToggleSmall),
                        Check(
                            text("menu-equalizer"),
                            self.modern.equalizer && !small,
                            Command::ToggleEqualizer,
                        ),
                    ]
                } else {
                    self.window_items()
                };
                let mut items = vec![
                    Action(text("menu-open-files"), Command::Ask(Request::OpenFiles)),
                    Action(text("menu-open-folder"), Command::Ask(Request::OpenFolder)),
                    Action(text("menu-open-address"), Command::OpenAddress),
                    Action(text("menu-file-info"), Command::ShowInfo),
                    Separator,
                    Check(
                        text("menu-classic"),
                        !config.modern.on,
                        Command::SetModern(false),
                    ),
                    Check(
                        text("menu-modern"),
                        config.modern.on,
                        Command::SetModern(true),
                    ),
                    Separator,
                    Check(
                        text("menu-always-on-top"),
                        config.always_on_top,
                        Command::ToggleOnTop,
                    ),
                    Check(
                        text("menu-time-remaining"),
                        config.time_remaining,
                        Command::ToggleTime,
                    ),
                    Separator,
                    Submenu(text("menu-playback"), Page::Playback),
                    Submenu(text("menu-bookmarks"), Page::Bookmarks),
                    Submenu(text("menu-skins"), Page::Skins),
                    Submenu(text("menu-visualizer"), Page::Visualizer),
                    Submenu(text("menu-output"), Page::Output),
                    Separator,
                    Action(text("menu-preferences"), Command::ShowPreferences),
                    Action(text("menu-check-updates"), Command::CheckUpdates),
                    Action(text("menu-about"), Command::ShowAbout),
                    Separator,
                    Action(text("menu-exit"), Command::Exit),
                ];
                // Before those of all views.
                items.splice(8..8, windows);
                if config.modern.on {
                    for item in &mut items {
                        if matches!(item, Submenu(_, Page::Skins)) {
                            *item = Submenu(text("menu-themes"), Page::Themes);
                        }
                    }
                }
                // After the addresses.
                items.splice(3..3, sources);
                return items;
            }
            Page::Playback => vec![
                Action(text("menu-previous"), Command::Previous),
                Action(text("menu-play"), Command::Play),
                Action(text("menu-pause"), Command::Pause),
                Action(text("menu-stop"), Command::Stop),
                Action(text("menu-next"), Command::Next),
                Separator,
                Action(text("menu-fade-out"), Command::FadeOut),
                Check(
                    text("menu-stop-after"),
                    self.stop_after,
                    Command::ToggleStopAfter,
                ),
                Separator,
                Action(text("menu-search"), Command::ShowSearch),
                Action(text("menu-jump"), Command::ShowJump),
                Action(text("menu-first"), Command::First),
                Action(text("menu-last"), Command::Last),
            ],
            Page::Bookmarks => {
                let mut items = vec![
                    Action(text("menu-bookmark-add"), Command::AddBookmarks),
                    Action(text("menu-bookmarks-edit"), Command::ShowBookmarks),
                    Separator,
                ];
                items.extend(self.bookmarks.entries().iter().map(|entry| {
                    let command = Command::OpenBookmark(entry.path.clone());
                    Action(entry.title.clone(), command)
                }));
                items
            }
            Page::Skins => {
                let mut items = vec![
                    Action(text("menu-skin-load"), Command::Ask(Request::LoadSkin)),
                    Action(text("menu-skin-browser"), Command::ShowSkins),
                    Action(text("menu-skin-random"), Command::RandomSkin),
                    Action(text("menu-skins-folder"), Command::OpenSkinsFolder),
                    Separator,
                    Check(
                        text("menu-skin-default"),
                        config.skin.is_none(),
                        Command::SetSkin(None),
                    ),
                ];
                items.extend(menu.skins.iter().map(|(name, path)| {
                    let chosen = config.skin.as_ref() == Some(path);
                    Check(name.clone(), chosen, Command::SetSkin(Some(path.clone())))
                }));
                items
            }
            Page::Themes => {
                let now = &config.modern.theme;
                let mut items = vec![
                    Action(text("menu-theme-load"), Command::Ask(Request::LoadTheme)),
                    Action(text("menu-theme-new"), Command::NewTheme),
                    Action(text("menu-themes-folder"), Command::OpenThemesFolder),
                    Separator,
                    Check(text("themes-dark"), now.is_none(), Command::SetTheme(None)),
                ];
                items.extend(menu.themes.iter().map(|(name, path)| {
                    let chosen = now.as_ref() == Some(path);
                    Check(name.clone(), chosen, Command::SetTheme(Some(path.clone())))
                }));
                items
            }
            Page::Visualizer => {
                let now = config.visualizer_options;
                let mut items = Vec::new();
                if !self.scenes.is_empty() {
                    items.extend([
                        Check(
                            text("menu-visuals"),
                            self.visuals.is_some(),
                            Command::ToggleVisuals,
                        ),
                        Submenu(text("menu-scenes"), Page::Scenes),
                        Separator,
                    ]);
                }
                let modes = [
                    ("menu-visualizer-spectrum", Mode::Spectrum),
                    ("menu-visualizer-oscilloscope", Mode::Oscilloscope),
                    ("menu-visualizer-off", Mode::Off),
                ]
                .map(|(key, mode)| {
                    let chosen = config.visualizer == mode;
                    Check(text(key), chosen, Command::SetVisualizer(mode))
                });
                items.extend(modes);
                if config.modern.on {
                    let peaks = !now.peaks;
                    items.extend([
                        Separator,
                        Check(
                            text("menu-bars-peaks"),
                            now.peaks,
                            Command::SetVisualizerOptions(Options { peaks, ..now }),
                        ),
                        Submenu(text("menu-bar-fall"), Page::BarFall),
                        Submenu(text("menu-peak-fall"), Page::PeakFall),
                    ]);
                    items.splice(0..0, [Back(text("menu-back"), Page::Main), Separator]);
                    return items;
                }
                let option = |key: &str, chosen: bool, options: Options| {
                    Check(text(key), chosen, Command::SetVisualizerOptions(options))
                };
                items.push(Separator);
                items.extend(
                    [
                        ("menu-bars-normal", Style::Normal),
                        ("menu-bars-fire", Style::Fire),
                        ("menu-bars-line", Style::Line),
                    ]
                    .map(|(key, style)| option(key, now.style == style, Options { style, ..now })),
                );
                items.push(Separator);
                let (thin, peaks) = (!now.thin, !now.peaks);
                items.extend([
                    option("menu-bars-thin", now.thin, Options { thin, ..now }),
                    option("menu-bars-peaks", now.peaks, Options { peaks, ..now }),
                    Submenu(text("menu-bar-fall"), Page::BarFall),
                    Submenu(text("menu-peak-fall"), Page::PeakFall),
                    Separator,
                ]);
                items.extend(
                    [
                        ("menu-wave-dots", Wave::Dots),
                        ("menu-wave-lines", Wave::Lines),
                        ("menu-wave-solid", Wave::Solid),
                    ]
                    .map(|(key, wave)| option(key, now.wave == wave, Options { wave, ..now })),
                );
                items.push(Separator);
                items.push(Submenu(text("menu-shade"), Page::ShadeVisualizer));
                items
            }
            Page::Scenes => {
                let mut items = vec![
                    Check(
                        text("menu-full-screen"),
                        self.is_full_screen(),
                        Command::ToggleFullScreen,
                    ),
                    Check(
                        text("menu-scenes-auto"),
                        config.visuals.auto,
                        Command::ToggleSceneChanges,
                    ),
                    Separator,
                ];
                let shown = self.scene();
                let code = self.i18n.code();
                items.extend(self.scenes.iter().map(|scene| {
                    let name = scene.name(&code).to_owned();
                    let chosen = shown.as_ref() == Some(scene);
                    Check(name, chosen, Command::SetScene(scene.clone()))
                }));
                items
            }
            Page::ShadeVisualizer => [
                ("menu-visualizer-spectrum", Mode::Spectrum),
                ("menu-visualizer-oscilloscope", Mode::Oscilloscope),
                ("menu-visualizer-meter", Mode::Meter),
                ("menu-visualizer-off", Mode::Off),
            ]
            .map(|(key, mode)| {
                let chosen = config.shade_visualizer == mode;
                Check(text(key), chosen, Command::SetShadeVisualizer(mode))
            })
            .into(),
            Page::BarFall | Page::PeakFall => {
                let now = config.visualizer_options;
                let keys = [
                    "menu-fall-slowest",
                    "menu-fall-slow",
                    "menu-fall-medium",
                    "menu-fall-fast",
                    "menu-fall-fastest",
                ];
                let speeds = keys.into_iter().zip(Speed::ALL);
                let items = speeds.map(|(key, speed)| {
                    let mut options = now;
                    let option = match menu.page {
                        Page::BarFall => &mut options.bar_fall,
                        _ => &mut options.peak_fall,
                    };
                    let chosen = std::mem::replace(option, speed) == speed;
                    Check(text(key), chosen, Command::SetVisualizerOptions(options))
                });
                items.collect()
            }
            Page::Output => {
                let mut items = vec![
                    Check(
                        text("menu-output-system"),
                        config.output.is_none(),
                        Command::SetOutput(None),
                    ),
                    Separator,
                ];
                let found = menu.outputs.get().map_or(&[][..], Vec::as_slice);
                let chosen = |device: &Device| {
                    let chosen = config.output.as_ref();
                    chosen.is_some_and(|chosen| chosen.id == device.id)
                };
                // The chosen one may be unplugged: it is used again once it is back.
                let missing = config.output.iter().filter(|_| !found.iter().any(chosen));
                items.extend(found.iter().chain(missing).map(|device| {
                    let command = Command::SetOutput(Some(device.clone()));
                    Check(end_of(&device.name), chosen(device), command)
                }));
                items
            }
            Page::Presets => {
                let gains = &config.equalizer;
                let same = |p: &Preset| p.bands == gains.bands && p.preamp == gains.preamp;
                let item = |p: Preset| Check(p.name.clone(), same(&p), Command::SetPreset(p));
                let mut items = vec![
                    Action(text("menu-presets"), Command::ShowPresets),
                    Action(text("menu-preset-load"), Command::Ask(Request::LoadPreset)),
                    Action(text("menu-preset-save"), Command::Ask(Request::SavePreset)),
                    Separator,
                ];
                if let Some(file) = self.current_file() {
                    items.push(Action(text("menu-preset-file"), Command::SaveFilePreset));
                    if self.presets.for_file(&file).is_some() {
                        let name = text("menu-preset-file-remove");
                        items.push(Action(name, Command::RemoveFilePreset));
                    }
                }
                items.push(Action(
                    text("menu-preset-default"),
                    Command::SaveDefaultPreset,
                ));
                if self.presets.default.is_some() {
                    let name = text("menu-preset-default-remove");
                    items.push(Action(name, Command::RemoveDefaultPreset));
                }
                items.push(Separator);
                let (frequencies, chosen) = match gains.frequencies {
                    Frequencies::Classic => (Frequencies::Iso, false),
                    Frequencies::Iso => (Frequencies::Classic, true),
                };
                items.push(Check(
                    text("menu-iso"),
                    chosen,
                    Command::SetFrequencies(frequencies),
                ));
                items.push(Separator);
                items.extend(self.presets.presets().iter().cloned().map(item));
                if !self.presets.presets().is_empty() {
                    items.push(Separator);
                }
                items.extend(presets::builtin().map(|preset| {
                    let name = self.i18n.preset(&preset.name);
                    Check(name, same(&preset), Command::SetPreset(preset))
                }));
                return items;
            }
            Page::Add => {
                let sources = self.sources().into_iter().map(|plugin| {
                    let description = &plugin.description;
                    let name = description.texts(&self.i18n.code()).name;
                    let command = Command::ShowSource(description.id.clone());
                    Action(format!("{name}..."), command)
                });
                let mut items = vec![
                    Action(
                        text("display-hint-add-files"),
                        Command::Ask(Request::AddFiles),
                    ),
                    Action(
                        text("display-hint-add-folder"),
                        Command::Ask(Request::AddFolder),
                    ),
                    Action(text("display-hint-add-address"), Command::AddAddress),
                ];
                items.extend(sources);
                items.extend([
                    Separator,
                    Action(text("display-hint-list-new"), Command::ClearPlaylist),
                    Action(
                        text("display-hint-list-load"),
                        Command::Ask(Request::LoadPlaylist),
                    ),
                    Action(
                        text("display-hint-list-save"),
                        Command::Ask(Request::SavePlaylist),
                    ),
                ]);
                return items;
            }
            Page::Lines => {
                return vec![
                    Action(text("menu-file-info"), Command::ShowInfo),
                    Action(text("menu-queue"), Command::ToggleSelectedQueued),
                    Action(text("menu-bookmark-add"), Command::AddBookmarks),
                    Action(text("menu-edit-entry"), Command::EditEntry),
                    Separator,
                    Action(
                        text("display-hint-remove-selected"),
                        Command::RemoveSelected,
                    ),
                    Action(text("display-hint-crop"), Command::CropToSelected),
                    Action(text("menu-remove-duplicates"), Command::RemoveDuplicates),
                    Action(text("menu-remove-missing"), Command::RemoveMissing),
                    Separator,
                    Action(text("display-hint-select-all"), Command::SelectAll),
                    Action(text("display-hint-select-invert"), Command::InvertSelection),
                    Separator,
                    Submenu(text("display-hint-sort"), Page::Sort),
                    Action(text("menu-html"), Command::Ask(Request::SaveHtml)),
                    Action(text("menu-undo"), Command::Undo),
                ];
            }
            Page::Remove => {
                return vec![
                    Action(text("menu-remove-duplicates"), Command::RemoveDuplicates),
                    Action(text("menu-remove-missing"), Command::RemoveMissing),
                    Separator,
                    Action(text("menu-undo"), Command::Undo),
                ];
            }
            Page::Entries => {
                let mut items = vec![
                    Action(text("menu-queue"), Command::ToggleSelectedQueued),
                    Action(text("menu-edit-entry"), Command::EditEntry),
                    Action(text("menu-html"), Command::Ask(Request::SaveHtml)),
                    Separator,
                ];
                items.extend(FONT_SIZES.map(|size| {
                    let number = size.to_string();
                    let name = self.i18n.format("menu-font-size", &[("size", &number)]);
                    let chosen = config.playlist.font_size == size;
                    Check(name, chosen, Command::SetFontSize(size))
                }));
                items
            }
            Page::Sort => {
                return vec![
                    Action(text("menu-sort-title"), Command::SortByTitle),
                    Action(text("menu-sort-path"), Command::SortByPath),
                    Separator,
                    Action(text("menu-reverse"), Command::Reverse),
                    Action(text("menu-randomize"), Command::Randomize),
                    Separator,
                    Action(text("menu-undo"), Command::Undo),
                ];
            }
        };
        let parent = match menu.page {
            Page::BarFall | Page::PeakFall | Page::ShadeVisualizer | Page::Scenes => {
                Page::Visualizer
            }
            _ => Page::Main,
        };
        items.insert(0, Back(text("menu-back"), parent));
        items.insert(1, Separator);
        items
    }

    pub(super) fn show_menu(&mut self, ctx: &egui::Context) {
        let Some(mut menu) = self.menu.take() else {
            return;
        };
        let items = self.menu_items(&menu);
        let colors = Colors::new(&self.menu_colors());
        let height = |item: &Item| match item {
            Item::Separator => SEPARATOR,
            _ => ITEM,
        };
        let content: f32 = items.iter().map(height).sum();
        let font = FontId::proportional(FONT_SIZE);
        let texts = items.iter().filter_map(Item::label);
        let widths = texts.map(|text| text_width(ctx, text, font.clone()));
        let width = widths.fold(0.0, f32::max).ceil() + 1.0 + BEFORE + AFTER + 2.0 * BORDER;
        let width = width.clamp(WIDTH, MAX_WIDTH);
        let size = Vec2::new(width, (content + 2.0 * BORDER).min(MAX_HEIGHT));

        let mut builder = egui::ViewportBuilder::default()
            .with_title(&menu.title)
            .with_decorations(false)
            .with_resizable(false)
            .with_taskbar(false)
            .with_always_on_top()
            .with_window_type(egui::X11WindowType::PopupMenu)
            .with_inner_size(size);
        if let Some(position) = menu.position {
            builder = builder.with_position(inside(ctx, position, size));
        }

        let mut clicked = None;
        let id = egui::ViewportId::from_hash_of(&menu.title);
        let open = ctx.show_viewport_immediate(id, builder, |ui, _| {
            let area = ui.max_rect();
            ui.painter()
                .rect_filled(area, CornerRadius::ZERO, colors.face);
            let edge = Stroke::new(1.0, colors.edge);
            ui.painter()
                .rect_stroke(area, CornerRadius::ZERO, edge, egui::StrokeKind::Inside);
            let mut inner = ui.new_child(egui::UiBuilder::new().max_rect(area.shrink(BORDER)));
            inner.spacing_mut().item_spacing = Vec2::ZERO;
            egui::ScrollArea::vertical()
                .auto_shrink(false)
                .show(&mut inner, |ui| {
                    for item in &items {
                        if show_item(ui, item, &colors) {
                            clicked = Some(item);
                        }
                    }
                });
            let (focused, close) = ui.input(|input| {
                let close = input.key_pressed(egui::Key::Escape);
                (input.focused, close || input.viewport().close_requested())
            });
            let lost = menu.had_focus && !focused;
            menu.had_focus |= focused;
            !(close || lost)
        });
        if !menu.in_front && menu.opened.elapsed() < SETTLING {
            menu.in_front = self
                .handles
                .is_none_or(|main| main.bring_to_front(&menu.title));
            if !menu.in_front {
                ctx.request_repaint_after(RETRY);
            }
        }

        match clicked {
            Some(Item::Action(_, command) | Item::Check(_, _, command)) => {
                let command = command.clone();
                self.execute(ctx, command);
            }
            Some(Item::Submenu(_, page) | Item::Back(_, page)) => {
                menu.page = *page;
                self.menu = Some(menu);
                ctx.request_repaint();
            }
            _ if open => self.menu = Some(menu),
            _ => {}
        }
    }
}

/// Keeps the menu on the screen of the window.
fn inside(ctx: &egui::Context, position: Pos2, size: Vec2) -> Pos2 {
    // Its origin is unknown: only right when the window is on the first screen, and then the
    // menu opens on the other side of the pointer rather than over the edge.
    let Some(screen) = ctx.input(|input| input.viewport().monitor_size) else {
        return position;
    };
    let fit = |at: f32, size: f32, end: f32| {
        if at < end && at + size > end {
            (at - size - GAP).max(0.0)
        } else {
            at
        }
    };
    Pos2::new(
        fit(position.x, size.x, screen.x),
        fit(position.y, size.y, screen.y),
    )
}

fn show_item(ui: &mut egui::Ui, item: &Item, colors: &Colors) -> bool {
    let (label, mark) = match item {
        Item::Separator => {
            let size = Vec2::new(ui.available_width(), SEPARATOR);
            let (rect, _) = ui.allocate_exact_size(size, Sense::hover());
            let line = Stroke::new(1.0, colors.edge.gamma_multiply(0.6));
            ui.painter()
                .hline(rect.x_range().shrink(4.0), rect.center().y.round(), line);
            return false;
        }
        Item::Action(label, _) | Item::Submenu(label, _) | Item::Back(label, _) => (label, false),
        Item::Check(label, on, _) => (label, *on),
    };
    let size = Vec2::new(ui.available_width(), ITEM);
    let (rect, response) = ui.allocate_exact_size(size, Sense::click());
    let color = if response.hovered() {
        colors.lit_text
    } else {
        colors.text
    };
    if response.hovered() {
        ui.painter()
            .rect_filled(rect, CornerRadius::ZERO, colors.lit_face);
    }
    if mark {
        let center = Pos2::new(rect.left() + 11.0, rect.center().y);
        ui.painter().circle_filled(center, 3.0, color);
    }
    // Towards the page.
    let direction = match item {
        Item::Submenu(..) => 1.0,
        Item::Back(..) => -1.0,
        _ => 0.0,
    };
    if direction != 0.0 {
        let x = if direction > 0.0 {
            rect.right() - 11.0
        } else {
            rect.left() + 11.0
        };
        let center = Pos2::new(x, rect.center().y);
        let points = [(-2.0, -4.0), (-2.0, 4.0), (3.0, 0.0)]
            .map(|(dx, dy)| center + Vec2::new(dx * direction, dy));
        ui.painter().add(egui::Shape::convex_polygon(
            points.into(),
            color,
            Stroke::NONE,
        ));
    }
    let place = rect
        .with_min_x(rect.left() + BEFORE)
        .with_max_x(rect.right() - AFTER);
    let mut child = ui.new_child(
        egui::UiBuilder::new()
            .max_rect(place)
            .layout(egui::Layout::left_to_right(egui::Align::Center)),
    );
    let text = RichText::new(label).color(color).size(FONT_SIZE);
    child.add(
        egui::Label::new(text)
            .truncate()
            .selectable(false)
            .sense(Sense::empty()),
    );
    response.clicked()
}
