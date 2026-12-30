//! The skin of Power Llama, drawn by this file in the format of Winamp skins.
//!
//! It is an original work: no other skin is included, nor imitated. Only the places of the elements
//! are the same, as the format demands.

use std::collections::{HashMap, HashSet};

use super::canvas::{Canvas, Color, Rect, rgb};
use super::sprites::Sheet;
use super::text::{self, CHAR_WIDTH};
use super::{PlaylistColors, Regions, Skin};

const LIGHT: Color = rgb(128, 120, 146);
const FACE: Color = rgb(74, 68, 88);
const FACE_LOW: Color = rgb(56, 51, 68);
const DARK: Color = rgb(28, 25, 36);
const LCD: Color = rgb(14, 12, 16);
const LCD_DOTS: Color = rgb(34, 28, 34);
const AMBER: Color = rgb(255, 180, 50);
const AMBER_DIM: Color = rgb(112, 76, 26);
const TEXT: Color = rgb(206, 198, 222);
const TEXT_DIM: Color = rgb(132, 124, 150);
const TITLE: &str = "power llama";

/// Pixels of a character: 5 lines of 4 pixels, a hexadecimal digit each.
fn glyph(c: char) -> u32 {
    match c {
        'a' => 0x69F99,
        'b' => 0xE9E9E,
        'c' => 0x78887,
        'd' => 0xE999E,
        'e' => 0xF8E8F,
        'f' => 0xF8E88,
        'g' => 0x78B97,
        'h' => 0x99F99,
        'i' => 0xE444E,
        'j' => 0x11196,
        'k' => 0x9ACA9,
        'l' => 0x8888F,
        'm' => 0x9FF99,
        'n' => 0x9DBB9,
        'o' => 0x69996,
        'p' => 0xE9E88,
        'q' => 0x699B7,
        'r' => 0xE9EA9,
        's' => 0x7861E,
        't' => 0xE4444,
        'u' => 0x99996,
        'v' => 0x999AC,
        'w' => 0x99FF9,
        'x' => 0x99699,
        'y' => 0x9971E,
        'z' => 0xF124F,
        '0' => 0x6BD96,
        '1' => 0x4C44E,
        '2' => 0xE168F,
        '3' => 0xE161E,
        '4' => 0x99F11,
        '5' => 0xF8E1E,
        '6' => 0x68E96,
        '7' => 0xF1244,
        '8' => 0x69696,
        '9' => 0x69716,
        '"' => 0xAA000,
        '@' => 0x6BB86,
        '\u{2026}' => 0x0000A,
        '.' => 0x00004,
        ':' => 0x04040,
        '(' => 0x24442,
        ')' => 0x42224,
        '-' => 0x00E00,
        '\'' => 0x44000,
        '!' => 0x44404,
        '_' => 0x0000F,
        '+' => 0x04E40,
        '\\' => 0x88422,
        '/' => 0x22488,
        '[' => 0x64446,
        ']' => 0x62226,
        '^' => 0x4A000,
        '&' => 0x4A4A5,
        '%' => 0x91249,
        ',' => 0x00048,
        '=' => 0x0E0E0,
        '$' => 0x7C63E,
        '#' => 0x5F5F5,
        'å' => 0x60699,
        'ö' => 0x90696,
        'ä' => 0x9069F,
        '?' => 0xE1404,
        '*' => 0xA4A00,
        _ => 0,
    }
}

fn write(canvas: &mut Canvas, value: &str, x: i32, y: i32, color: Color) {
    for (i, c) in value.chars().enumerate() {
        let bits = glyph(c);
        for dy in 0..5 {
            for dx in 0..4 {
                if bits >> (19 - dy * 4 - dx) & 1 == 1 {
                    canvas.set(x + i as i32 * CHAR_WIDTH + dx, y + dy, color);
                }
            }
        }
    }
}

fn text_width(value: &str) -> i32 {
    value.chars().count() as i32 * CHAR_WIDTH - 1
}

fn write_centered(canvas: &mut Canvas, value: &str, rect: Rect, color: Color) {
    let x = rect.x + (rect.w - text_width(value)) / 2;
    let y = rect.y + (rect.h - 5) / 2;
    write(canvas, value, x, y, color);
}

fn mix(a: Color, b: Color, part: i32, whole: i32) -> Color {
    let whole = whole.max(1);
    let channel = |i: usize| {
        let (a, b) = (i32::from(a[i]), i32::from(b[i]));
        (a + (b - a) * part.clamp(0, whole) / whole) as u8
    };
    rgb(channel(0), channel(1), channel(2))
}

fn gradient(canvas: &mut Canvas, rect: Rect, top: Color, bottom: Color) {
    for dy in 0..rect.h {
        let line = Rect::new(rect.x, rect.y + dy, rect.w, 1);
        canvas.fill(line, mix(top, bottom, dy, rect.h - 1));
    }
}

fn edges(canvas: &mut Canvas, r: Rect, top_left: Color, bottom_right: Color) {
    canvas.fill(Rect::new(r.x, r.y, r.w, 1), top_left);
    canvas.fill(Rect::new(r.x, r.y, 1, r.h), top_left);
    canvas.fill(Rect::new(r.x, r.y + r.h - 1, r.w, 1), bottom_right);
    canvas.fill(Rect::new(r.x + r.w - 1, r.y, 1, r.h), bottom_right);
}

fn raised(canvas: &mut Canvas, rect: Rect, pressed: bool) {
    if pressed {
        gradient(canvas, rect, DARK, FACE_LOW);
        edges(canvas, rect, DARK, LIGHT);
    } else {
        gradient(canvas, rect, mix(FACE, LIGHT, 1, 3), FACE_LOW);
        edges(canvas, rect, LIGHT, DARK);
    }
}

fn screen(canvas: &mut Canvas, rect: Rect) {
    canvas.fill(rect, LCD);
    edges(canvas, rect, DARK, LIGHT);
}

fn window(canvas: &mut Canvas, rect: Rect) {
    gradient(canvas, rect, FACE, FACE_LOW);
    edges(canvas, rect, LIGHT, DARK);
}

/// The background of the main window from its line `top`, for what is drawn over it.
fn window_part(canvas: &mut Canvas, rect: Rect, top: i32) {
    for dy in 0..rect.h {
        let line = Rect::new(rect.x, rect.y + dy, rect.w, 1);
        canvas.fill(line, mix(FACE, FACE_LOW, top + dy, 115));
    }
}

/// Draws `#` of the lines of `picture`.
fn stamp(canvas: &mut Canvas, picture: &[&str], x: i32, y: i32, color: Color) {
    for (dy, line) in picture.iter().enumerate() {
        for (dx, c) in line.chars().enumerate() {
            if c == '#' {
                canvas.set(x + dx as i32, y + dy as i32, color);
            }
        }
    }
}

const CLOSE: &[&str] = &["#...#", ".#.#.", "..#..", ".#.#.", "#...#"];
const MINIMIZE: &[&str] = &[".....", ".....", ".....", ".....", "#####"];
const SHADE: &[&str] = &["#####", "#####", ".....", ".....", "....."];
const UNSHADE: &[&str] = &["#####", "#...#", "#...#", "#...#", "#####"];
const OPTIONS: &[&str] = &[".....", "#####", ".###.", "..#..", "....."];

const PREVIOUS: &[&str] = &[
    "#...#", "#..##", "#.###", "####.", "#.###", "#..##", "#...#",
];
const PLAY: &[&str] = &[
    "#....", "###..", "####.", "#####", "####.", "###..", "#....",
];
const PAUSE: &[&str] = &[
    "##.##", "##.##", "##.##", "##.##", "##.##", "##.##", "##.##",
];
const STOP: &[&str] = &[
    ".....", "#####", "#####", "#####", "#####", "#####", ".....",
];
const NEXT: &[&str] = &[
    "#...#", "##..#", "###.#", ".####", "###.#", "##..#", "#...#",
];
const EJECT: &[&str] = &[
    "..#..", ".###.", "#####", "#####", ".....", "#####", "#####",
];

const LLAMA: &[&str] = &[
    "..#.#........",
    "..###........",
    ".####........",
    "#####........",
    "..###........",
    "..###........",
    "..###......#.",
    "..#########..",
    "..##########.",
    "..##########.",
    "..##########.",
    "..##.##.####.",
    "..##.##.#..#.",
    "..#..#..#..#.",
    "..#..#..#..#.",
];

fn icon_button(canvas: &mut Canvas, x: i32, y: i32, icon: &[&str], pressed: bool) {
    raised(canvas, Rect::new(x, y, 9, 9), pressed);
    let color = if pressed { AMBER } else { TEXT };
    stamp(canvas, icon, x + 2, y + 2, color);
}

/// A title bar, with stripes on both sides of `title`, between the pixels `left` and `right`.
fn title_bar(canvas: &mut Canvas, bar: Rect, title: &str, focused: bool, left: i32, right: i32) {
    let (top, bottom) = if focused {
        (mix(FACE, LIGHT, 1, 2), FACE_LOW)
    } else {
        (FACE, FACE_LOW)
    };
    gradient(canvas, bar, top, bottom);
    edges(canvas, bar, LIGHT, DARK);
    let stripe = if focused { AMBER } else { TEXT_DIM };
    let half = (text_width(title) + 10) / 2;
    let middle = bar.w / 2;
    for y in [4, 6, 8] {
        let mut line = |from: i32, to: i32| {
            canvas.fill(Rect::new(bar.x + from, bar.y + y, to - from, 1), stripe);
        };
        line(left, middle - half);
        line(middle + half, right);
    }
    let color = if focused { AMBER } else { TEXT_DIM };
    write_centered(canvas, title, Rect::new(bar.x, bar.y, bar.w, 14), color);
}

fn main_window() -> Canvas {
    let mut c = Canvas::new(275, 116);
    window(&mut c, Rect::new(0, 0, 275, 116));
    screen(&mut c, Rect::new(9, 21, 94, 45));
    screen(&mut c, Rect::new(108, 23, 158, 13));
    screen(&mut c, Rect::new(108, 40, 20, 12));
    screen(&mut c, Rect::new(153, 40, 15, 12));
    write(&mut c, "kbps", 130, 44, TEXT);
    write(&mut c, "khz", 170, 44, TEXT);
    // Between the minutes and the seconds.
    c.fill(Rect::new(73, 29, 2, 2), AMBER);
    c.fill(Rect::new(73, 34, 2, 2), AMBER);
    stamp(&mut c, LLAMA, 253, 91, AMBER);
    c
}

fn titlebar() -> Canvas {
    let mut c = Canvas::new(344, 87);
    for (y, focused) in [(0, true), (15, false), (57, true), (72, false)] {
        title_bar(&mut c, Rect::new(27, y, 275, 14), TITLE, focused, 18, 240);
        icon_button(&mut c, 27 + 6, y + 3, OPTIONS, false);
        icon_button(&mut c, 27 + 244, y + 3, MINIMIZE, false);
        icon_button(&mut c, 27 + 254, y + 3, SHADE, false);
        icon_button(&mut c, 27 + 264, y + 3, CLOSE, false);
    }
    for (y, focused) in [(29, true), (42, false)] {
        let bar = Rect::new(27, y, 275, 14);
        gradient(&mut c, bar, FACE, FACE_LOW);
        edges(&mut c, bar, LIGHT, DARK);
        write(
            &mut c,
            "llama",
            27 + 32,
            y + 5,
            if focused { AMBER } else { TEXT_DIM },
        );
        screen(&mut c, Rect::new(27 + 77, y + 3, 42, 9));
        screen(&mut c, Rect::new(27 + 125, y + 3, 33, 9));
        c.set(27 + 145, y + 6, AMBER);
        c.set(27 + 145, y + 8, AMBER);
        let icons = [PREVIOUS, PLAY, PAUSE, STOP, NEXT, EJECT];
        for (icon, x) in icons.iter().zip([169, 177, 187, 196, 205, 216]) {
            stamp(&mut c, icon, 27 + x, y + 3, TEXT);
        }
        icon_button(&mut c, 27 + 6, y + 3, OPTIONS, false);
        icon_button(&mut c, 27 + 244, y + 3, MINIMIZE, false);
        icon_button(&mut c, 27 + 254, y + 3, UNSHADE, false);
        icon_button(&mut c, 27 + 264, y + 3, CLOSE, false);
    }
    for (icon, normal, pressed) in [
        (OPTIONS, (0, 0), (0, 9)),
        (MINIMIZE, (9, 0), (9, 9)),
        (CLOSE, (18, 0), (18, 9)),
        (SHADE, (0, 18), (9, 18)),
        (UNSHADE, (0, 27), (9, 27)),
    ] {
        icon_button(&mut c, normal.0, normal.1, icon, false);
        icon_button(&mut c, pressed.0, pressed.1, icon, true);
    }
    // Position of the windowshade mode, then its thumbs.
    screen(&mut c, Rect::new(0, 36, 17, 7));
    for x in [17, 20, 23] {
        c.fill(Rect::new(x, 36, 3, 7), AMBER);
    }
    // Letters on the left of the time: the strip, then each one lit.
    let letters = [
        ("o", 3, 304, 47),
        ("a", 11, 312, 55),
        ("i", 18, 320, 62),
        ("d", 25, 328, 69),
        ("v", 33, 336, 77),
    ];
    for x in [304, 312] {
        c.fill(Rect::new(x, 0, 8, 43), LCD);
        for (letter, y, _, _) in letters {
            let color = if x == 304 { TEXT_DIM } else { DARK };
            write(&mut c, letter, x + 2, y + 1, color);
        }
    }
    for (letter, y, x, sheet_y) in letters {
        c.fill(Rect::new(x, sheet_y, 8, 8), LCD);
        // The strip starts 44 pixels above the lit letters.
        write(&mut c, letter, x + 2, y + 1 + 44, AMBER);
    }
    c
}

fn cbuttons() -> Canvas {
    let mut c = Canvas::new(136, 36);
    let icons = [
        (PREVIOUS, 0, 23),
        (PLAY, 23, 23),
        (PAUSE, 46, 23),
        (STOP, 69, 23),
        (NEXT, 92, 22),
    ];
    for (icon, x, w) in icons {
        for (y, pressed) in [(0, false), (18, true)] {
            raised(&mut c, Rect::new(x, y, w, 18), pressed);
            let shift = i32::from(pressed);
            stamp(
                &mut c,
                icon,
                x + 9 + shift,
                y + 5 + shift,
                if pressed { AMBER } else { TEXT },
            );
        }
    }
    for (y, pressed) in [(0, false), (16, true)] {
        raised(&mut c, Rect::new(114, y, 22, 16), pressed);
        let shift = i32::from(pressed);
        let color = if pressed { AMBER } else { TEXT };
        stamp(&mut c, EJECT, 114 + 8 + shift, y + 4 + shift, color);
    }
    c
}

/// A button with a lamp or a label that lights up.
fn label_button(c: &mut Canvas, rect: Rect, label: &str, on: bool, pressed: bool) {
    raised(c, rect, pressed);
    write_centered(c, label, rect, if on { AMBER } else { DARK });
}

fn shufrep() -> Canvas {
    let mut c = Canvas::new(92, 85);
    for (y, on, pressed) in [
        (0, false, false),
        (15, false, true),
        (30, true, false),
        (45, true, true),
    ] {
        label_button(&mut c, Rect::new(0, y, 28, 15), "rep", on, pressed);
        label_button(&mut c, Rect::new(28, y, 47, 15), "shuffle", on, pressed);
    }
    for (y, on) in [(61, false), (73, true)] {
        for (x, pressed) in [(0, false), (46, true)] {
            label_button(&mut c, Rect::new(x, y, 23, 12), "eq", on, pressed);
            label_button(&mut c, Rect::new(x + 23, y, 23, 12), "pl", on, pressed);
        }
    }
    c
}

fn monoster() -> Canvas {
    let mut c = Canvas::new(56, 24);
    window_part(&mut c, Rect::new(0, 0, 56, 12), 41);
    window_part(&mut c, Rect::new(0, 12, 56, 12), 41);
    for (y, color) in [(0, AMBER), (12, DARK)] {
        write(&mut c, "stereo", 0, y + 3, color);
        write(&mut c, "mono", 33, y + 3, color);
    }
    c
}

/// Digits of a seven-segment display, as nums_ex.bmp: 0 to 9, blank, minus.
fn numbers() -> Canvas {
    // Top, top right, bottom right, bottom, bottom left, top left, middle.
    const SEGMENTS: [u8; 12] = [
        0b0111111, 0b0000110, 0b1011011, 0b1001111, 0b1100110, 0b1101101, 0b1111101, 0b0000111,
        0b1111111, 0b1101111, 0, 0b1000000,
    ];
    let places = [
        Rect::new(2, 0, 5, 2),
        Rect::new(7, 1, 2, 5),
        Rect::new(7, 7, 2, 5),
        Rect::new(2, 11, 5, 2),
        Rect::new(0, 7, 2, 5),
        Rect::new(0, 1, 2, 5),
        Rect::new(2, 5, 5, 2),
    ];
    let mut c = Canvas::new(108, 13);
    c.fill(Rect::new(0, 0, 108, 13), LCD);
    for (n, lit) in SEGMENTS.iter().enumerate() {
        for (i, place) in places.iter().enumerate() {
            if lit >> i & 1 == 1 {
                let rect = Rect::new(n as i32 * 9 + place.x, place.y, place.w, place.h);
                c.fill(rect, AMBER);
            }
        }
        // A space between two digits.
        c.fill(Rect::new(n as i32 * 9 + 8, 0, 1, 13), LCD);
    }
    c
}

fn playpaus() -> Canvas {
    let mut c = Canvas::new(42, 9);
    c.fill(Rect::new(0, 0, 42, 9), LCD);
    for (i, icon) in [PLAY, PAUSE, STOP].iter().enumerate() {
        stamp(&mut c, icon, i as i32 * 9 + 2, 1, AMBER);
    }
    c.fill(Rect::new(36, 3, 2, 3), AMBER);
    c.fill(Rect::new(39, 3, 2, 3), AMBER_DIM);
    c
}

fn posbar() -> Canvas {
    let mut c = Canvas::new(307, 10);
    screen(&mut c, Rect::new(0, 0, 248, 10));
    for (x, pressed) in [(248, false), (278, true)] {
        raised(&mut c, Rect::new(x, 0, 29, 10), pressed);
        let color = if pressed { AMBER } else { DARK };
        for dx in [11, 14, 17] {
            c.fill(Rect::new(x + dx, 3, 1, 4), color);
        }
    }
    c
}

/// Slides with 28 levels. `from_center`: a balance, 38 pixels wide at the 9th.
fn levels(from_center: bool) -> Canvas {
    let (left, width) = if from_center { (9, 38) } else { (0, 68) };
    let mut c = Canvas::new(68, 433);
    c.fill(Rect::new(0, 0, 68, 433), FACE_LOW);
    for level in 0..28 {
        let y = level * 15;
        window_part(&mut c, Rect::new(0, y, 68, 15), 57);
        screen(&mut c, Rect::new(left, y + 3, width, 7));
        let inside = width - 2;
        let lit = inside * level / 27;
        let start = if from_center {
            left + 1 + (inside - lit) / 2
        } else {
            left + 1
        };
        let color = mix(AMBER_DIM, AMBER, level, 27);
        c.fill(Rect::new(start, y + 4, lit, 5), color);
    }
    for (x, pressed) in [(15, false), (0, true)] {
        raised(&mut c, Rect::new(x, 422, 14, 11), pressed);
        c.fill(
            Rect::new(x + 6, 425, 2, 5),
            if pressed { AMBER } else { DARK },
        );
    }
    c
}

fn text_sheet() -> Canvas {
    let mut c = Canvas::new(155, 18);
    c.fill(Rect::new(0, 0, 155, 18), LCD);
    for (row, line) in text::LINES.iter().enumerate() {
        write(&mut c, line, 0, row as i32 * text::CHAR_HEIGHT, AMBER);
    }
    c
}

fn eqmain() -> Canvas {
    let mut c = Canvas::new(275, 315);
    window(&mut c, Rect::new(0, 0, 275, 116));
    write(&mut c, "+12db", 41, 40, TEXT_DIM);
    write(&mut c, "0db", 51, 67, TEXT_DIM);
    write(&mut c, "-12db", 41, 95, TEXT_DIM);
    write(&mut c, "preamp", 13, 105, TEXT);
    let bands = [
        "60", "170", "310", "600", "1k", "3k", "6k", "12k", "14k", "16k",
    ];
    for (i, band) in bands.iter().enumerate() {
        write_centered(
            &mut c,
            band,
            Rect::new(76 + i as i32 * 18, 104, 18, 7),
            TEXT,
        );
    }
    screen(&mut c, Rect::new(85, 16, 115, 21));

    for (y, focused) in [(134, true), (149, false)] {
        let bar = Rect::new(0, y, 275, 14);
        title_bar(&mut c, bar, "llama equalizer", focused, 8, 250);
        icon_button(&mut c, 254, y + 3, SHADE, false);
        icon_button(&mut c, 264, y + 3, CLOSE, false);
    }
    icon_button(&mut c, 0, 116, CLOSE, false);
    icon_button(&mut c, 0, 125, CLOSE, true);
    for (x, on, pressed) in [
        (10, false, false),
        (69, true, false),
        (128, false, true),
        (187, true, true),
    ] {
        label_button(&mut c, Rect::new(x, 119, 26, 12), "on", on, pressed);
        label_button(&mut c, Rect::new(x + 26, 119, 32, 12), "auto", on, pressed);
    }
    for (y, pressed) in [(164, false), (176, true)] {
        raised(&mut c, Rect::new(224, y, 44, 12), pressed);
        write_centered(
            &mut c,
            "presets",
            Rect::new(224, y, 44, 12),
            if pressed { AMBER } else { TEXT },
        );
        raised(&mut c, Rect::new(0, y, 11, 11), pressed);
        c.fill(
            Rect::new(3, y + 5, 5, 1),
            if pressed { AMBER } else { DARK },
        );
    }
    for level in 0..28 {
        let (x, y) = (13 + level % 14 * 15, 164 + level / 14 * 65);
        c.fill(Rect::new(x, y, 15, 65), mix(FACE, FACE_LOW, 1, 2));
        screen(&mut c, Rect::new(x + 4, y, 6, 63));
        let lit = 61 * level / 27;
        let color = mix(AMBER_DIM, AMBER, level, 27);
        c.fill(Rect::new(x + 5, y + 62 - lit, 4, lit), color);
    }
    c.fill(Rect::new(0, 294, 113, 19), LCD);
    for x in (0..113).step_by(12) {
        c.fill(Rect::new(x, 294, 1, 19), LCD_DOTS);
    }
    for y in 0..19 {
        c.set(115, 294 + y, mix(AMBER, rgb(196, 70, 120), y, 18));
    }
    c.fill(Rect::new(0, 314, 113, 1), AMBER_DIM);
    c
}

fn eq_ex() -> Canvas {
    let mut c = Canvas::new(275, 56);
    for (y, focused) in [(0, true), (15, false)] {
        let bar = Rect::new(0, y, 275, 14);
        gradient(&mut c, bar, FACE, FACE_LOW);
        edges(&mut c, bar, LIGHT, DARK);
        write(
            &mut c,
            "equalizer",
            8,
            y + 5,
            if focused { AMBER } else { TEXT_DIM },
        );
        screen(&mut c, Rect::new(60, y + 3, 99, 9));
        screen(&mut c, Rect::new(163, y + 3, 45, 9));
        icon_button(&mut c, 254, y + 3, UNSHADE, false);
        icon_button(&mut c, 264, y + 3, CLOSE, false);
    }
    for x in [1, 4, 7, 11, 14, 17] {
        c.fill(Rect::new(x, 30, 3, 7), AMBER);
    }
    icon_button(&mut c, 1, 38, SHADE, true);
    icon_button(&mut c, 1, 47, UNSHADE, true);
    icon_button(&mut c, 11, 38, CLOSE, false);
    icon_button(&mut c, 11, 47, CLOSE, true);
    c
}

fn pledit() -> Canvas {
    let mut c = Canvas::new(280, 186);
    for (y, focused) in [(0, true), (21, false)] {
        let color = if focused { AMBER } else { TEXT_DIM };
        for (x, w) in [(0, 25), (26, 100), (127, 25), (153, 25)] {
            let top = if focused {
                mix(FACE, LIGHT, 1, 2)
            } else {
                FACE
            };
            gradient(&mut c, Rect::new(x, y, w, 20), top, FACE_LOW);
            c.fill(Rect::new(x, y, w, 1), LIGHT);
            c.fill(Rect::new(x, y + 19, w, 1), DARK);
        }
        c.fill(Rect::new(0, y, 1, 20), LIGHT);
        c.fill(Rect::new(177, y, 1, 20), DARK);
        for dy in [4, 6, 8] {
            c.fill(Rect::new(8, y + dy, 17, 1), color);
            c.fill(Rect::new(127, y + dy, 25, 1), color);
            c.fill(Rect::new(153, y + dy, 1, 1), color);
            c.fill(Rect::new(26, y + dy, 10, 1), color);
            c.fill(Rect::new(26 + 89, y + dy, 11, 1), color);
        }
        write_centered(&mut c, "llama playlist", Rect::new(26, y, 100, 14), color);
        icon_button(&mut c, 153 + 4, y + 3, SHADE, false);
        icon_button(&mut c, 153 + 14, y + 3, CLOSE, false);
    }
    // Sides.
    c.fill(Rect::new(0, 42, 12, 29), FACE_LOW);
    c.fill(Rect::new(0, 42, 1, 29), LIGHT);
    c.fill(Rect::new(11, 42, 1, 29), DARK);
    c.fill(Rect::new(31, 42, 20, 29), FACE_LOW);
    c.fill(Rect::new(31, 42, 1, 29), LIGHT);
    c.fill(Rect::new(35, 42, 10, 29), LCD);
    c.fill(Rect::new(50, 42, 1, 29), DARK);
    icon_button(&mut c, 52, 42, CLOSE, true);
    icon_button(&mut c, 62, 42, SHADE, true);
    icon_button(&mut c, 150, 42, UNSHADE, true);
    for (x, pressed) in [(52, false), (61, true)] {
        raised(&mut c, Rect::new(x, 53, 8, 18), pressed);
    }
    // Windowshade mode.
    for (x, y, w) in [(72, 42, 25), (72, 57, 25), (99, 42, 50), (99, 57, 50)] {
        gradient(&mut c, Rect::new(x, y, w, 14), FACE, FACE_LOW);
        c.fill(Rect::new(x, y, w, 1), LIGHT);
        c.fill(Rect::new(x, y + 13, w, 1), DARK);
        c.fill(Rect::new(x, y + 3, w, 9), LCD);
    }
    c.fill(Rect::new(72, 42, 1, 14), LIGHT);
    c.fill(Rect::new(73, 45, 3, 9), FACE);
    for y in [42, 57] {
        c.fill(Rect::new(99 + 20, y + 1, 29, 12), FACE_LOW);
        // Changes the width.
        for i in 0..4 {
            c.fill(Rect::new(99 + 23 + i, y + 4 + i, 1, 7 - 2 * i), LIGHT);
        }
        c.fill(Rect::new(148, y, 1, 14), DARK);
        icon_button(&mut c, 99 + 29, y + 3, UNSHADE, false);
        icon_button(&mut c, 99 + 39, y + 3, CLOSE, false);
    }
    // Bottom.
    for (x, y, w) in [(0, 72, 125), (126, 72, 150), (179, 0, 25), (205, 0, 75)] {
        gradient(&mut c, Rect::new(x, y, w, 38), FACE, FACE_LOW);
        c.fill(Rect::new(x, y, w, 1), DARK);
        c.fill(Rect::new(x, y + 37, w, 1), DARK);
    }
    c.fill(Rect::new(0, 72, 1, 38), LIGHT);
    c.fill(Rect::new(275, 72, 1, 38), DARK);
    // Around the 72 x 16 pixels of the visualizer.
    screen(&mut c, Rect::new(206, 11, 74, 18));
    let labels = ["add", "rem", "sel", "misc"];
    for (i, label) in labels.iter().enumerate() {
        menu_button(&mut c, 14 + i as i32 * 29, 72 + 8, label, false);
    }
    menu_button(&mut c, 126 + 150 - 44, 72 + 8, "list", false);
    screen(&mut c, Rect::new(126 + 4, 72 + 8, 96, 10));
    screen(&mut c, Rect::new(126 + 62, 72 + 20, 38, 10));
    c.set(126 + 84, 72 + 24, AMBER);
    c.set(126 + 84, 72 + 26, AMBER);
    let icons = [PREVIOUS, PLAY, PAUSE, STOP, NEXT, EJECT];
    for (i, icon) in icons.iter().enumerate() {
        stamp(&mut c, icon, 126 + 7 + i as i32 * 9, 72 + 22, TEXT);
    }
    for i in 0..4 {
        for j in 0..=i {
            c.set(126 + 146 - j * 3, 72 + 24 + i * 3, LIGHT);
        }
    }
    // Arrows of the scroll bar.
    stamp(
        &mut c,
        &["..#..", ".###.", "#####"],
        126 + 137,
        72 + 3,
        TEXT,
    );
    stamp(
        &mut c,
        &["#####", ".###.", "..#.."],
        126 + 137,
        72 + 8,
        TEXT,
    );
    let menus: [&[&str]; 5] = [
        &["url", "dir", "file"],
        &["all", "crop", "sel", "misc"],
        &["inv", "zero", "all"],
        &["sort", "info", "opts"],
        &["new", "save", "load"],
    ];
    let columns = [
        (0, 23, 48),
        (54, 77, 100),
        (104, 127, 150),
        (154, 177, 200),
        (204, 227, 250),
    ];
    for (labels, (normal, lit, bar)) in menus.iter().zip(columns) {
        for (i, label) in labels.iter().enumerate() {
            let y = 111 + i as i32 * 19;
            menu_button(&mut c, normal, y, label, false);
            menu_button(&mut c, lit, y, label, true);
        }
        c.fill(Rect::new(bar, 111, 3, labels.len() as i32 * 18), AMBER);
    }
    c
}

/// The frame of generic windows, and the letters of their titles.
fn generic() -> Canvas {
    let mut c = Canvas::new(194, 109);
    c.fill(Rect::new(0, 0, 194, 109), LCD);
    for (y, focused, letters_y) in [(0, true, 88), (21, false, 96)] {
        let color = if focused { AMBER } else { TEXT_DIM };
        let face = if focused {
            mix(FACE, LIGHT, 1, 4)
        } else {
            FACE
        };
        for x in [0, 26, 52, 78, 104, 130] {
            c.fill(Rect::new(x, y, 25, 20), face);
            c.fill(Rect::new(x, y, 25, 1), LIGHT);
            c.fill(Rect::new(x, y + 19, 25, 1), DARK);
        }
        for dy in [4, 6, 8] {
            for (x, w) in [(8, 17), (26, 25), (78, 25), (104, 25), (130, 10)] {
                c.fill(Rect::new(x, y + dy, w, 1), color);
            }
        }
        c.fill(Rect::new(0, y, 1, 20), LIGHT);
        c.fill(Rect::new(154, y, 1, 20), DARK);
        icon_button(&mut c, 130 + 14, y + 3, CLOSE, false);
        for (i, letter) in ('a'..='z').enumerate() {
            let x = 1 + i as i32 * 6;
            c.fill(Rect::new(x, letters_y, 5, 7), face);
            write(&mut c, letter.encode_utf8(&mut [0; 4]), x, letters_y, color);
        }
    }
    icon_button(&mut c, 148, 42, CLOSE, true);
    for (x, y, w) in [(0, 42, 125), (0, 57, 125), (127, 72, 25)] {
        c.fill(Rect::new(x, y, w, 14), FACE_LOW);
        c.fill(Rect::new(x, y, w, 1), DARK);
        c.fill(Rect::new(x, y + 13, w, 1), DARK);
    }
    // The sides go on along the bottom.
    for (x, y, w, h) in [(127, 42, 11, 29), (158, 42, 11, 24)] {
        c.fill(Rect::new(x, y, w, h), FACE_LOW);
        c.fill(Rect::new(x, y, 1, h), LIGHT);
        c.fill(Rect::new(x + w - 1, y, 1, h), DARK);
    }
    for (x, y, w, h) in [(139, 42, 8, 29), (170, 42, 8, 24)] {
        c.fill(Rect::new(x, y, w, h), FACE_LOW);
        c.fill(Rect::new(x + w - 1, y, 1, h), DARK);
    }
    c.fill(Rect::new(0, 42, 1, 14), LIGHT);
    c.fill(Rect::new(124, 57, 1, 14), DARK);
    c
}

/// Buttons, scroll bars and colors of generic windows.
fn generic_controls() -> Canvas {
    let mut c = Canvas::new(112, 59);
    c.fill(Rect::new(0, 0, 112, 59), FACE_LOW);
    for (y, pressed) in [(0, false), (15, true)] {
        raised(&mut c, Rect::new(0, y, 47, 15), pressed);
    }
    for (x, pressed) in [(0, false), (14, false), (28, true), (42, true)] {
        for y in [31, 45] {
            raised(&mut c, Rect::new(x, y, 14, 14), pressed);
        }
    }
    raised(&mut c, Rect::new(56, 31, 14, 28), false);
    raised(&mut c, Rect::new(70, 31, 14, 28), true);
    raised(&mut c, Rect::new(84, 31, 28, 14), false);
    raised(&mut c, Rect::new(84, 45, 28, 14), true);
    let list = rgb(44, 40, 54);
    let text = rgb(226, 220, 238);
    let selected = rgb(84, 62, 104);
    let colors = [
        // Items, window, button, text and dividers.
        list, text, FACE_LOW, TEXT, text, LIGHT, selected, // Headers of lists.
        FACE, TEXT, LIGHT, DARK, AMBER, FACE_LOW, // Scroll bars, at rest then pressed.
        LIGHT, FACE, AMBER, FACE_LOW, DARK,
        // The chosen item, in a window that has the focus or not.
        list, AMBER, text, selected,
    ];
    for (i, color) in colors.into_iter().enumerate() {
        c.set(48 + i as i32 * 2, 0, color);
    }
    c
}

fn menu_button(c: &mut Canvas, x: i32, y: i32, label: &str, lit: bool) {
    let rect = Rect::new(x, y, 22, 18);
    raised(c, rect, lit);
    write_centered(c, label, rect, if lit { AMBER } else { TEXT });
}

pub fn skin() -> Skin {
    let mut vis_colors = [LCD; 24];
    vis_colors[1] = LCD_DOTS;
    for i in 0..16 {
        vis_colors[2 + i as usize] = mix(rgb(255, 92, 120), rgb(150, 92, 20), i, 15);
    }
    for i in 0..8 {
        vis_colors[2 + 4 + i as usize] = mix(rgb(255, 130, 70), AMBER, i, 7);
    }
    for i in 0..5 {
        vis_colors[18 + i as usize] = mix(rgb(255, 226, 170), AMBER, i, 4);
    }
    vis_colors[23] = rgb(255, 236, 200);
    Skin {
        sheets: HashMap::from([
            (Sheet::Main, main_window()),
            (Sheet::TitleBar, titlebar()),
            (Sheet::CButtons, cbuttons()),
            (Sheet::ShufRep, shufrep()),
            (Sheet::MonoSter, monoster()),
            (Sheet::Numbers, numbers()),
            (Sheet::PlayPaus, playpaus()),
            (Sheet::PosBar, posbar()),
            (Sheet::Volume, levels(false)),
            (Sheet::Balance, levels(true)),
            (Sheet::Text, text_sheet()),
            (Sheet::EqMain, eqmain()),
            (Sheet::EqEx, eq_ex()),
            (Sheet::PlEdit, pledit()),
            (Sheet::Gen, generic()),
            (Sheet::GenEx, generic_controls()),
        ]),
        own: HashSet::from(Sheet::ALL),
        extended_numbers: true,
        vis_colors,
        playlist: PlaylistColors {
            normal: rgb(224, 160, 56),
            current: rgb(255, 246, 226),
            normal_bg: LCD,
            selected_bg: rgb(84, 62, 104),
        },
        playlist_font: None,
        regions: Regions::default(),
        cursors: HashMap::new(),
    }
}
