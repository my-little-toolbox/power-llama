//! Places of the elements in the windows, and what lies under the pointer.

use crate::skin::canvas::Rect;

pub const WIDTH: i32 = 275;
pub const HEIGHT: i32 = 116;
pub const SHADE_HEIGHT: i32 = 14;

pub const POSITION: Rect = Rect::new(16, 72, 248, 10);
pub const POSITION_TRAVEL: i32 = 248 - 29;
pub const VOLUME: Rect = Rect::new(107, 57, 68, 13);
pub const VOLUME_TRAVEL: i32 = 51;
pub const BALANCE: Rect = Rect::new(177, 57, 38, 13);
pub const BALANCE_TRAVEL: i32 = 24;
pub const VISUALIZER: Rect = Rect::new(24, 43, 76, 16);
pub const TIME: Rect = Rect::new(36, 26, 63, 13);
pub const TITLE_TEXT: Rect = Rect::new(111, 27, 154, 6);
/// The room of the characters that the font of the skin lacks, which are taller.
pub const TITLE_GLYPHS: Rect = Rect::new(111, 24, 154, 12);
pub const SHADE_POSITION: Rect = Rect::new(226, 4, 17, 7);
pub const SHADE_POSITION_TRAVEL: i32 = 14;
pub const SHADE_VISUALIZER: Rect = Rect::new(79, 5, 38, 5);
pub const SHADE_TIME: Rect = Rect::new(129, 4, 28, 6);

pub const EQ_TOP: i32 = 38;
pub const EQ_TRAVEL: i32 = 51;
pub const EQ_GRAPH: Rect = Rect::new(86, 17, 113, 19);
pub const EQ_SHADE_VOLUME: Rect = Rect::new(61, 4, 97, 7);
pub const EQ_SHADE_BALANCE: Rect = Rect::new(164, 4, 43, 7);

/// Left of a slider of the equalizer: 0 is the preamp, then the bands.
pub const fn eq_slider_x(slider: usize) -> i32 {
    if slider == 0 {
        21
    } else {
        78 + (slider as i32 - 1) * 18
    }
}

/// What the user can press.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Widget {
    /// Moves the window. A double click switches to the windowshade mode.
    Title,
    Options,
    Minimize,
    Shade,
    Close,
    ClutterO,
    ClutterA,
    ClutterI,
    ClutterD,
    ClutterV,
    Time,
    Visualizer,
    Position,
    Volume,
    Balance,
    EqualizerButton,
    PlaylistButton,
    Previous,
    Play,
    Pause,
    Stop,
    Next,
    Eject,
    Shuffle,
    Repeat,
    About,
    EqOn,
    EqAuto,
    EqPresets,
    EqSlider(usize),
    /// A label next to the preamp: sets all the bands to this gain, in decibels.
    EqAll(i8),
    /// A line of the playlist, by its place on the screen.
    Row(i32),
    Scroll,
    ScrollUp,
    ScrollDown,
    Resize,
    /// A menu at the bottom of the playlist.
    Menu(usize),
}

impl Widget {
    /// The letters on the left of the main window: the mouse slides from one to another.
    pub fn is_letter(self) -> bool {
        use Widget::*;
        matches!(self, ClutterO | ClutterA | ClutterI | ClutterD | ClutterV)
    }
}

fn find(places: &[(Rect, Widget)], x: i32, y: i32) -> Option<Widget> {
    places
        .iter()
        .find(|(rect, _)| rect.contains(x, y))
        .map(|(_, widget)| *widget)
}

pub fn main_widget(x: i32, y: i32, shade: bool) -> Widget {
    use Widget::*;
    let title = [
        (Rect::new(6, 3, 9, 9), Options),
        (Rect::new(244, 3, 9, 9), Minimize),
        (Rect::new(254, 3, 9, 9), Shade),
        (Rect::new(264, 3, 9, 9), Close),
    ];
    let shaded = [
        (SHADE_VISUALIZER, Visualizer),
        (SHADE_TIME, Time),
        (Rect::new(168, 2, 8, 10), Previous),
        (Rect::new(176, 2, 10, 10), Play),
        (Rect::new(186, 2, 9, 10), Pause),
        (Rect::new(195, 2, 9, 10), Stop),
        (Rect::new(204, 2, 10, 10), Next),
        (Rect::new(215, 2, 10, 10), Eject),
        (SHADE_POSITION, Position),
    ];
    let full = [
        (Rect::new(10, 24, 8, 8), ClutterO),
        (Rect::new(10, 32, 8, 8), ClutterA),
        (Rect::new(10, 40, 8, 7), ClutterI),
        (Rect::new(10, 47, 8, 8), ClutterD),
        (Rect::new(10, 55, 8, 8), ClutterV),
        (TIME, Time),
        (VISUALIZER, Visualizer),
        (POSITION, Position),
        (VOLUME, Volume),
        (BALANCE, Balance),
        (Rect::new(219, 58, 23, 12), EqualizerButton),
        (Rect::new(242, 58, 23, 12), PlaylistButton),
        (Rect::new(16, 88, 23, 18), Previous),
        (Rect::new(39, 88, 23, 18), Play),
        (Rect::new(62, 88, 23, 18), Pause),
        (Rect::new(85, 88, 23, 18), Stop),
        (Rect::new(108, 88, 22, 18), Next),
        (Rect::new(136, 89, 22, 16), Eject),
        (Rect::new(164, 89, 46, 15), Shuffle),
        (Rect::new(210, 89, 28, 15), Repeat),
        (Rect::new(253, 91, 13, 15), About),
    ];
    let content: &[_] = if shade { &shaded } else { &full };
    find(&title, x, y)
        .or_else(|| find(content, x, y))
        .unwrap_or(Title)
}

pub fn eq_widget(x: i32, y: i32, shade: bool) -> Widget {
    use Widget::*;
    let title = [
        (Rect::new(254, 3, 9, 9), Shade),
        (Rect::new(264, 3, 9, 9), Close),
    ];
    let shaded = [(EQ_SHADE_VOLUME, Volume), (EQ_SHADE_BALANCE, Balance)];
    let full = [
        (Rect::new(14, 18, 26, 12), EqOn),
        (Rect::new(40, 18, 32, 12), EqAuto),
        (Rect::new(217, 18, 44, 12), EqPresets),
        (Rect::new(40, 37, 28, 10), EqAll(12)),
        (Rect::new(40, 64, 28, 10), EqAll(0)),
        (Rect::new(40, 92, 28, 10), EqAll(-12)),
    ];
    let content: &[_] = if shade { &shaded } else { &full };
    if let Some(widget) = find(&title, x, y).or_else(|| find(content, x, y)) {
        return widget;
    }
    if !shade {
        for slider in 0..11 {
            if Rect::new(eq_slider_x(slider), EQ_TOP, 14, 63).contains(x, y) {
                return EqSlider(slider);
            }
        }
    }
    Title
}

/// Size of the playlist window, which grows by steps of the size of its tiles.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PlaylistSize {
    pub width: i32,
    pub height: i32,
    pub shade: bool,
    /// Height of a line.
    pub row: i32,
}

/// Around the text of a line of the playlist, whose usual size is 10.
const ROW_SPACE: i32 = 3;
pub const PLAYLIST_FONT: u32 = 10;
const LIST_TOP: i32 = 20;
const BOTTOM: i32 = 38;
/// Width of the part of the bottom that has the visualizer.
pub const VISUALIZER_ROOM: i32 = 75;
const STEP_X: i32 = 25;
const STEP_Y: i32 = 29;

impl PlaylistSize {
    /// From a number of steps beyond the smallest size.
    pub fn new(steps_x: i32, steps_y: i32, shade: bool) -> Self {
        Self {
            width: WIDTH + steps_x.clamp(0, 80) * STEP_X,
            height: if shade {
                SHADE_HEIGHT
            } else {
                HEIGHT + steps_y.clamp(0, 60) * STEP_Y
            },
            shade,
            row: PLAYLIST_FONT as i32 + ROW_SPACE,
        }
    }

    /// With the lines of a size of font.
    pub fn with_font(self, size: u32) -> Self {
        Self {
            row: size as i32 + ROW_SPACE,
            ..self
        }
    }

    /// Steps of a window whose bottom right corner is dragged to `x`, `y`.
    pub fn steps_at(x: i32, y: i32) -> (i32, i32) {
        let steps = |size: i32, base: i32, step: i32| ((size - base + step / 2) / step).max(0);
        (steps(x, WIDTH, STEP_X), steps(y, HEIGHT, STEP_Y))
    }

    pub fn list(&self) -> Rect {
        Rect::new(
            12,
            LIST_TOP,
            self.width - 12 - 20,
            self.height - LIST_TOP - BOTTOM,
        )
    }

    /// Number of whole lines.
    pub fn rows(&self) -> usize {
        ((self.list().h - 3) / self.row).max(0) as usize
    }

    pub fn row(&self, row: i32) -> Rect {
        let list = self.list();
        Rect::new(list.x, list.y + 2 + row * self.row, list.w, self.row)
    }

    /// Line at a height of the window. Negative above the list.
    pub fn row_at(&self, y: i32) -> i32 {
        (y - self.row(0).y).div_euclid(self.row)
    }

    /// Small visualizer at the bottom, as soon as it fits.
    pub fn visualizer(&self) -> Option<Rect> {
        let fits = !self.shade && self.width >= WIDTH + VISUALIZER_ROOM;
        let left = self.width - 150 - VISUALIZER_ROOM;
        fits.then(|| Rect::new(left + 2, self.height - BOTTOM + 12, 72, 16))
    }

    pub fn scroll_travel(&self) -> i32 {
        self.list().h - 18
    }

    /// Button that opens a menu.
    pub fn menu_button(&self, menu: usize) -> Rect {
        let x = if menu == 4 {
            self.width - 44
        } else {
            14 + menu as i32 * 29
        };
        Rect::new(x, self.height - 30, 22, 18)
    }

    /// Place of an item of an open menu of `count` items: the last one covers the button.
    pub fn menu_item(&self, menu: usize, item: i32, count: i32) -> Rect {
        let button = self.menu_button(menu);
        Rect::new(button.x, button.y - (count - 1 - item) * 18, 22, 18)
    }

    pub fn widget(&self, x: i32, y: i32) -> Widget {
        use Widget::*;
        let (w, h) = (self.width, self.height);
        let title = [
            (Rect::new(w - 21, 3, 9, 9), Shade),
            (Rect::new(w - 11, 3, 9, 9), Close),
        ];
        if let Some(widget) = find(&title, x, y) {
            return widget;
        }
        if self.shade {
            // Skins draw an arrow there.
            let resize = Rect::new(w - 29, 0, 9, h);
            return if resize.contains(x, y) { Resize } else { Title };
        }
        let corner = Rect::new(w - 150, h - BOTTOM, 150, BOTTOM);
        let places = [
            (Rect::new(w - 20, h - 20, 20, 20), Resize),
            (Rect::new(w - 15, h - 36, 8, 5), ScrollUp),
            (Rect::new(w - 15, h - 31, 8, 5), ScrollDown),
            (Rect::new(w - 15, LIST_TOP, 8, self.list().h), Scroll),
            (Rect::new(corner.x + 6, corner.y + 21, 8, 9), Previous),
            (Rect::new(corner.x + 15, corner.y + 21, 8, 9), Play),
            (Rect::new(corner.x + 24, corner.y + 21, 8, 9), Pause),
            (Rect::new(corner.x + 33, corner.y + 21, 8, 9), Stop),
            (Rect::new(corner.x + 42, corner.y + 21, 8, 9), Next),
            (Rect::new(corner.x + 51, corner.y + 21, 8, 9), Eject),
        ];
        if let Some(widget) = find(&places, x, y) {
            return widget;
        }
        if let Some(menu) = (0..5).find(|&menu| self.menu_button(menu).contains(x, y)) {
            return Menu(menu);
        }
        if self.list().contains(x, y) {
            return Row(self.row_at(y).max(0));
        }
        Title
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_widgets() {
        assert_eq!(main_widget(268, 7, false), Widget::Close);
        assert_eq!(main_widget(40, 95, false), Widget::Play);
        assert_eq!(main_widget(2, 100, false), Widget::Title);
        assert_eq!(main_widget(178, 7, true), Widget::Play);
        // The letters touch each other: nothing goes out while the mouse slides.
        assert!((24..63).all(|y| main_widget(13, y, false).is_letter()));
        assert!(!main_widget(13, 63, false).is_letter());
        assert!(!main_widget(18, 40, false).is_letter());
        assert_eq!(eq_widget(80, 60, false), Widget::EqSlider(1));
        assert_eq!(eq_widget(80, 7, true), Widget::Volume);
        let labels = [42, 69, 97].map(|y| eq_widget(54, y, false));
        assert_eq!(labels, [12, 0, -12].map(Widget::EqAll));
        assert_eq!(eq_widget(54, 55, false), Widget::Title);
    }

    #[test]
    fn resizes_by_steps() {
        assert_eq!(PlaylistSize::steps_at(275, 116), (0, 0));
        assert_eq!(PlaylistSize::steps_at(302, 150), (1, 1));
        assert_eq!(PlaylistSize::steps_at(-50, 0), (0, 0));
        let size = PlaylistSize::new(1, 4, false);
        assert_eq!((size.width, size.height), (300, 232));
        assert_eq!(size.rows(), 13);
        assert_eq!(size.widget(50, 23), Widget::Row(0));
        assert_eq!([21, 22, 34, 35].map(|y| size.row_at(y)), [-1, 0, 0, 1]);
        assert_eq!(size.widget(299, 231), Widget::Resize);
        assert_eq!(size.widget(20, 210), Widget::Menu(0));
        let large = size.with_font(20);
        assert_eq!(large.rows(), 7);
        assert_eq!(
            [44, 45].map(|y| large.widget(50, y)),
            [0, 1].map(Widget::Row)
        );
        assert_eq!(PlaylistSize::new(2, 4, false).visualizer(), None);
        let place = PlaylistSize::new(3, 4, false).visualizer();
        assert_eq!(place, Some(Rect::new(127, 206, 72, 16)));
        let shade = PlaylistSize::new(1, 4, true);
        assert_eq!(shade.widget(270, 7), Widget::Title);
        assert_eq!(shade.widget(271, 7), Widget::Resize);
        assert_eq!(shade.widget(279, 13), Widget::Resize);
        assert_eq!(shade.widget(280, 7), Widget::Shade);
    }
}
