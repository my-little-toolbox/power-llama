//! Draws the windows of the player with a skin, in a picture, without any toolkit.

pub mod equalizer;
pub mod layout;
pub mod main_window;
pub mod playlist;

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
    fn writes_durations() {
        assert_eq!(duration_text(65), "1:05");
        assert_eq!(duration_text(3723), "1:02:03");
        assert_eq!(minutes_seconds(5999), (99, 59));
        assert_eq!(minutes_seconds(6000), (1, 40));
    }
}
