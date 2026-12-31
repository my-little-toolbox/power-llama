//! Colors of generic windows: genex.bmp, or the playlist.

use super::Skin;
use super::canvas::{Color, rgb};
use super::sprites::{Sheet, generic as sprites};

/// Colors of lists, menus and dialogs.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct GenericColors {
    pub item_bg: Color,
    pub item_fg: Color,
    pub window_bg: Color,
    pub button_fg: Color,
    pub window_fg: Color,
    pub divider: Color,
    pub selected_bg: Color,
    pub selected_fg: Color,
}

impl Skin {
    /// Colors of generic windows. A skin that draws their frame without telling them in genex.bmp has
    /// those of the playlist.
    pub fn window_colors(&self) -> GenericColors {
        if self.has(Sheet::Gen) && !self.has(Sheet::GenEx) {
            self.list_colors()
        } else {
            self.genex_colors()
        }
    }

    /// Colors of menus. Skins older than genex.bmp only tell those of the playlist.
    pub fn menu_colors(&self) -> GenericColors {
        if self.has(Sheet::GenEx) {
            self.genex_colors()
        } else {
            self.list_colors()
        }
    }

    fn list_colors(&self) -> GenericColors {
        let list = &self.playlist;
        GenericColors {
            item_bg: list.normal_bg,
            item_fg: list.normal,
            window_bg: list.normal_bg,
            // The buttons are still those of genex.bmp.
            button_fg: self.genex_colors().button_fg,
            window_fg: list.normal,
            divider: list.normal,
            selected_bg: list.selected_bg,
            selected_fg: list.current,
        }
    }

    fn genex_colors(&self) -> GenericColors {
        // The skins made before a color was added have none, or this one.
        const UNSET: Color = rgb(0, 198, 255);
        let sheet = self.sheet(Sheet::GenEx);
        let color = |i: i32| sheet.get(sprites::COLORS_X + i * 2, 0);
        let known = |i, other: Color| color(i).unwrap_or(other);
        let newer = |i, other: Color| color(i).filter(|c| *c != UNSET).unwrap_or(other);
        let list = &self.playlist;
        let item_bg = known(0, list.normal_bg);
        let item_fg = known(1, list.normal);
        let window_fg = known(4, item_fg);
        GenericColors {
            item_bg,
            item_fg,
            window_bg: known(2, item_bg),
            button_fg: known(3, window_fg),
            window_fg,
            divider: known(5, item_fg),
            selected_fg: newer(18, item_fg),
            selected_bg: newer(19, known(6, list.selected_bg)),
        }
    }
}
