//! Shows the pictures of the windows, and the titles of the playlist.

use std::time::Duration;

use eframe::egui::{
    self, Align2, Color32, ColorImage, FontId, Pos2, Rect, TextureHandle, TextureOptions, Vec2,
    ViewportCommand,
};

use super::{App, MESSAGE, NAME, Panel};
use crate::config::Config;
use crate::render::duration_text;
use crate::render::equalizer::{self, EqualizerView};
use crate::render::layout::{self, PlaylistSize, Widget};
use crate::render::main_window::{self, MainView, Playback};
use crate::render::playlist::{self, PlaylistView};
use crate::skin::canvas::{Canvas, Color, Rect as PixelRect};
use crate::skin::text::CHAR_WIDTH;

/// Between two moves of a title too long for the display.
const TITLE_STEP: Duration = Duration::from_millis(220);
/// Of the visualizer.
const FRAME: Duration = Duration::from_millis(33);
/// Height of the titles of the playlist, in pixels of the skin.
const FONT_SIZE: f32 = 9.5;

/// Points of egui for a pixel of the skin.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Scale(f32);

impl Scale {
    pub fn new(ctx: &egui::Context, double: bool) -> Self {
        Self::for_density(ctx.pixels_per_point(), double)
    }

    /// Whole pixels of the screen, for a sharp picture on any density.
    fn for_density(density: f32, double: bool) -> Self {
        let pixels = density.round().max(1.0) * if double { 2.0 } else { 1.0 };
        Self(pixels / density)
    }

    pub fn pixel(self, pos: Pos2) -> (i32, i32) {
        (
            (pos.x / self.0).floor() as i32,
            (pos.y / self.0).floor() as i32,
        )
    }

    fn rect(self, rect: PixelRect) -> Rect {
        let min = Pos2::new(rect.x as f32, rect.y as f32) * self.0;
        Rect::from_min_size(min, Vec2::new(rect.w as f32, rect.h as f32) * self.0)
    }
}

#[derive(Default)]
pub struct Textures([Option<TextureHandle>; 3]);

fn playlist_size(config: &Config) -> PlaylistSize {
    let playlist = &config.playlist;
    PlaylistSize::new(playlist.steps_x, playlist.steps_y, playlist.shade)
}

/// Places of the visible parts, one under the other.
fn panels(config: &Config) -> Vec<(Panel, PixelRect)> {
    let height = |shade: bool| {
        if shade {
            layout::SHADE_HEIGHT
        } else {
            layout::HEIGHT
        }
    };
    let mut panels = Vec::new();
    let mut y = 0;
    let mut add = |panel, width, height| {
        panels.push((panel, PixelRect::new(0, y, width, height)));
        y += height;
    };
    add(Panel::Main, layout::WIDTH, height(config.main_shade));
    if config.equalizer.visible {
        add(
            Panel::Equalizer,
            layout::WIDTH,
            height(config.equalizer.shade),
        );
    }
    if config.playlist.visible {
        let size = playlist_size(config);
        add(Panel::Playlist, size.width, size.height);
    }
    panels
}

fn window_size(config: &Config) -> (i32, i32) {
    let panels = panels(config);
    let width = panels.iter().map(|(_, rect)| rect.w).max().unwrap_or(0);
    (width, panels.iter().map(|(_, rect)| rect.h).sum())
}

/// Before the density of the screen is known: corrected with the first picture.
pub fn initial_size(config: &Config) -> Vec2 {
    let (width, height) = window_size(config);
    Vec2::new(width as f32, height as f32) * Scale::for_density(1.0, config.double_size).0
}

fn color(color: Color) -> Color32 {
    Color32::from_rgb(color[0], color[1], color[2])
}

impl App {
    pub(super) fn playlist_size(&self) -> PlaylistSize {
        playlist_size(&self.config)
    }

    pub(super) fn panels(&self) -> Vec<(Panel, PixelRect)> {
        panels(&self.config)
    }

    pub(super) fn update_visualizer(&mut self, ctx: &egui::Context) {
        if self.playback == Playback::Playing {
            let dt = ctx.input(|input| input.stable_dt);
            let rate = self.metadata.hertz.unwrap_or(44100);
            let engine = &self.engine;
            self.visualizer
                .update(|samples| engine.latest_samples(samples), rate, dt);
            ctx.request_repaint_after(FRAME);
        } else if self.playback == Playback::Paused {
            // The time blinks.
            ctx.request_repaint_after(Duration::from_millis(250));
        }
    }

    fn pressed_in(&self, panel: Panel) -> Option<Widget> {
        let (pressed, widget) = self.pressed?;
        // A slide stays lit while it is dragged, wherever the pointer goes.
        let slide = matches!(
            widget,
            Widget::Position
                | Widget::Volume
                | Widget::Balance
                | Widget::EqSlider(_)
                | Widget::Scroll
        );
        (pressed == panel && (self.hovered || slide)).then_some(widget)
    }

    /// Shown time in seconds, and whether it is what remains.
    fn time(&self) -> Option<(u64, bool)> {
        if self.playback == Playback::Stopped {
            return None;
        }
        let elapsed = self.engine.position().as_secs();
        match self.duration() {
            Some(duration) if self.config.time_remaining => {
                Some((duration.saturating_sub(elapsed), true))
            }
            _ => Some((elapsed, false)),
        }
    }

    /// `1. Artist - Title (3:45)`
    fn title(&self) -> String {
        let Some(entry) = self.playlist.current() else {
            return format!("{NAME} {}", env!("CARGO_PKG_VERSION"));
        };
        let number = self.playlist.current_index().map_or(0, |i| i + 1);
        let duration = self
            .duration()
            .map(|seconds| format!(" ({})", duration_text(seconds)));
        format!("{number}. {}{}", entry.title, duration.unwrap_or_default())
    }

    fn main_view(&self, focused: bool) -> MainView {
        let playing = self.playback != Playback::Stopped;
        let position = || {
            let duration = self.duration()? as f32;
            Some((self.engine.position().as_secs_f32() / duration).min(1.0))
        };
        let message = self.message.as_ref().map(|(text, _)| text.clone());
        let scrolled = self.started.elapsed().as_millis() / TITLE_STEP.as_millis();
        let blink =
            self.playback == Playback::Paused && self.started.elapsed().as_millis() / 1000 % 2 == 1;
        let known = |value: Option<u32>| value.filter(|_| playing);
        MainView {
            shade: self.config.main_shade,
            focused,
            pressed: self.pressed_in(Panel::Main),
            playback: self.playback,
            time: self.time().filter(|_| !blink),
            title_offset: match (&message, &self.message) {
                (Some(_), Some((_, since))) => {
                    // A message starts from its beginning, and waits a little.
                    let steps = since.elapsed().as_millis() / TITLE_STEP.as_millis();
                    steps.saturating_sub(4) as usize
                }
                _ => scrolled as usize,
            },
            title: message.unwrap_or_else(|| self.title()),
            kbps: known(self.metadata.kbps),
            khz: known(self.metadata.hertz).map(|hertz| hertz / 1000),
            channels: self.metadata.channels.filter(|_| playing),
            position: if playing {
                self.seeking.or_else(position)
            } else {
                None
            },
            volume: self.config.volume,
            balance: self.config.balance,
            shuffle: self.config.shuffle,
            repeat: self.config.repeat,
            equalizer: self.config.equalizer.visible,
            playlist: self.config.playlist.visible,
            on_top: self.config.always_on_top,
            double_size: self.config.double_size,
        }
    }

    fn equalizer_view(&self, focused: bool) -> EqualizerView {
        let equalizer = &self.config.equalizer;
        EqualizerView {
            shade: equalizer.shade,
            focused,
            pressed: self.pressed_in(Panel::Equalizer),
            on: equalizer.on,
            auto: equalizer.auto,
            preamp: equalizer.preamp,
            bands: equalizer.bands,
            volume: self.config.volume,
            balance: self.config.balance,
        }
    }

    fn playlist_view(&self, focused: bool, pointer: Option<(i32, i32)>) -> PlaylistView {
        let size = self.playlist_size();
        let max = self.scroll_max();
        let (selected, total) = self.playlist.durations();
        let entries = self.playlist.entries().iter().skip(self.scroll);
        let rows = entries.take(size.rows()).enumerate();
        PlaylistView {
            size,
            focused,
            pressed: self.pressed_in(Panel::Playlist),
            scroll: if max == 0 {
                0.0
            } else {
                self.scroll as f32 / max as f32
            },
            selected: rows
                .filter(|(_, entry)| self.playlist.is_selected(entry.id))
                .map(|(row, _)| row as i32)
                .collect(),
            total: format!("{}/{}", duration_text(selected), duration_text(total)),
            time: self.time(),
            title: self.title(),
            duration: self.duration().map(duration_text).unwrap_or_default(),
            menu: self.playlist_menu.map(|menu| {
                let item = pointer.and_then(|(x, y)| self.playlist_menu_item(x, y));
                (menu, item)
            }),
        }
    }

    pub(super) fn paint(&mut self, ui: &mut egui::Ui, scale: Scale) {
        let ctx = ui.ctx().clone();
        if self
            .message
            .as_ref()
            .is_some_and(|(_, since)| since.elapsed() > MESSAGE)
        {
            self.message = None;
        }
        let room = (layout::TITLE_TEXT.w / CHAR_WIDTH) as usize;
        if self.message.is_some() || self.title().chars().count() > room {
            ctx.request_repaint_after(TITLE_STEP);
        }
        self.scroll = self.scroll.min(self.scroll_max());

        let (width, height) = window_size(&self.config);
        let wanted = scale.rect(PixelRect::new(0, 0, width, height)).size();
        let current = ctx.content_rect().size();
        if (wanted - current).abs().max_elem() > 0.5 {
            ctx.send_viewport_cmd(ViewportCommand::InnerSize(wanted));
        }

        let window_title = match self.playlist.current() {
            Some(_) if self.playback != Playback::Stopped => format!("{} - {NAME}", self.title()),
            _ => NAME.to_owned(),
        };
        if self.window_title != window_title {
            ctx.send_viewport_cmd(ViewportCommand::Title(window_title.clone()));
            self.window_title = window_title;
        }

        let has_focus = ctx.input(|input| input.focused);
        let pointer = ctx.input(|input| input.pointer.latest_pos());
        for (panel, place) in self.panels() {
            let focused = has_focus && self.active == panel;
            let canvas = match panel {
                Panel::Main => {
                    main_window::draw(&self.skin, &self.main_view(focused), &self.visualizer)
                }
                Panel::Equalizer => equalizer::draw(&self.skin, &self.equalizer_view(focused)),
                Panel::Playlist => {
                    let pointer = pointer.map(|pos| {
                        let (x, y) = scale.pixel(pos);
                        (x - place.x, y - place.y)
                    });
                    playlist::draw(&self.skin, &self.playlist_view(focused, pointer))
                }
            };
            let texture = self.texture(&ctx, panel, &canvas);
            let whole = Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0));
            ui.painter()
                .image(texture, scale.rect(place), whole, Color32::WHITE);
            if panel == Panel::Playlist && !self.config.playlist.shade {
                self.paint_titles(ui, scale, place);
            }
        }
    }

    fn texture(&mut self, ctx: &egui::Context, panel: Panel, canvas: &Canvas) -> egui::TextureId {
        let size = [canvas.width as usize, canvas.height as usize];
        let image = ColorImage::from_rgba_unmultiplied(size, canvas.as_bytes());
        let slot = &mut self.textures.0[panel as usize];
        match slot {
            Some(texture) => {
                texture.set(image, TextureOptions::NEAREST);
                texture.id()
            }
            None => slot
                .insert(ctx.load_texture(format!("{panel:?}"), image, TextureOptions::NEAREST))
                .id(),
        }
    }

    fn paint_titles(&self, ui: &egui::Ui, scale: Scale, place: PixelRect) {
        let size = self.playlist_size();
        let colors = &self.skin.playlist;
        let font = FontId::proportional(FONT_SIZE * scale.0);
        let current = self.playlist.current().map(|entry| entry.id);
        // An open menu covers the titles.
        let menu = self.playlist_menu.map(|menu| {
            let count = crate::skin::sprites::playlist::MENUS[menu].2;
            let first = size.menu_item(menu, 0, count);
            PixelRect::new(first.x - 3, first.y, first.w + 3, first.h * count)
        });
        let entries = self.playlist.entries().iter().enumerate();
        for (row, (index, entry)) in entries.skip(self.scroll).take(size.rows()).enumerate() {
            let line = size.row(row as i32);
            let line = PixelRect::new(line.x + 3, place.y + line.y, line.w - 6, line.h);
            let mut room = scale.rect(line);
            let covered = menu.filter(|menu| {
                let y = line.y - place.y;
                menu.y < y + line.h && menu.y + menu.h > y
            });
            let clip = |rect: Rect| ui.painter().with_clip_rect(rect);
            let color = color(if Some(entry.id) == current {
                colors.current
            } else {
                colors.normal
            });
            let middle = room.center().y;
            if let Some(seconds) = entry.seconds {
                let at = Pos2::new(room.right(), middle);
                let text = duration_text(seconds);
                let covered_time =
                    covered.is_some_and(|menu| menu.x + menu.w > line.x + line.w - 24);
                if !covered_time {
                    let drawn =
                        clip(room).text(at, Align2::RIGHT_CENTER, text, font.clone(), color);
                    room.max.x = drawn.left() - 4.0 * scale.0;
                }
            }
            let title = format!("{}. {}", index + 1, entry.title);
            let at = Pos2::new(room.left(), middle);
            let mut parts = vec![room];
            if let Some(menu) = covered {
                let hole = scale.rect(menu);
                let before = Rect::from_min_max(room.min, Pos2::new(hole.left(), room.max.y));
                let after = Rect::from_min_max(Pos2::new(hole.right(), room.min.y), room.max);
                parts = vec![before, after];
            }
            for part in parts.into_iter().filter(|part| part.width() > 0.0) {
                clip(part).text(at, Align2::LEFT_CENTER, &title, font.clone(), color);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pixels_of_the_skin_are_whole_pixels_of_the_screen() {
        for density in [1.0, 1.25, 1.5, 2.0, 2.75] {
            for double in [false, true] {
                let pixels = Scale::for_density(density, double).0 * density;
                assert!((pixels - pixels.round()).abs() < 1e-4, "{density}");
                assert!(pixels >= 1.0);
            }
        }
    }

    #[test]
    fn hidden_parts_take_no_room() {
        let mut config = Config::default();
        assert_eq!(window_size(&config), (275, 116 + 116 + 232));
        config.equalizer.visible = false;
        config.playlist.shade = true;
        config.playlist.steps_x = 2;
        assert_eq!(window_size(&config), (325, 116 + 14));
    }
}
