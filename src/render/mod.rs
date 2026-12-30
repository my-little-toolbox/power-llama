//! Draws the windows of the player with a skin, in a picture, without any toolkit.

pub mod cursors;
pub mod equalizer;
pub mod generic;
pub mod layout;
pub mod main_window;
pub mod playlist;

use crate::skin::canvas::{Canvas, Rect, rgb};

/// A window before anything is drawn: what the bitmaps of a skin do not cover is black. Only its
/// region makes parts of it transparent.
fn window(width: i32, height: i32) -> Canvas {
    let mut canvas = Canvas::new(width, height);
    canvas.fill(Rect::new(0, 0, width, height), rgb(0, 0, 0));
    canvas
}

/// Minutes and seconds of a time. Beyond 99 minutes the display has no room: hours and minutes.
pub fn minutes_seconds(seconds: u64) -> (u64, u64) {
    if seconds >= 6000 {
        (seconds / 3600 % 100, seconds / 60 % 60)
    } else {
        (seconds / 60, seconds % 60)
    }
}

/// `1:05`, or `1:02:03` from an hour on.
pub fn duration_text(seconds: u64) -> String {
    let (h, m, s) = (seconds / 3600, seconds / 60 % 60, seconds % 60);
    if h > 0 {
        format!("{h}:{m:02}:{s:02}")
    } else {
        format!("{m}:{s:02}")
    }
}

/// Seconds of `90`, `1:30` or `1:02:03`.
pub fn read_duration(text: &str) -> Option<u64> {
    let mut seconds = 0;
    for (i, part) in text.trim().split(':').enumerate() {
        // `parse` would take a sign.
        if i > 2 || !part.bytes().all(|b| b.is_ascii_digit()) {
            return None;
        }
        let part: u32 = part.parse().ok()?;
        if i > 0 && part >= 60 {
            return None;
        }
        seconds = seconds * 60 + u64::from(part);
    }
    Some(seconds)
}

/// Offset of the thumb of a slide for `value`, from 0 to 1.
pub fn offset(value: f32, travel: i32) -> i32 {
    (value.clamp(0.0, 1.0) * travel as f32).round() as i32
}

/// Level of the background of a slide, from 0 to 27.
pub fn level(value: f32) -> i32 {
    offset(value, 27)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_durations() {
        for (text, seconds) in [("90", 90), ("1:30", 90), (" 0:05 ", 5), ("1:02:03", 3723)] {
            assert_eq!(read_duration(text), Some(seconds), "{text}");
        }
        for seconds in [0, 59, 60, 3599, 3600, 36_061] {
            assert_eq!(read_duration(&duration_text(seconds)), Some(seconds));
        }
        for text in [
            "",
            ":",
            "1:",
            ":30",
            "1:60",
            "-5",
            "+5",
            "1.5",
            "a",
            "1:2:3:4",
            "99999999999",
        ] {
            assert_eq!(read_duration(text), None, "{text}");
        }
    }

    #[test]
    fn writes_durations() {
        assert_eq!(duration_text(65), "1:05");
        assert_eq!(duration_text(3723), "1:02:03");
        assert_eq!(minutes_seconds(5999), (99, 59));
        assert_eq!(minutes_seconds(6000), (1, 40));
    }
}
