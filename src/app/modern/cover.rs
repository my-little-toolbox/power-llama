//! The cover of what plays, or Llamelody when it has none.

use std::path::PathBuf;

use eframe::egui::{self, Pos2, Rect, TextureHandle, Vec2, ViewportId};

use super::dress::{Dress, radius};
use crate::app::{App, splash};
use crate::audio::stream::is_address;
use crate::playlist::cover::Covers;

/// Her part of the picture of the splash screen, which is 1280 x 720.
const LLAMELODY: Rect = Rect::from_min_max(
    Pos2::new(290.0 / 1280.0, 0.0),
    Pos2::new(930.0 / 1280.0, 640.0 / 720.0),
);

#[derive(Default)]
pub(super) struct Cover {
    covers: Option<Covers>,
    /// The file whose cover was asked for.
    file: Option<PathBuf>,
    picture: Option<TextureHandle>,
    llamelody: Option<TextureHandle>,
}

/// The middle of a picture, as a square.
fn middle(size: Vec2) -> Rect {
    let side = size.min_elem();
    let shown = Vec2::splat(side) / size.max(Vec2::splat(1.0));
    Rect::from_center_size(Pos2::new(0.5, 0.5), shown)
}

impl App {
    /// Asks for the cover of what plays. That of the song before stays until it is known: in an album, it is
    /// the same.
    fn follow_cover(&mut self, ctx: &egui::Context) {
        let current = self.playlist.current().map(|entry| &entry.path);
        let current = current.filter(|path| !is_address(path));
        let cover = &mut self.modern.cover;
        if cover.file.as_ref() != current {
            cover.file = current.cloned();
            match current {
                Some(path) => {
                    let covers = cover.covers.get_or_insert_with(|| {
                        let ctx = ctx.clone();
                        Covers::new(move || ctx.request_repaint_of(ViewportId::ROOT))
                    });
                    covers.request(path.clone());
                }
                None => cover.picture = None,
            }
        }
        while let Some((path, found)) = cover.covers.as_ref().and_then(Covers::next_result) {
            // Another one is on its way otherwise.
            if cover.file.as_ref() == Some(&path) {
                cover.picture = found.map(|found| splash::show(ctx, "cover", &found));
            }
        }
    }

    pub(super) fn show_cover(&mut self, ui: &egui::Ui, theme: &Dress, square: Rect) {
        self.follow_cover(ui.ctx());
        let cover = &mut self.modern.cover;
        let (picture, uv) = match &cover.picture {
            Some(picture) => (picture, middle(picture.resolution_vec2())),
            None if let Some(own) = theme.picture(&theme.cover.placeholder) => {
                (own, middle(own.resolution_vec2()))
            }
            None => {
                let llamelody = cover
                    .llamelody
                    .get_or_insert_with(|| splash::load(ui.ctx(), "llamelody", splash::PICTURE));
                (&*llamelody, LLAMELODY)
            }
        };
        let source = egui::load::SizedTexture::new(picture.id(), square.size());
        egui::Image::from_texture(source)
            .uv(uv)
            .corner_radius(radius(theme.cover.rounding))
            .paint_at(ui, square);
        let corner = radius(theme.cover.rounding);
        theme.border(ui.painter(), square, corner, theme.cover.border);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shows_the_middle_of_a_picture() {
        let whole = Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0));
        assert_eq!(middle(Vec2::splat(300.0)), whole);
        let wide = Rect::from_min_max(Pos2::new(0.25, 0.0), Pos2::new(0.75, 1.0));
        assert_eq!(middle(Vec2::new(400.0, 200.0)), wide);
        let tall = Rect::from_min_max(Pos2::new(0.0, 0.25), Pos2::new(1.0, 0.75));
        assert_eq!(middle(Vec2::new(200.0, 400.0)), tall);
    }
}
