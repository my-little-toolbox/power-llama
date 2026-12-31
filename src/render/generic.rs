//! The frame of the windows that have no bitmap of their own: gen.bmp.

use super::window;
use crate::skin::Skin;
use crate::skin::canvas::{Canvas, Rect};
use crate::skin::sprites::generic as sprites;

const TOP: i32 = 20;
const BOTTOM: i32 = 14;
const LEFT: i32 = 11;
const RIGHT: i32 = 8;
const TILE: i32 = 25;
const TITLE_Y: i32 = 4;
const SPACE: i32 = 5;
/// Lines at the top of the title bar that resize a window.
const GRIP: i32 = 3;
/// Length of a corner, along both sides.
const CORNER: i32 = 20;
/// The bitmap has the corners of the bottom side by side.
const MIN_WIDTH: i32 = 2 * 125;
const MIN_HEIGHT: i32 = 116;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GenericView<'a> {
    pub size: (i32, i32),
    pub title: &'a str,
    pub focused: bool,
    pub close_pressed: bool,
}

/// Size of a window with this room inside.
pub fn size_around(width: i32, height: i32) -> (i32, i32) {
    let size = (width + LEFT + RIGHT, height + TOP + BOTTOM);
    (size.0.max(MIN_WIDTH), size.1.max(MIN_HEIGHT))
}

/// Room inside of a window.
pub fn content((width, height): (i32, i32)) -> Rect {
    Rect::new(LEFT, TOP, width - LEFT - RIGHT, height - TOP - BOTTOM)
}

pub fn close_button(width: i32) -> Rect {
    Rect::new(width - 11, 3, 9, 9)
}

/// The edge that resizes the window from a point: -1 for the left or the top, 1 for the right or the
/// bottom, 0 for neither. The title bar moves the window, but for its first lines.
pub fn edge((width, height): (i32, i32), (x, y): (i32, i32)) -> Option<(i32, i32)> {
    let size = (width, height);
    let bar = (GRIP..TOP).contains(&y) && (GRIP..width - GRIP).contains(&x);
    let whole = Rect::new(0, 0, width, height);
    if bar
        || !whole.contains(x, y)
        || content(size).contains(x, y)
        || close_button(width).contains(x, y)
    {
        return None;
    }
    let side = |at: i32, length: i32| i32::from(at >= length - CORNER) - i32::from(at < CORNER);
    Some((side(x, width), side(y, height)))
}

pub fn draw(skin: &Skin, view: &GenericView) -> Canvas {
    let (width, height) = view.size;
    let mut canvas = window(width, height);
    let (sides, bottom) = (height - TOP - BOTTOM, height - BOTTOM);
    for y in (TOP..bottom).step_by(sprites::LEFT.rect.h as usize) {
        skin.draw(&mut canvas, sprites::LEFT, 0, y);
        skin.draw(&mut canvas, sprites::RIGHT, width - RIGHT, y);
    }
    if sides >= sprites::LEFT_END.rect.h {
        let y = bottom - sprites::LEFT_END.rect.h;
        skin.draw(&mut canvas, sprites::LEFT_END, 0, y);
        skin.draw(&mut canvas, sprites::RIGHT_END, width - RIGHT, y);
    }
    for x in (0..width).step_by(TILE as usize) {
        skin.draw(&mut canvas, sprites::BOTTOM, x, bottom);
    }
    skin.draw(&mut canvas, sprites::BOTTOM_LEFT, 0, bottom);
    skin.draw(&mut canvas, sprites::BOTTOM_RIGHT, width - 125, bottom);
    draw_title(&mut canvas, skin, view);
    canvas
}

fn draw_title(canvas: &mut Canvas, skin: &Skin, view: &GenericView) {
    let width = view.size.0;
    let letters = skin.generic_letters(view.focused);
    let letters: Vec<Option<Rect>> = view.title.chars().map(|c| letters.get(c)).collect();
    let cell = |letter: &Option<Rect>| letter.map_or(SPACE, |rect| rect.w);
    let text: i32 = letters.iter().map(cell).sum();

    let middle = (text + 7).min(width - 4 * TILE);
    let left = (width - middle) / 2 - TILE;
    let right = left + TILE + middle;
    let mut tiles = |button: crate::skin::sprites::Button, from: i32, to: i32| {
        for x in (from..to).step_by(TILE as usize) {
            let mut sprite = button.get(view.focused);
            sprite.rect.w = sprite.rect.w.min(to - x);
            skin.draw(canvas, sprite, x, 0);
        }
    };
    tiles(sprites::TOP_FILL, TILE, left);
    tiles(sprites::TOP_FILL, right + TILE, width - TILE);
    tiles(sprites::TITLE_FILL, left + TILE, right);
    for (button, x) in [
        (sprites::TOP_LEFT, 0),
        (sprites::TITLE_LEFT, left),
        (sprites::TITLE_RIGHT, right),
        (sprites::TOP_RIGHT, width - TILE),
    ] {
        skin.draw(canvas, button.get(view.focused), x, 0);
    }
    let mut x = left + TILE + 4;
    for letter in &letters {
        if x + cell(letter) > right {
            break;
        }
        if let Some(rect) = letter {
            canvas.blit(skin.sheet(sprites::SHEET), *rect, x, TITLE_Y);
        }
        x += cell(letter);
    }
    if view.close_pressed {
        let place = close_button(width);
        skin.draw(canvas, sprites::CLOSE_PRESSED, place.x, place.y);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn leaves_no_hole_around_the_content() {
        let skin = Skin::builtin();
        for size in [size_around(0, 0), size_around(300, 200), (333, 251)] {
            let view = GenericView {
                size,
                title: "About",
                focused: true,
                close_pressed: false,
            };
            let canvas = draw(&skin, &view);
            let inside = content(size);
            for (x, y) in (0..size.0).flat_map(|x| (0..size.1).map(move |y| (x, y))) {
                if !inside.contains(x, y) {
                    // Nothing of the default frame is black.
                    assert_ne!(canvas.get(x, y), Some([0, 0, 0, 255]), "{size:?} {x} {y}");
                }
            }
        }
    }

    #[test]
    fn edges_resize_and_the_title_moves() {
        let size = (300, 200);
        for (at, expected) in [
            ((0, 100), Some((-1, 0))),
            ((299, 100), Some((1, 0))),
            ((150, 199), Some((0, 1))),
            ((299, 199), Some((1, 1))),
            ((290, 190), Some((1, 1))),
            ((0, 0), Some((-1, -1))),
            ((150, 0), Some((0, -1))),
            // The title, the button, the content, and outside.
            ((150, 10), None),
            ((292, 6), None),
            ((150, 100), None),
            ((300, 100), None),
        ] {
            assert_eq!(edge(size, at), expected, "{at:?}");
        }
    }

    #[test]
    fn writes_the_title() {
        let skin = Skin::builtin();
        let draw = |title| {
            let view = GenericView {
                size: (300, 120),
                title,
                focused: true,
                close_pressed: false,
            };
            draw(&skin, &view)
        };
        assert_eq!(draw("À propos"), draw("a PROPOS"));
        assert_ne!(draw("About"), draw("Abort"));
        // Longer than the window.
        draw(&"long".repeat(50));
    }
}
