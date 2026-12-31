//! The frame of the windows that are not those of the player. It is our own: a thin border, the same
//! all around, with the colors of the skin. Only their places are here, in pixels of the skin.

use crate::skin::canvas::Rect;

const BORDER: i32 = 4;
/// Height of the title bar, with the border.
const TOP: i32 = 20;
/// Enough for a title and the button.
const MIN_WIDTH: i32 = 160;
const MIN_HEIGHT: i32 = 60;
/// Width of what resizes a window: a little more than the border, which is thin for a mouse.
const GRIP: i32 = 6;
/// Less at the top, where the title bar moves the window.
const TOP_GRIP: i32 = 3;
/// Length of a corner, along both sides.
const CORNER: i32 = 16;

/// Size of a window with this room inside.
pub fn size_around(width: i32, height: i32) -> (i32, i32) {
    let size = (width + 2 * BORDER, height + TOP + BORDER);
    (size.0.max(MIN_WIDTH), size.1.max(MIN_HEIGHT))
}

/// Room inside of a window.
pub fn content((width, height): (i32, i32)) -> Rect {
    Rect::new(BORDER, TOP, width - 2 * BORDER, height - TOP - BORDER)
}

pub fn title_bar(width: i32) -> Rect {
    Rect::new(0, 0, width, TOP)
}

/// The three lines on each side of a title of this width: where they start, and their length.
pub fn title_lines(width: i32, title: i32) -> impl Iterator<Item = (i32, i32, i32)> {
    const MARGIN: i32 = 8;
    let start = (width - title) / 2 - MARGIN;
    let end = (width + title + 1) / 2 + MARGIN;
    let sides = [(MARGIN, start), (end, close_button(width).x - 4)];
    let sides = sides.into_iter().filter(|(from, to)| from < to);
    sides.flat_map(|(from, to)| [8, 10, 12].map(|y| (from, y, to - from)))
}

pub fn close_button(width: i32) -> Rect {
    Rect::new(width - BORDER - 13, 4, 13, 13)
}

/// The edge that resizes the window from a point: -1 for the left or the top, 1 for the right or the
/// bottom, 0 for neither.
pub fn edge((width, height): (i32, i32), (x, y): (i32, i32)) -> Option<(i32, i32)> {
    let whole = Rect::new(0, 0, width, height);
    let inside = Rect::new(GRIP, TOP_GRIP, width - 2 * GRIP, height - TOP_GRIP - GRIP);
    if !whole.contains(x, y) || inside.contains(x, y) || close_button(width).contains(x, y) {
        return None;
    }
    let side = |at: i32, length: i32| i32::from(at >= length - CORNER) - i32::from(at < CORNER);
    Some((side(x, width), side(y, height)))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_border_is_the_same_all_around() {
        let size = size_around(300, 200);
        let inside = content(size);
        assert_eq!((inside.w, inside.h), (300, 200));
        let (right, bottom) = (inside.x + inside.w, inside.y + inside.h);
        assert_eq!([inside.x, size.0 - right, size.1 - bottom], [BORDER; 3]);
    }

    #[test]
    fn lines_leave_room_for_the_title() {
        let lines: Vec<_> = title_lines(300, 100).collect();
        assert_eq!(lines.len(), 6);
        for (x, _, length) in lines {
            assert!(x + length <= 100 || x >= 200 && x + length < close_button(300).x);
        }
        assert_eq!(title_lines(160, 150).count(), 0);
    }

    #[test]
    fn edges_resize_and_the_title_moves() {
        let size = (300, 200);
        for (at, expected) in [
            ((0, 100), Some((-1, 0))),
            ((299, 100), Some((1, 0))),
            ((150, 199), Some((0, 1))),
            ((299, 199), Some((1, 1))),
            ((290, 196), Some((1, 1))),
            ((0, 0), Some((-1, -1))),
            ((150, 0), Some((0, -1))),
            // The title, the button, the content, and outside.
            ((150, 10), None),
            ((290, 8), None),
            ((150, 100), None),
            ((300, 100), None),
        ] {
            assert_eq!(edge(size, at), expected, "{at:?}");
        }
    }
}
