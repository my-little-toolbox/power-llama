//! Mouse cursors of the skin.

use std::collections::HashMap;
use std::time::Duration;

use eframe::egui::{self, CustomCursorImage};

use super::view::Scale;
use super::{App, Panel};
use crate::render::cursors;
use crate::skin::cursor::Frame;

/// Pictures for egui, by the name of their file and the number of the frame.
#[derive(Default)]
pub struct Cursors {
    images: HashMap<(&'static str, usize), CustomCursorImage>,
    /// Those of the skin before. egui tells pictures apart by their address: one that is still
    /// shown must not leave its own to another.
    old: HashMap<(&'static str, usize), CustomCursorImage>,
    zoom: usize,
}

impl Cursors {
    pub fn reset(&mut self) {
        self.old = std::mem::take(&mut self.images);
    }

    fn image(
        &mut self,
        key: (&'static str, usize),
        frame: &Frame,
        zoom: usize,
    ) -> CustomCursorImage {
        if self.zoom != zoom {
            self.reset();
            self.zoom = zoom;
        }
        let image = self
            .images
            .entry(key)
            .or_insert_with(|| zoomed(frame, zoom));
        image.clone()
    }
}

fn zoomed(frame: &Frame, zoom: usize) -> CustomCursorImage {
    let picture = &frame.picture;
    let mut rgba = Vec::with_capacity(picture.as_bytes().len() * zoom * zoom);
    for y in 0..picture.height {
        let mut line = Vec::new();
        for x in 0..picture.width {
            line.extend(picture.get(x, y).unwrap_or_default().repeat(zoom));
        }
        rgba.extend(line.repeat(zoom));
    }
    let pixels = |side: i32| (side as usize * zoom) as u16;
    CustomCursorImage {
        rgba: rgba.into(),
        size: [pixels(picture.width), pixels(picture.height)],
        hotspot: [pixels(frame.hotspot.0), pixels(frame.hotspot.1)],
    }
}

impl App {
    /// Shows the cursor of the zone under the pointer. A slide keeps its own while it is dragged.
    pub(super) fn update_cursor(&mut self, ctx: &egui::Context, scale: Scale) {
        let Some(pos) = ctx.input(|input| input.pointer.latest_pos()) else {
            return;
        };
        let under = self
            .locate(scale, pos)
            .map(|(panel, x, y)| (panel, self.widget(panel, x, y), x, y));
        let held = self.pressed.and_then(|(panel, widget)| {
            let (_, place) = self.panels().into_iter().find(|(p, _)| *p == panel)?;
            let (x, y) = scale.pixel(pos);
            Some((panel, widget, x - place.x, y - place.y))
        });
        let Some((panel, widget, x, y)) = held.or(under) else {
            return;
        };
        let name = match panel {
            Panel::Main => cursors::main_window(widget, x, y, self.config.main_shade),
            Panel::Equalizer => cursors::equalizer(widget, y),
            Panel::Playlist => cursors::playlist(widget, y, self.config.playlist.shade),
        };
        let Some(cursor) = self.skin.cursors.get(name) else {
            return;
        };
        let time = Duration::from_secs_f64(ctx.input(|input| input.time).max(0.0));
        let (frame, next) = cursor.at(time);
        if let Some(next) = next {
            ctx.request_repaint_after(next);
        }
        // Not twice as large in double size, as in Winamp: only dense screens need more pixels.
        let zoom = ctx.pixels_per_point().round().max(1.0) as usize;
        let image = self
            .cursors
            .image((name, frame), &cursor.frames[frame], zoom);
        ctx.set_cursor_image(Some(image));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::skin::canvas::Canvas;

    #[test]
    fn the_hot_spot_follows_the_zoom() {
        let mut picture = Canvas::new(2, 1);
        picture.set(1, 0, [1, 2, 3, 255]);
        let hotspot = (1, 0);
        let image = zoomed(&Frame { picture, hotspot }, 2);
        assert_eq!((image.size, image.hotspot), ([4, 2], [2, 0]));
        let line = [0, 0, 0, 0, 0, 0, 0, 0, 1, 2, 3, 255, 1, 2, 3, 255];
        assert_eq!(image.rgba[..], line.repeat(2));
    }
}
