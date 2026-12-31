//! Shows the pictures of the windows, and the titles of the playlist.

use std::time::Duration;

use eframe::egui::{
    self, Align2, Color32, ColorImage, FontId, Pos2, Rect, TextureHandle, TextureOptions, Vec2,
    ViewportCommand,
};

use super::surface::{Surface, playlist_size};
use super::{App, MESSAGE, NAME, Panel, fonts};
use crate::playlist::Entry;
use crate::render::duration_text;
use crate::render::equalizer::{self, EqualizerView};
use crate::render::layout::{self, PlaylistSize, Widget};
use crate::render::main_window::{self, MainView, Playback};
use crate::render::playlist::{self, PlaylistView};
use crate::skin::canvas::{Canvas, Color, Rect as PixelRect};
use crate::skin::text::{self, CHAR_WIDTH, Glyph};

/// Between two moves of a title too long for the display.
pub(super) const TITLE_STEP: Duration = Duration::from_millis(220);
/// Of the visualizer.
const FRAME: Duration = Duration::from_millis(33);
/// Height of the titles of the playlist, in pixels of the skin, for a size of font.
const FONT_HEIGHT: f32 = 0.95;
/// Size of the font of the characters that the skin lacks, in its pixels: those that take two cells, and
/// the others.
const GLYPHS: (f32, f32) = (10.0, 8.0);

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

    /// Size of a pixel of the skin in points.
    pub fn points(self) -> f32 {
        self.0
    }

    pub fn pixel(self, pos: Pos2) -> (i32, i32) {
        (
            (pos.x / self.0).floor() as i32,
            (pos.y / self.0).floor() as i32,
        )
    }

    pub fn rect(self, rect: PixelRect) -> Rect {
        let min = Pos2::new(rect.x as f32, rect.y as f32) * self.0;
        Rect::from_min_size(min, Vec2::new(rect.w as f32, rect.h as f32) * self.0)
    }
}

#[derive(Default)]
pub struct Textures([Option<TextureHandle>; 3]);

pub fn image(canvas: &Canvas) -> ColorImage {
    let size = [canvas.width as usize, canvas.height as usize];
    ColorImage::from_rgba_unmultiplied(size, canvas.as_bytes())
}

pub fn color(color: Color) -> Color32 {
    Color32::from_rgb(color[0], color[1], color[2])
}

impl App {
    pub(super) fn playlist_size(&self) -> PlaylistSize {
        playlist_size(&self.config)
    }

    /// The playlist only shows it when the main window does not.
    pub(super) fn has_small_visualizer(&self) -> bool {
        !self.config.main_visible || self.config.main_shade
    }

    pub(super) fn update_visualizer(&mut self, ctx: &egui::Context) {
        if self.playback == Playback::Playing {
            let dt = ctx.input(|input| input.stable_dt);
            let rate = self.metadata.hertz.unwrap_or(44100);
            let engine = &self.engine;
            let read = |samples: &mut [[f32; 2]]| match engine.buffering() {
                // Those of the sound before.
                Some(_) => samples.fill([0.0; 2]),
                None => engine.latest_samples(samples),
            };
            self.visualizer.update(read, rate, dt);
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
    pub(super) fn title(&self) -> String {
        let Some(entry) = self.playlist.current() else {
            return format!("{NAME} {}", env!("CARGO_PKG_VERSION"));
        };
        let number = self.playlist.current_index().map_or(0, |i| i + 1);
        let duration = self
            .duration()
            .map(|seconds| format!(" ({})", duration_text(seconds)));
        let title = format!(
            "{number}. {}{}",
            self.playlist.title(entry),
            duration.unwrap_or_default()
        );
        let buffering = self.engine.buffering();
        match buffering.filter(|_| self.playback != Playback::Stopped) {
            Some(percent) => {
                let values = [("percent", &*percent.to_string()), ("title", &title)];
                self.i18n.format("display-buffering", &values)
            }
            None => title,
        }
    }

    /// What the letter under the mouse does: before the click, and while the button is down.
    fn letter_message(&self, under: Option<(Panel, i32, i32)>) -> Option<String> {
        let (Panel::Main, x, y) = under? else {
            return None;
        };
        // Something else keeps the mouse, such as a slide.
        if self
            .pressed
            .is_some_and(|(_, pressed)| !pressed.is_letter())
        {
            return None;
        }
        let config = &self.config;
        let key = match self.widget(Panel::Main, x, y) {
            Widget::ClutterO => "display-letter-options",
            Widget::ClutterA if config.always_on_top => "display-letter-not-on-top",
            Widget::ClutterA => "display-letter-on-top",
            Widget::ClutterI => "display-letter-info",
            Widget::ClutterD if config.double_size => "display-letter-normal-size",
            Widget::ClutterD => "display-letter-double-size",
            Widget::ClutterV => "display-letter-visualizer",
            _ => return None,
        };
        Some(self.i18n.text(key))
    }

    /// `under`: what the mouse is on.
    fn main_view(&self, focused: bool, under: Option<(Panel, i32, i32)>) -> MainView {
        let playing = self.playback != Playback::Stopped;
        let position = || {
            let duration = self.duration()? as f32;
            Some((self.engine.position().as_secs_f32() / duration).min(1.0))
        };
        let letter = self.letter_message(under);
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
            title_offset: match &self.message {
                _ if letter.is_some() => 0,
                Some((_, since)) => {
                    // A message starts from its beginning, and waits a little.
                    let steps = since.elapsed().as_millis() / TITLE_STEP.as_millis();
                    steps.saturating_sub(4) as usize
                }
                _ => scrolled as usize,
            },
            title: letter.or(message).unwrap_or_else(|| self.title()),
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
            visualizer: self.has_small_visualizer(),
            title: self.title(),
            duration: self.duration().map(duration_text).unwrap_or_default(),
            menu: self.playlist_menu.map(|menu| {
                let item = pointer.and_then(|(x, y)| self.playlist_menu_item(x, y));
                (menu, item)
            }),
        }
    }

    pub(super) fn paint(&mut self, ui: &mut egui::Ui, surface: &Surface) {
        let ctx = ui.ctx().clone();
        let scale = surface.scale;
        let room = (layout::TITLE_TEXT.w / CHAR_WIDTH) as usize;
        if self.message.as_ref().is_some_and(|(text, since)| {
            // Long enough to read the end, which scrolls.
            let hidden = text::width(text).saturating_sub(room) as u32;
            since.elapsed() > MESSAGE + TITLE_STEP * hidden
        }) {
            self.message = None;
        }
        if self.message.is_some() || text::width(&self.title()) > room {
            ctx.request_repaint_after(TITLE_STEP);
        }
        self.scroll = self.scroll.min(self.scroll_max());

        let wanted = surface.size();
        let current = ctx.content_rect().size();
        if (wanted - current).abs().max_elem() > 0.5 {
            ctx.send_viewport_cmd(ViewportCommand::InnerSize(wanted));
        }

        let has_focus = ctx.input(|input| input.focused);
        let pointer = ctx.input(|input| input.pointer.latest_pos());
        for (panel, place) in surface.panels.iter().copied() {
            let focused = has_focus && self.active == panel;
            let none = (Vec::new(), place);
            let (canvas, (glyphs, room)) = match panel {
                Panel::Main => {
                    let under = pointer.and_then(|pos| surface.locate(pos));
                    let view = self.main_view(focused, under);
                    let glyphs = (main_window::title_glyphs(&view), layout::TITLE_GLYPHS);
                    (
                        main_window::draw(&self.skin, &view, &self.visualizer),
                        glyphs,
                    )
                }
                Panel::Equalizer => {
                    let view = self.equalizer_view(focused);
                    (equalizer::draw(&self.skin, &view), none)
                }
                Panel::Playlist => {
                    let pointer = pointer.map(|pos| {
                        let (x, y) = scale.pixel(pos);
                        (x - place.x, y - place.y)
                    });
                    let view = self.playlist_view(focused, pointer);
                    let room = PixelRect::new(0, 0, place.w, place.h);
                    let glyphs = (playlist::shade_glyphs(&view), room);
                    (playlist::draw(&self.skin, &view, &self.visualizer), glyphs)
                }
            };
            let texture = self.texture(&ctx, panel, &canvas);
            let whole = Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0));
            ui.painter()
                .image(texture, scale.rect(place), whole, Color32::WHITE);
            self.paint_glyphs(ui, scale, place, &glyphs, room);
            if panel == Panel::Playlist && !self.config.playlist.shade {
                self.read_shown();
                self.paint_titles(ui, scale, place);
            }
        }
    }

    fn texture(&mut self, ctx: &egui::Context, panel: Panel, canvas: &Canvas) -> egui::TextureId {
        let image = image(canvas);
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

    /// The characters that the font of the skin lacks, in `room`. Both are in the pixels of the part, which
    /// is at `place`.
    fn paint_glyphs(
        &self,
        ui: &egui::Ui,
        scale: Scale,
        place: PixelRect,
        glyphs: &[Glyph],
        room: PixelRect,
    ) {
        if glyphs.is_empty() {
            return;
        }
        let there = |rect: PixelRect| {
            scale.rect(PixelRect::new(
                place.x + rect.x,
                place.y + rect.y,
                rect.w,
                rect.h,
            ))
        };
        let color = color(self.skin.text_color());
        let painter = ui.painter().with_clip_rect(there(room));
        for glyph in glyphs {
            let wide = glyph.place.w > CHAR_WIDTH;
            let size = if wide { GLYPHS.0 } else { GLYPHS.1 };
            let font = FontId::proportional(size * scale.0);
            let at = there(glyph.place).center();
            // As the skin: without capitals.
            let c = glyph.c.to_lowercase();
            painter.text(at, Align2::CENTER_CENTER, c, font, color);
        }
    }

    /// `3. Artist - Title`, then its place in the queue: `[1]`.
    pub(super) fn line_text(&self, index: usize, entry: &Entry) -> String {
        let place = self.playlist.queued(entry.id);
        let place = place.map(|place| format!(" [{}]", place + 1));
        let (number, title) = (index + 1, self.playlist.title(entry));
        format!("{number}. {title}{}", place.unwrap_or_default())
    }

    /// The lines on the screen are read before the others.
    fn read_shown(&self) {
        let entries = self.playlist.entries().iter().skip(self.scroll);
        let shown = entries.take(self.playlist_size().rows());
        self.reader
            .show(shown.filter(|entry| !entry.read).map(Entry::job).collect());
    }

    fn paint_titles(&self, ui: &egui::Ui, scale: Scale, place: PixelRect) {
        let size = self.playlist_size();
        let colors = &self.skin.playlist;
        let height = self.config.playlist.font_size as f32 * FONT_HEIGHT;
        let font = FontId::new(height * scale.0, fonts::family(ui.ctx()));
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
                let text = ui.painter().layout_no_wrap(text, font.clone(), color);
                let place = Align2::RIGHT_CENTER.anchor_size(at, text.size());
                let covered_time =
                    covered.is_some_and(|menu| scale.rect(menu).right() > place.left());
                if !covered_time {
                    clip(room).galley(place.min, text, color);
                    room.max.x = place.left() - 4.0 * scale.0;
                }
            }
            let title = self.line_text(index, entry);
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
}
