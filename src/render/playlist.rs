//! The frame of the playlist. Its titles use a font of the system: the interface draws them.

use super::layout::{self, PlaylistSize, Widget};
use super::main_window::draw_small_time;
use super::{offset, window};
use crate::skin::Skin;
use crate::skin::canvas::{Canvas, Rect};
use crate::skin::sprites::playlist as sprites;
use crate::skin::text::CHAR_WIDTH;
use crate::visualizer::Visualizer;

#[derive(Debug, Clone)]
pub struct PlaylistView {
    pub size: PlaylistSize,
    pub focused: bool,
    pub pressed: Option<Widget>,
    /// From 0 to 1.
    pub scroll: f32,
    /// Lines on the screen that are selected.
    pub selected: Vec<i32>,
    /// Duration of the selection and of the list.
    pub total: String,
    pub time: Option<(u64, bool)>,
    /// Shows the visualizer, if there is room.
    pub visualizer: bool,
    /// Title and duration of the windowshade mode.
    pub title: String,
    pub duration: String,
    /// Open menu, and the item under the pointer.
    pub menu: Option<(usize, Option<i32>)>,
}

pub fn draw(skin: &Skin, view: &PlaylistView, visualizer: &Visualizer) -> Canvas {
    let mut canvas = window(view.size.width, view.size.height);
    if view.size.shade {
        draw_shade(&mut canvas, skin, view);
    } else {
        draw_full(&mut canvas, skin, view, visualizer);
    }
    canvas
}

fn draw_shade(canvas: &mut Canvas, skin: &Skin, view: &PlaylistView) {
    let width = view.size.width;
    for x in (25..width - 50).step_by(25) {
        skin.draw(canvas, sprites::SHADE_TILE, x, 0);
    }
    skin.draw(canvas, sprites::SHADE_LEFT, 0, 0);
    skin.draw(
        canvas,
        sprites::SHADE_RIGHT.get(view.focused),
        width - 50,
        0,
    );
    let duration = view.duration.chars().count() as i32;
    let duration_x = width - 30 - duration * CHAR_WIDTH;
    let room = ((duration_x - 10) / CHAR_WIDTH).max(0) as usize;
    skin.draw_text(canvas, &shorten(&view.title, room), 5, 4);
    skin.draw_text(canvas, &view.duration, duration_x, 4);
    if view.pressed == Some(Widget::Shade) {
        skin.draw(canvas, sprites::UNSHADE_PRESSED, width - 21, 3);
    }
    if view.pressed == Some(Widget::Close) {
        skin.draw(canvas, sprites::CLOSE_PRESSED, width - 11, 3);
    }
}

fn shorten(value: &str, room: usize) -> String {
    if value.chars().count() <= room {
        return value.to_owned();
    }
    let start: String = value.chars().take(room.saturating_sub(1)).collect();
    start + "\u{2026}"
}

fn draw_full(canvas: &mut Canvas, skin: &Skin, view: &PlaylistView, visualizer: &Visualizer) {
    let (width, height) = (view.size.width, view.size.height);
    let list = view.size.list();
    canvas.fill(list, skin.playlist.normal_bg);
    for &row in &view.selected {
        canvas.fill(view.size.row(row), skin.playlist.selected_bg);
    }

    // On both sides of the title, the first tile is cut so that the others are whole.
    let title = (width - 100) / 2;
    let tile = sprites::TOP_TILE.get(view.focused);
    for (left, right) in [(25, title), (title + 100, width - 25)] {
        let first = (right - left) % 25;
        let mut cut = tile;
        cut.rect.w = first;
        skin.draw(canvas, cut, left, 0);
        for x in (left + first..right).step_by(25) {
            skin.draw(canvas, tile, x, 0);
        }
    }
    skin.draw(canvas, sprites::TOP_LEFT.get(view.focused), 0, 0);
    skin.draw(canvas, sprites::TOP_TITLE.get(view.focused), title, 0);
    skin.draw(canvas, sprites::TOP_RIGHT.get(view.focused), width - 25, 0);
    for y in (list.y..list.y + list.h).step_by(29) {
        skin.draw(canvas, sprites::LEFT_TILE, 0, y);
        skin.draw(canvas, sprites::RIGHT_TILE, width - 20, y);
    }
    let thumb = sprites::SCROLL_THUMB.get(view.pressed == Some(Widget::Scroll));
    let dy = offset(view.scroll, view.size.scroll_travel());
    skin.draw(canvas, thumb, width - 15, list.y + dy);

    let bottom = height - 38;
    for x in (125..width - 150).step_by(25) {
        skin.draw(canvas, sprites::BOTTOM_TILE, x, bottom);
    }
    if let Some(place) = view.size.visualizer() {
        let x = width - 150 - layout::VISUALIZER_ROOM;
        skin.draw(canvas, sprites::BOTTOM_VISUALIZER, x, bottom);
        if view.visualizer {
            visualizer.draw(canvas, skin, place);
        }
    }
    skin.draw(canvas, sprites::BOTTOM_LEFT, 0, bottom);
    skin.draw(canvas, sprites::BOTTOM_RIGHT, width - 150, bottom);
    // Blanks too have a look in some skins.
    let total = format!("{:<18}", shorten(&view.total, 18));
    skin.draw_text(canvas, &total, width - 143, bottom + 10);
    draw_small_time(canvas, skin, view.time, width - 82, bottom + 23);
    if view.pressed == Some(Widget::Shade) {
        skin.draw(canvas, sprites::SHADE_PRESSED, width - 21, 3);
    }
    if view.pressed == Some(Widget::Close) {
        skin.draw(canvas, sprites::CLOSE_PRESSED, width - 11, 3);
    }

    if let Some((menu, hovered)) = view.menu {
        let count = sprites::MENUS[menu].2;
        for item in 0..count {
            let Rect { x, y, .. } = view.size.menu_item(menu, item, count);
            let sprite = sprites::menu_item(menu, item, hovered == Some(item));
            skin.draw(canvas, sprite, x, y);
        }
        let first = view.size.menu_item(menu, 0, count);
        skin.draw(canvas, sprites::menu_bar(menu), first.x - 3, first.y);
    }
}
