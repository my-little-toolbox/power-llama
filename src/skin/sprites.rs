//! Where each element of the interface lies in the bitmaps of a classic skin.

use super::canvas::Rect;

/// The bitmaps of a classic skin.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Sheet {
    Main,
    TitleBar,
    CButtons,
    ShufRep,
    MonoSter,
    Numbers,
    PlayPaus,
    PosBar,
    Volume,
    Balance,
    Text,
    EqMain,
    EqEx,
    PlEdit,
    Gen,
    GenEx,
}

impl Sheet {
    pub const ALL: [Sheet; 16] = [
        Sheet::Main,
        Sheet::TitleBar,
        Sheet::CButtons,
        Sheet::ShufRep,
        Sheet::MonoSter,
        Sheet::Numbers,
        Sheet::PlayPaus,
        Sheet::PosBar,
        Sheet::Volume,
        Sheet::Balance,
        Sheet::Text,
        Sheet::EqMain,
        Sheet::EqEx,
        Sheet::PlEdit,
        Sheet::Gen,
        Sheet::GenEx,
    ];

    /// Files that can provide this sheet, best first, without extension.
    pub const fn files(self) -> &'static [&'static str] {
        match self {
            Sheet::Main => &["main"],
            Sheet::TitleBar => &["titlebar"],
            Sheet::CButtons => &["cbuttons"],
            Sheet::ShufRep => &["shufrep"],
            Sheet::MonoSter => &["monoster"],
            Sheet::Numbers => &["nums_ex", "numbers"],
            Sheet::PlayPaus => &["playpaus"],
            Sheet::PosBar => &["posbar"],
            Sheet::Volume => &["volume"],
            // Like Winamp: older skins only have volume.bmp.
            Sheet::Balance => &["balance", "volume"],
            Sheet::Text => &["text"],
            Sheet::EqMain => &["eqmain"],
            Sheet::EqEx => &["eq_ex"],
            Sheet::PlEdit => &["pledit"],
            Sheet::Gen => &["gen"],
            Sheet::GenEx => &["genex"],
        }
    }
}

#[derive(Debug, Clone, Copy)]
pub struct Sprite {
    pub sheet: Sheet,
    pub rect: Rect,
}

const fn s(sheet: Sheet, x: i32, y: i32, w: i32, h: i32) -> Sprite {
    Sprite {
        sheet,
        rect: Rect::new(x, y, w, h),
    }
}

/// The two looks of a button.
#[derive(Debug, Clone, Copy)]
pub struct Button {
    pub normal: Sprite,
    pub pressed: Sprite,
}

impl Button {
    pub const fn get(&self, pressed: bool) -> Sprite {
        if pressed { self.pressed } else { self.normal }
    }
}

const fn button(sheet: Sheet, a: (i32, i32), b: (i32, i32), w: i32, h: i32) -> Button {
    Button {
        normal: s(sheet, a.0, a.1, w, h),
        pressed: s(sheet, b.0, b.1, w, h),
    }
}

/// A button that stays on or off.
#[derive(Debug, Clone, Copy)]
pub struct Toggle {
    pub off: Button,
    pub on: Button,
}

impl Toggle {
    pub const fn get(&self, on: bool, pressed: bool) -> Sprite {
        if on {
            self.on.get(pressed)
        } else {
            self.off.get(pressed)
        }
    }
}

pub mod main {
    use super::*;
    use Sheet::*;

    pub const BACKGROUND: Sprite = s(Main, 0, 0, 275, 116);
    pub const TITLE: Button = button(TitleBar, (27, 15), (27, 0), 275, 14);
    pub const SHADE_TITLE: Button = button(TitleBar, (27, 42), (27, 29), 275, 14);
    pub const OPTIONS: Button = button(TitleBar, (0, 0), (0, 9), 9, 9);
    pub const MINIMIZE: Button = button(TitleBar, (9, 0), (9, 9), 9, 9);
    pub const SHADE: Button = button(TitleBar, (0, 18), (9, 18), 9, 9);
    pub const UNSHADE: Button = button(TitleBar, (0, 27), (9, 27), 9, 9);
    pub const CLOSE: Button = button(TitleBar, (18, 0), (18, 9), 9, 9);
    pub const SHADE_POSITION: Sprite = s(TitleBar, 0, 36, 17, 7);
    pub const SHADE_THUMB_LEFT: Sprite = s(TitleBar, 17, 36, 3, 7);
    pub const SHADE_THUMB: Sprite = s(TitleBar, 20, 36, 3, 7);
    pub const SHADE_THUMB_RIGHT: Sprite = s(TitleBar, 23, 36, 3, 7);

    pub const CLUTTER: Sprite = s(TitleBar, 304, 0, 8, 43);
    pub const CLUTTER_O: Sprite = s(TitleBar, 304, 47, 8, 8);
    pub const CLUTTER_A: Sprite = s(TitleBar, 312, 55, 8, 7);
    pub const CLUTTER_I: Sprite = s(TitleBar, 320, 62, 8, 7);
    pub const CLUTTER_D: Sprite = s(TitleBar, 328, 69, 8, 8);
    pub const CLUTTER_V: Sprite = s(TitleBar, 336, 77, 8, 7);

    pub const PREVIOUS: Button = button(CButtons, (0, 0), (0, 18), 23, 18);
    pub const PLAY: Button = button(CButtons, (23, 0), (23, 18), 23, 18);
    pub const PAUSE: Button = button(CButtons, (46, 0), (46, 18), 23, 18);
    pub const STOP: Button = button(CButtons, (69, 0), (69, 18), 23, 18);
    pub const NEXT: Button = button(CButtons, (92, 0), (92, 18), 22, 18);
    pub const EJECT: Button = button(CButtons, (114, 0), (114, 16), 22, 16);

    pub const SHUFFLE: Toggle = Toggle {
        off: button(ShufRep, (28, 0), (28, 15), 47, 15),
        on: button(ShufRep, (28, 30), (28, 45), 47, 15),
    };
    pub const REPEAT: Toggle = Toggle {
        off: button(ShufRep, (0, 0), (0, 15), 28, 15),
        on: button(ShufRep, (0, 30), (0, 45), 28, 15),
    };
    pub const EQUALIZER: Toggle = Toggle {
        off: button(ShufRep, (0, 61), (46, 61), 23, 12),
        on: button(ShufRep, (0, 73), (46, 73), 23, 12),
    };
    pub const PLAYLIST: Toggle = Toggle {
        off: button(ShufRep, (23, 61), (69, 61), 23, 12),
        on: button(ShufRep, (23, 73), (69, 73), 23, 12),
    };

    /// "Pressed" is the lit state.
    pub const STEREO: Button = button(MonoSter, (0, 12), (0, 0), 29, 12);
    pub const MONO: Button = button(MonoSter, (29, 12), (29, 0), 27, 12);

    pub const PLAYING: Sprite = s(PlayPaus, 0, 0, 9, 9);
    pub const PAUSED: Sprite = s(PlayPaus, 9, 0, 9, 9);
    pub const STOPPED: Sprite = s(PlayPaus, 18, 0, 9, 9);
    /// The light beside it. The other one, at 39, is for a stream that is late.
    pub const PLAYING_LIGHT: Sprite = s(PlayPaus, 36, 0, 3, 9);

    pub const POSITION: Sprite = s(PosBar, 0, 0, 248, 10);
    pub const POSITION_THUMB: Button = button(PosBar, (248, 0), (278, 0), 29, 10);

    pub const VOLUME_THUMB: Button = button(Volume, (15, 422), (0, 422), 14, 11);
    pub const BALANCE_THUMB: Button = button(Balance, (15, 422), (0, 422), 14, 11);

    /// `level`: 0 (empty) to 27 (full).
    pub const fn volume(level: i32) -> Sprite {
        s(Volume, 0, level * 15, 68, 13)
    }

    /// `level`: 0 (centered) to 27 (fully to one side).
    pub const fn balance(level: i32) -> Sprite {
        s(Balance, 9, level * 15, 38, 13)
    }

    pub const fn digit(n: i32) -> Sprite {
        s(Numbers, n * 9, 0, 9, 13)
    }
    /// Minus sign of nums_ex.bmp.
    pub const MINUS_EX: Sprite = s(Numbers, 99, 0, 9, 13);
    /// Minus sign of numbers.bmp: the middle of the digit 2.
    pub const MINUS: Sprite = s(Numbers, 20, 6, 5, 1);
}

pub mod equalizer {
    use super::*;
    use Sheet::*;

    pub const BACKGROUND: Sprite = s(EqMain, 0, 0, 275, 116);
    pub const TITLE: Button = button(EqMain, (0, 149), (0, 134), 275, 14);
    pub const CLOSE: Button = button(EqMain, (0, 116), (0, 125), 9, 9);
    pub const ON: Toggle = Toggle {
        off: button(EqMain, (10, 119), (128, 119), 26, 12),
        on: button(EqMain, (69, 119), (187, 119), 26, 12),
    };
    pub const AUTO: Toggle = Toggle {
        off: button(EqMain, (36, 119), (154, 119), 32, 12),
        on: button(EqMain, (95, 119), (213, 119), 32, 12),
    };
    pub const PRESETS: Button = button(EqMain, (224, 164), (224, 176), 44, 12);
    pub const THUMB: Button = button(EqMain, (0, 164), (0, 176), 11, 11);
    pub const GRAPH: Sprite = s(EqMain, 0, 294, 113, 19);
    pub const PREAMP_LINE: Sprite = s(EqMain, 0, 314, 113, 1);
    /// One color for each line of the graph.
    pub const GRAPH_COLORS: (i32, i32) = (115, 294);

    /// `level`: 0 (-12 dB) to 27 (+12 dB).
    pub const fn slider(level: i32) -> Sprite {
        s(EqMain, 13 + level % 14 * 15, 164 + level / 14 * 65, 14, 63)
    }

    pub const SHADE_TITLE: Button = button(EqEx, (0, 15), (0, 0), 275, 14);
    pub const SHADE_PRESSED: Sprite = s(EqEx, 1, 38, 9, 9);
    pub const UNSHADE_PRESSED: Sprite = s(EqEx, 1, 47, 9, 9);
    pub const SHADE_CLOSE: Button = button(EqEx, (11, 38), (11, 47), 9, 9);
    /// Left, center and right looks.
    pub const SHADE_VOLUME: [Sprite; 3] = [
        s(EqEx, 1, 30, 3, 7),
        s(EqEx, 4, 30, 3, 7),
        s(EqEx, 7, 30, 3, 7),
    ];
    pub const SHADE_BALANCE: [Sprite; 3] = [
        s(EqEx, 11, 30, 3, 7),
        s(EqEx, 14, 30, 3, 7),
        s(EqEx, 17, 30, 3, 7),
    ];
}

pub mod playlist {
    use super::*;
    use Sheet::*;

    pub const TOP_LEFT: Button = button(PlEdit, (0, 21), (0, 0), 25, 20);
    pub const TOP_TITLE: Button = button(PlEdit, (26, 21), (26, 0), 100, 20);
    pub const TOP_TILE: Button = button(PlEdit, (127, 21), (127, 0), 25, 20);
    pub const TOP_RIGHT: Button = button(PlEdit, (153, 21), (153, 0), 25, 20);
    pub const LEFT_TILE: Sprite = s(PlEdit, 0, 42, 12, 29);
    pub const RIGHT_TILE: Sprite = s(PlEdit, 31, 42, 20, 29);
    pub const BOTTOM_LEFT: Sprite = s(PlEdit, 0, 72, 125, 38);
    pub const BOTTOM_TILE: Sprite = s(PlEdit, 179, 0, 25, 38);
    pub const BOTTOM_RIGHT: Sprite = s(PlEdit, 126, 72, 150, 38);
    pub const BOTTOM_VISUALIZER: Sprite = s(PlEdit, 205, 0, 75, 38);
    pub const SCROLL_THUMB: Button = button(PlEdit, (52, 53), (61, 53), 8, 18);
    pub const CLOSE_PRESSED: Sprite = s(PlEdit, 52, 42, 9, 9);
    pub const SHADE_PRESSED: Sprite = s(PlEdit, 62, 42, 9, 9);
    pub const UNSHADE_PRESSED: Sprite = s(PlEdit, 150, 42, 9, 9);
    pub const SHADE_LEFT: Sprite = s(PlEdit, 72, 42, 25, 14);
    pub const SHADE_TILE: Sprite = s(PlEdit, 72, 57, 25, 14);
    pub const SHADE_RIGHT: Button = button(PlEdit, (99, 57), (99, 42), 50, 14);

    /// Column (normal, highlighted) of the buttons of each menu, then their number.
    pub const MENUS: [(i32, i32, i32); 5] = [
        (0, 23, 3),
        (54, 77, 4),
        (104, 127, 3),
        (154, 177, 3),
        (204, 227, 3),
    ];
    /// Decoration on the left of each menu.
    pub const MENU_BARS: [i32; 5] = [48, 100, 150, 200, 250];

    /// `item`: from top to bottom on the screen.
    pub const fn menu_item(menu: usize, item: i32, highlighted: bool) -> Sprite {
        let x = if highlighted {
            MENUS[menu].1
        } else {
            MENUS[menu].0
        };
        // The first item of the menu that removes files is the last one in the bitmap.
        let item = if menu == 1 { (item + 3) % 4 } else { item };
        s(PlEdit, x, 111 + item * 19, 22, 18)
    }

    pub const fn menu_bar(menu: usize) -> Sprite {
        s(PlEdit, MENU_BARS[menu], 111, 3, MENUS[menu].2 * 18)
    }
}

/// The frame of generic windows. "Pressed" is the look of the window that has the focus.
pub mod generic {
    use super::*;

    pub const SHEET: Sheet = Sheet::Gen;
    pub const TOP_LEFT: Button = button(SHEET, (0, 21), (0, 0), 25, 20);
    pub const TITLE_LEFT: Button = button(SHEET, (26, 21), (26, 0), 25, 20);
    pub const TITLE_FILL: Button = button(SHEET, (52, 21), (52, 0), 25, 20);
    pub const TITLE_RIGHT: Button = button(SHEET, (78, 21), (78, 0), 25, 20);
    pub const TOP_FILL: Button = button(SHEET, (104, 21), (104, 0), 25, 20);
    pub const TOP_RIGHT: Button = button(SHEET, (130, 21), (130, 0), 25, 20);
    pub const BOTTOM_LEFT: Sprite = s(SHEET, 0, 42, 125, 14);
    pub const BOTTOM_RIGHT: Sprite = s(SHEET, 0, 57, 125, 14);
    pub const BOTTOM: Sprite = s(SHEET, 127, 72, 25, 14);
    pub const LEFT: Sprite = s(SHEET, 127, 42, 11, 29);
    pub const RIGHT: Sprite = s(SHEET, 139, 42, 8, 29);
    /// Just above the bottom.
    pub const LEFT_END: Sprite = s(SHEET, 158, 42, 11, 24);
    pub const RIGHT_END: Sprite = s(SHEET, 170, 42, 8, 24);
    pub const CLOSE_PRESSED: Sprite = s(SHEET, 148, 42, 9, 9);

    /// Lines of the letters of the titles, with the focus and without. Each letter has its own
    /// width: the color of the first pixel separates them.
    pub const LETTERS: (i32, i32) = (88, 96);
    pub const LETTER_HEIGHT: i32 = 7;

    /// Its ends, 4 pixels wide, are fixed; the middle is stretched.
    pub const BUTTON: super::Button = button(Sheet::GenEx, (0, 0), (0, 15), 47, 15);
    pub const BUTTON_END: i32 = 4;
    /// The first color of genex.bmp, on its first line. The others follow, one pixel out of two.
    pub const COLORS_X: i32 = 48;
}
