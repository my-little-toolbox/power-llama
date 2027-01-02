//! What the program asks when it starts, until someone answers: the classic windows, or the modern view.

use eframe::egui::{
    self, Color32, FontId, Key, Pos2, Rect, Role, Sense, Stroke, StrokeKind, TextureHandle, Vec2,
    WidgetInfo, text::LayoutJob,
};

use super::splash::{DARK_GRAY, ORANGE, SIZE, WHOLE, load};
use crate::i18n::I18n;

const CLASSIC: &[u8] = include_bytes!("../../docs/screenshot.png");
/// At twice the size where it is shown, for dense screens.
const MODERN: &[u8] = include_bytes!("../../assets/view-modern.png");

const CARD: Vec2 = Vec2::new(296.0, 288.0);
/// Between the cards, and around them.
const SPACE: f32 = 16.0;
const TOP: f32 = 54.0;
const PICTURE: Vec2 = Vec2::new(272.0, 200.0);

const GRAY: Color32 = Color32::from_rgb(0x34, 0x34, 0x38);
const LIGHT_GRAY: Color32 = Color32::from_rgb(0x42, 0x42, 0x48);

pub struct Choice {
    classic: TextureHandle,
    modern: TextureHandle,
}

impl Choice {
    pub fn new(ctx: &egui::Context) -> Self {
        Self {
            classic: load(ctx, "classic view", CLASSIC),
            modern: load(ctx, "modern view", MODERN),
        }
    }

    /// In the place of the splash screen. Returns whether the modern view was chosen, once one was.
    pub fn show(&self, ui: &mut egui::Ui, i18n: &I18n) -> Option<bool> {
        let whole = Rect::from_min_size(Pos2::ZERO, SIZE);
        ui.painter().rect_filled(whole, 0.0, DARK_GRAY);
        let center = whole.center().x;
        let width = SIZE.x - 2.0 * SPACE;
        let title = i18n.text("first-title");
        write(ui, title, 19.0, Color32::WHITE, (center, 16.0), width);
        let later = i18n.text("first-later");
        let under = TOP + CARD.y + 14.0;
        write(ui, later, 12.5, Color32::GRAY, (center, under), width);

        let cards = [
            (&self.classic, "first-classic", "first-classic-about"),
            (&self.modern, "first-modern", "first-modern-about"),
        ];
        let mut chosen = None;
        for (is_modern, (picture, name, about)) in [false, true].into_iter().zip(cards) {
            let left = if is_modern {
                center + SPACE / 2.0
            } else {
                center - SPACE / 2.0 - CARD.x
            };
            let place = Rect::from_min_size(Pos2::new(left, TOP), CARD);
            let (name, about) = (i18n.text(name), i18n.text(about));
            let card = ui.interact(place, ui.scope_id().with(is_modern), Sense::click());
            card.widget_info(|| {
                WidgetInfo::labeled(Role::Button, true, format!("{name}. {about}"))
            });
            let key = if is_modern {
                Key::ArrowRight
            } else {
                Key::ArrowLeft
            };
            if ui.input(|input| input.key_pressed(key)) {
                card.request_focus();
            }
            let is_lit = card.hovered() || card.has_focus();
            let painter = ui.painter();
            painter.rect_filled(place, 10.0, if is_lit { LIGHT_GRAY } else { GRAY });
            if is_lit {
                let stroke = Stroke::new(2.0, ORANGE);
                painter.rect_stroke(place, 10.0, stroke, StrokeKind::Inside);
            }
            let room = Rect::from_min_size(place.min + Vec2::splat(12.0), PICTURE);
            let size = picture.resolution_vec2();
            let size = size * (room.size() / size).min_elem();
            let picture_place = Rect::from_center_size(room.center(), size);
            painter.image(picture.id(), picture_place, WHOLE, Color32::WHITE);
            let middle = place.center().x;
            let y = room.bottom() + 8.0;
            write(ui, name, 16.0, ORANGE, (middle, y), PICTURE.x);
            let at = (middle, y + 23.0);
            write(ui, about, 12.5, Color32::LIGHT_GRAY, at, PICTURE.x);
            if card.clicked() {
                chosen = Some(is_modern);
            }
        }
        chosen
    }
}

/// Lines of texts, centered below a place.
fn write(ui: &egui::Ui, text: String, size: f32, ink: Color32, (x, y): (f32, f32), width: f32) {
    let mut lines = LayoutJob::simple(text, FontId::proportional(size), ink, width);
    lines.halign = egui::Align::Center;
    let lines = ui.painter().layout_job(lines);
    ui.painter().galley(Pos2::new(x, y), lines, ink);
}
