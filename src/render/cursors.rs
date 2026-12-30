//! Cursor of the skin for each zone of the windows, by the name of its file.

use super::layout::{SHADE_HEIGHT, TITLE_TEXT, Widget};

pub fn main_window(widget: Widget, x: i32, y: i32, shade: bool) -> &'static str {
    match widget {
        Widget::Close => "close",
        Widget::Minimize => "min",
        Widget::Shade => "winbut",
        Widget::Options if shade => "mmenu",
        Widget::Options => "mainmenu",
        Widget::Position if shade => "wsposbar",
        Widget::Position => "posbar",
        _ if shade => "wsnormal",
        Widget::Volume | Widget::Balance => "volbal",
        Widget::Title if y < SHADE_HEIGHT => "titlebar",
        Widget::Title if TITLE_TEXT.contains(x, y) => "songname",
        _ => "normal",
    }
}

pub fn equalizer(widget: Widget, y: i32) -> &'static str {
    match widget {
        Widget::Close => "eqclose",
        Widget::EqSlider(_) => "eqslid",
        // Also the whole windowshade mode.
        _ if y < SHADE_HEIGHT => "eqtitle",
        _ => "eqnormal",
    }
}

pub fn playlist(widget: Widget, y: i32, shade: bool) -> &'static str {
    match widget {
        Widget::Close => "pclose",
        Widget::Shade => "pwinbut",
        Widget::Resize if shade => "pwssize",
        Widget::Resize => "psize",
        _ if shade => "pwsnorm",
        Widget::Scroll | Widget::ScrollUp | Widget::ScrollDown => "pvscroll",
        _ if y < SHADE_HEIGHT => "ptbar",
        _ => "pnormal",
    }
}

#[cfg(test)]
mod tests {
    use super::super::layout::{PlaylistSize, eq_widget, main_widget};
    use super::*;
    use crate::skin::cursor::FILES;

    #[test]
    fn finds_cursors() {
        let main = |x, y, shade| main_window(main_widget(x, y, shade), x, y, shade);
        assert_eq!(main(150, 5, false), "titlebar");
        assert_eq!(main(150, 30, false), "songname");
        assert_eq!(main(150, 60, false), "volbal");
        assert_eq!(main(3, 100, false), "normal");
        assert_eq!(main(10, 7, true), "mmenu");
        assert_eq!(main(230, 7, true), "wsposbar");
        assert_eq!(equalizer(eq_widget(80, 60, false), 60), "eqslid");
        assert_eq!(equalizer(eq_widget(80, 7, true), 7), "eqtitle");
        let size = PlaylistSize::new(0, 0, false);
        assert_eq!(playlist(size.widget(270, 110), 110, false), "psize");
        let size = PlaylistSize::new(0, 0, true);
        assert_eq!(playlist(size.widget(250, 7), 7, true), "pwssize");
    }

    #[test]
    fn all_are_read() {
        for shade in [false, true] {
            let height = if shade { 14 } else { 116 };
            let size = PlaylistSize::new(0, 0, shade);
            for (x, y) in (0..275).flat_map(|x| (0..height).map(move |y| (x, y))) {
                let names = [
                    main_window(main_widget(x, y, shade), x, y, shade),
                    equalizer(eq_widget(x, y, shade), y),
                    playlist(size.widget(x, y), y, shade),
                ];
                assert!(names.iter().all(|name| FILES.contains(name)), "{names:?}");
            }
        }
    }
}
