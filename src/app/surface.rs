//! The windows of the system: one for each part of the player, or a single one for the three.

use std::time::{Duration, Instant};

use eframe::egui::{
    self, Pos2, Rect, Vec2, ViewportBuilder, ViewportCommand, ViewportId, WindowLevel as Level,
};

use super::modern;
use super::pointer;
use super::screens;
use super::shape::{self, Handles};
use super::view::Scale;
use super::{APP_ID, App, NAME, Panel};
use crate::config::Config;
use crate::render::layout::{self, PlaylistSize};
use crate::skin::canvas::Rect as PixelRect;

/// Before that, the system may still be placing a new window, or giving it the keyboard.
const SETTLING: Duration = Duration::from_millis(600);

/// What a window shows, and where.
#[derive(Debug, Clone, PartialEq)]
pub struct Surface {
    /// The part that gives its name to the window.
    pub window: Panel,
    pub scale: Scale,
    /// Empty for the main window when it is hidden: it is still there, for the taskbar and to own
    /// the others, but shows nothing and lets clicks through.
    pub panels: Vec<(Panel, PixelRect)>,
    /// In pixels of the skin.
    size: (i32, i32),
}

/// What is known of an open window.
pub struct State {
    opened: Instant,
    /// Where it opened. Not where it is now: egui would move it back there.
    at: Option<Pos2>,
    /// Where it is on the desktop, in the units of `pointer.rs`.
    pub place: Option<Rect>,
    /// See `pointer::unit`.
    pub unit: f32,
    /// The system gave it the keyboard when it opened, and it was given back.
    calmed: bool,
    /// Of what its shape was made.
    pub shaped: Option<Surface>,
}

impl State {
    fn new(at: Option<Pos2>) -> Self {
        Self {
            opened: Instant::now(),
            at,
            place: None,
            unit: 1.0,
            calmed: false,
            shaped: None,
        }
    }

    fn is_settling(&self) -> bool {
        self.opened.elapsed() < SETTLING
    }
}

/// Places of parts, one under the other.
fn stack(config: &Config, shown: impl Fn(Panel) -> bool) -> Vec<(Panel, PixelRect)> {
    let mut y = 0;
    let parts = Panel::ALL.into_iter().filter(|panel| shown(*panel));
    parts
        .map(|panel| {
            let (width, height) = size(config, panel);
            let place = PixelRect::new(0, y, width, height);
            y += height;
            (panel, place)
        })
        .collect()
}

fn size(config: &Config, panel: Panel) -> (i32, i32) {
    let shade = match panel {
        Panel::Main => config.main_shade,
        Panel::Equalizer => config.equalizer.shade,
        Panel::Playlist => {
            let size = playlist_size(config);
            return (size.width, size.height);
        }
    };
    let height = if shade {
        layout::SHADE_HEIGHT
    } else {
        layout::HEIGHT
    };
    (layout::WIDTH, height)
}

pub fn playlist_size(config: &Config) -> PlaylistSize {
    let playlist = &config.playlist;
    PlaylistSize::new(playlist.steps_x, playlist.steps_y, playlist.shade)
        .with_font(playlist.font_size)
}

pub(super) fn is_visible(config: &Config, panel: Panel) -> bool {
    match panel {
        Panel::Main => config.main_visible,
        Panel::Equalizer => config.equalizer.visible,
        Panel::Playlist => config.playlist.visible,
    }
}

pub(super) fn position(config: &mut Config, panel: Panel) -> &mut Option<[f32; 2]> {
    match panel {
        Panel::Main if config.modern.on && config.modern.small => &mut config.modern.small_position,
        Panel::Main if config.modern.on => &mut config.modern.position,
        Panel::Main => &mut config.position,
        Panel::Equalizer => &mut config.equalizer.position,
        Panel::Playlist => &mut config.playlist.position,
    }
}

impl Surface {
    /// `window`: the main one has the three parts when they are attached.
    pub fn new(ctx: &egui::Context, config: &Config, window: Panel) -> Self {
        let attached = config.is_attached();
        let panels = stack(config, |panel| {
            (panel == window || attached) && is_visible(config, panel)
        });
        Self::of(ctx, config, window, panels)
    }

    /// The visible parts one under the other, attached or not.
    fn stacked(ctx: &egui::Context, config: &Config) -> Self {
        // The main window keeps its place when it is hidden.
        let hidden = |panel| panel == Panel::Main && !config.is_attached();
        let panels = stack(config, |panel| hidden(panel) || is_visible(config, panel));
        Self::of(ctx, config, Panel::Main, panels)
    }

    fn of(
        ctx: &egui::Context,
        config: &Config,
        window: Panel,
        panels: Vec<(Panel, PixelRect)>,
    ) -> Self {
        let places = || panels.iter().map(|(_, place)| place);
        let width = places().map(|place| place.w).max();
        let size = match width {
            Some(width) => (width, places().map(|place| place.h).sum()),
            // Hidden, it keeps its size.
            None => size(config, window),
        };
        Self {
            window,
            scale: Scale::new(ctx, config.double_size),
            panels,
            size,
        }
    }

    /// In points.
    pub fn size(&self) -> Vec2 {
        let (width, height) = self.size;
        self.scale.rect(PixelRect::new(0, 0, width, height)).size()
    }

    pub fn place(&self, panel: Panel) -> Option<PixelRect> {
        let mut places = self.panels.iter();
        places.find(|(p, _)| *p == panel).map(|(_, place)| *place)
    }

    /// Part under a point, and the point in this part, in pixels of the skin.
    pub fn locate(&self, pos: Pos2) -> Option<(Panel, i32, i32)> {
        let (x, y) = self.scale.pixel(pos);
        self.panels.iter().find_map(|(panel, place)| {
            place
                .contains(x, y)
                .then_some((*panel, x - place.x, y - place.y))
        })
    }
}

/// Of the main window, in points.
pub(super) fn main_size(ctx: &egui::Context, config: &Config) -> Vec2 {
    if config.modern.on && config.modern.small {
        modern::SMALL
    } else if config.modern.on {
        config.modern.size.into()
    } else {
        Surface::new(ctx, config, Panel::Main).size()
    }
}

/// Where the main window goes when the player takes the place of the splash screen. `None`: the
/// system decides. The saved places come back on the screens.
pub fn first_position(ctx: &egui::Context, config: &mut Config, screens: &[Rect]) -> Option<Pos2> {
    // Without it, the system does not let programs know where they are, nor choose.
    let splash = ctx.input(|input| input.viewport().outer_rect)?;
    let modern = config.modern.on;
    if position(config, Panel::Main).is_none() {
        let size = if modern {
            main_size(ctx, config)
        } else {
            Surface::stacked(ctx, config).size()
        };
        let at = (splash.center() - size / 2.0).max(Pos2::ZERO);
        *position(config, Panel::Main) = Some(at.into());
    }
    let unit = pointer::unit(ctx);
    let places = Panel::ALL.map(|panel| {
        let has_window = panel == Panel::Main || !(config.is_attached() || modern);
        let at = position(config, panel).filter(|_| has_window)?;
        let shown = panel == Panel::Main || is_visible(config, panel);
        let size = match panel {
            Panel::Main => main_size(ctx, config),
            _ => Surface::new(ctx, config, panel).size(),
        };
        shown.then(|| Rect::from_min_size(Pos2::from(at) * unit, size * unit))
    });
    let pixel = Scale::new(ctx, config.double_size).points() * unit;
    let found = screens::rescue(&places, screens, pixel);
    for panel in Panel::ALL {
        if let Some(place) = found[panel as usize].filter(|_| found != places) {
            *position(config, panel) = Some((place.min / unit).into());
        }
    }
    position(config, Panel::Main).map(Pos2::from)
}

/// Of all the windows.
pub fn level(config: &Config) -> Level {
    if config.always_on_top {
        Level::AlwaysOnTop
    } else {
        Level::Normal
    }
}

impl App {
    /// The windows of the player leave the top to the preferences while these are open: no system keeps the
    /// order of windows that are all on top.
    pub(super) fn level(&self) -> Level {
        if self.preferences.is_some() {
            Level::Normal
        } else {
            level(&self.config)
        }
    }

    pub(super) fn show_windows(&mut self, ui: &mut egui::Ui, frame: &eframe::Frame) {
        let ctx = ui.ctx().clone();
        self.handles = Handles::of(frame);
        self.update_taskbar(frame);
        self.watch_screens(&ctx, frame);
        let level = self.level();
        if std::mem::replace(&mut self.main_level, level) != level {
            ctx.send_viewport_cmd(ViewportCommand::WindowLevel(level));
        }
        let main = &mut self.windows[Panel::Main as usize];
        main.get_or_insert_with(|| State::new(None));
        if self.config.modern.on {
            self.windows[Panel::Equalizer as usize] = None;
            self.windows[Panel::Playlist as usize] = None;
            self.follow_window(&ctx, Panel::Main);
            self.show_modern(ui);
            return;
        }
        self.show_surface(ui, Panel::Main);

        let minimized = self.is_minimized(&ctx);
        for panel in [Panel::Equalizer, Panel::Playlist] {
            let separate = !self.config.is_attached() && is_visible(&self.config, panel);
            if separate && !minimized {
                self.show_window(&ctx, panel);
            } else {
                self.windows[panel as usize] = None;
                self.drag.take_if(|drag| drag.window == panel);
            }
        }
        let shown = |panel| is_visible(&self.config, panel);
        if !Panel::ALL.into_iter().any(shown) {
            // The last of the others was closed. The shape changes now: covered by other windows, the
            // main one would not be drawn again.
            self.config.main_visible = true;
            let surface = Surface::new(&ctx, &self.config, Panel::Main);
            self.update_shape(&ctx, Panel::Main, &surface);
            ctx.request_repaint();
        }
    }

    fn show_window(&mut self, ctx: &egui::Context, panel: Panel) {
        if self.windows[panel as usize].is_none() {
            let at = self.opening_position(ctx, panel);
            self.windows[panel as usize] = Some(State::new(at));
        }
        let mut builder = ViewportBuilder::default()
            .with_title(self.window_name(panel))
            .with_app_id(APP_ID)
            .with_decorations(false)
            .with_transparent(true)
            .with_resizable(false)
            .with_taskbar(false)
            .with_active(false)
            .with_window_level(self.level())
            .with_inner_size(Surface::new(ctx, &self.config, panel).size());
        if let Some(at) = self.windows[panel as usize].as_ref().and_then(|w| w.at) {
            builder = builder.with_position(at);
        }
        let closed = ctx.show_viewport_immediate(panel.viewport(), builder, |ui, _| {
            self.show_surface(ui, panel);
            ui.input(|input| input.viewport().close_requested())
        });
        if closed {
            match panel {
                Panel::Equalizer => self.config.equalizer.visible = false,
                Panel::Playlist => self.config.playlist.visible = false,
                Panel::Main => {}
            }
            ctx.request_repaint();
        }
    }

    fn window_name(&self, panel: Panel) -> String {
        let key = match panel {
            Panel::Main => return NAME.to_owned(),
            Panel::Equalizer => "menu-equalizer",
            Panel::Playlist => "menu-playlist",
        };
        format!("{} - {NAME}", self.i18n.text(key))
    }

    /// The saved position, or else the place under the other parts.
    fn opening_position(&mut self, ctx: &egui::Context, panel: Panel) -> Option<Pos2> {
        let at = if let Some(saved) = *position(&mut self.config, panel) {
            saved.into()
        } else {
            let main = Pos2::from(self.config.position?);
            let surface = Surface::stacked(ctx, &self.config);
            let place = surface.scale.rect(surface.place(panel)?);
            main + place.min.to_vec2()
        };
        let size = Surface::new(ctx, &self.config, panel).size();
        Some(self.within_reach(ctx, at, size))
    }

    /// Those that are closed follow the others too, to open again at the same place among them. In points.
    pub(super) fn move_closed_windows(&mut self, by: Vec2) {
        for panel in Panel::ALL {
            if self.windows[panel as usize].is_none()
                && let Some(at) = position(&mut self.config, panel)
            {
                *at = (Pos2::from(*at) + by).into();
            }
        }
    }

    /// Windows that leave the single one separate where they are.
    pub(super) fn change_attachment(&mut self, change: impl FnOnce(&mut Config)) {
        let before = self.config.is_attached();
        change(&mut self.config);
        if self.config.is_attached() != before {
            self.config.equalizer.position = None;
            self.config.playlist.position = None;
            self.pressed = None;
        }
    }

    fn show_surface(&mut self, ui: &mut egui::Ui, window: Panel) {
        let ctx = ui.ctx().clone();
        let surface = Surface::new(&ctx, &self.config, window);
        self.follow_window(&ctx, window);
        self.handle_input(&ctx, &surface);
        // The input may have changed what is shown.
        let surface = Surface::new(&ctx, &self.config, window);
        self.update_cursor(&ctx, &surface);
        self.update_shape(&ctx, window, &surface);
        self.paint(ui, &surface);
    }

    /// Remembers where a window is, and that it has the keyboard.
    fn follow_window(&mut self, ctx: &egui::Context, window: Panel) {
        let Some(state) = &mut self.windows[window as usize] else {
            return;
        };
        let settling = state.is_settling();
        let (focused, place, aside) = ctx.input(|input| {
            let viewport = input.viewport();
            (
                input.focused,
                viewport.outer_rect,
                // It comes back to its place.
                viewport.minimized == Some(true) || viewport.maximized == Some(true),
            )
        });
        state.unit = pointer::unit(ctx);
        state.place = place.map(|place| place * state.unit);
        if settling {
            // Opened by a click or a key in another window, which keeps the keyboard.
            if focused && window != Panel::Main && !state.calmed {
                state.calmed = true;
                ctx.send_viewport_cmd_to(ViewportId::ROOT, ViewportCommand::Focus);
            }
            ctx.request_repaint_after(SETTLING);
            return;
        }
        if focused && !self.config.is_attached() && !self.config.modern.on {
            self.active = window;
        }
        if let Some(place) = place.filter(|_| !aside) {
            *position(&mut self.config, window) = Some(place.min.into());
        }
    }

    /// The parts of a window that receive the mouse, and its link with the main one. Only when
    /// something changed.
    fn update_shape(&mut self, ctx: &egui::Context, window: Panel, surface: &Surface) {
        let Some(state) = &self.windows[window as usize] else {
            return;
        };
        if state.shaped.as_ref() == Some(surface) {
            return;
        }
        let (first, settling) = (state.shaped.is_none(), state.is_settling());
        let handles = match (self.handles, window) {
            (None, _) => return,
            (handles, Panel::Main) => handles,
            (Some(main), _) => main.find(&self.window_name(window)),
        };
        match handles {
            Some(handles) => {
                if first
                    && window != Panel::Main
                    && let Some(main) = self.handles
                {
                    handles.set_owner(main);
                }
                let density = ctx.pixels_per_point();
                let zoom = (surface.scale.points() * density).round() as i32;
                let rects = self.visible_parts(&surface.panels).map(|rects| {
                    let zoomed = |r: PixelRect| {
                        PixelRect::new(r.x * zoom, r.y * zoom, r.w * zoom, r.h * zoom)
                    };
                    rects.into_iter().map(zoomed).collect::<Vec<_>>()
                });
                shape::set(handles, rects.as_deref(), density);
            }
            // Not on the screen yet.
            None if settling => {
                ctx.request_repaint_after(Duration::from_millis(50));
                return;
            }
            None => {}
        }
        if let Some(state) = &mut self.windows[window as usize] {
            state.shaped = Some(surface.clone());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn surface(config: &Config, window: Panel) -> Surface {
        Surface::new(&egui::Context::default(), config, window)
    }

    #[test]
    fn hidden_parts_take_no_room() {
        let mut config = Config {
            attached: Some(true),
            ..Config::default()
        };
        let size = |config: &Config| surface(config, Panel::Main).size();
        assert_eq!(size(&config), Vec2::new(275.0, 116.0 + 116.0 + 232.0));
        config.equalizer.visible = false;
        config.playlist.shade = true;
        config.playlist.steps_x = 2;
        assert_eq!(size(&config), Vec2::new(325.0, 116.0 + 14.0));
    }

    #[test]
    fn without_the_main_window() {
        let mut config = Config {
            attached: Some(false),
            main_visible: false,
            ..Config::default()
        };
        // It shows nothing, but keeps its size.
        let main = surface(&config, Panel::Main);
        assert_eq!(main.panels, []);
        assert_eq!(main.size(), Vec2::new(275.0, 116.0));
        assert_eq!(main.locate(Pos2::new(3.0, 5.0)), None);
        assert_eq!(surface(&config, Panel::Playlist).panels.len(), 1);
        // Attached, the others take its place.
        config.attached = Some(true);
        let main = surface(&config, Panel::Main);
        assert_eq!(main.window, Panel::Main);
        assert_eq!(main.size(), Vec2::new(275.0, 116.0 + 232.0));
        assert_eq!(
            main.locate(Pos2::new(3.0, 5.0)),
            Some((Panel::Equalizer, 3, 5))
        );
    }

    #[test]
    fn the_hidden_main_window_keeps_its_place() {
        let mut config = Config {
            main_visible: false,
            ..Config::default()
        };
        let top = |config: &Config| {
            let surface = Surface::stacked(&egui::Context::default(), config);
            surface.place(Panel::Equalizer).unwrap().y
        };
        assert_eq!(top(&config), 116);
        config.attached = Some(true);
        assert_eq!(top(&config), 0);
    }

    #[test]
    fn separate_windows_have_one_part_each() {
        let config = Config {
            attached: Some(false),
            ..Config::default()
        };
        for window in Panel::ALL {
            let surface = surface(&config, window);
            assert_eq!(surface.panels.len(), 1);
            let place = surface.place(window).unwrap();
            assert_eq!((place.x, place.y), (0, 0));
            assert_eq!(surface.locate(Pos2::new(3.0, 5.0)), Some((window, 3, 5)));
        }
    }

    #[test]
    fn attached_by_default_only_where_the_system_places_windows() {
        let mut config = Config::default();
        assert!(!config.is_attached());
        config.system_places = true;
        assert!(config.is_attached());
        config.attached = Some(false);
        assert!(!config.is_attached());
    }

    #[test]
    fn together_in_a_single_window_or_where_they_are() {
        let mut config = Config {
            attached: Some(true),
            ..Config::default()
        };
        let state = |config: &Config| (config.is_attached(), config.moves_together());
        assert_eq!(state(&config), (true, false));
        config.keep_arrangement = true;
        assert_eq!(state(&config), (false, true));
        // Programs cannot move windows there: a single one is the only way.
        config.system_places = true;
        assert_eq!(state(&config), (true, false));
        config.system_places = false;
        config.attached = Some(false);
        assert_eq!(state(&config), (false, false));
    }

    #[test]
    fn positions_are_kept() {
        let mut config = Config::default();
        *position(&mut config, Panel::Playlist) = Some([-120.0, 40.5]);
        let read: Config = toml::from_str(&toml::to_string(&config).unwrap()).unwrap();
        assert_eq!(read.playlist.position, Some([-120.0, 40.5]));
        assert_eq!(read.position, None);
    }
}
