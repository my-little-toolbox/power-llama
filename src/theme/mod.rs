//! How the modern view looks: colors, borders, sizes. What draws it takes everything from here. It does not
//! say where things are, and does not know egui.

use std::sync::LazyLock;

use serde::{Deserialize, Deserializer, de};
use toml::{Table, Value};

/// Red, green, blue, and how much it hides what is behind.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Color(pub [u8; 4]);

pub const NONE: Color = Color([0; 4]);

#[derive(Debug, Clone, Deserialize)]
pub struct Theme {
    pub window: Box,
    pub title_bar: TitleBar,
    pub cover: Cover,
    pub song: Song,
    pub playlist: Playlist,
    pub scroll_bar: ScrollBar,
    pub search: Search,
    pub controls: Controls,
    pub button: Button,
    pub main_button: MainButton,
    pub position: Slide,
    pub volume: Slide,
    pub equalizer: Slide,
    pub spectrum: Spectrum,
}

/// Sizes are in points.
#[derive(Debug, Clone, Copy, Deserialize)]
pub struct Border {
    pub color: Color,
    pub width: f32,
}

#[derive(Debug, Clone, Deserialize)]
pub struct Box {
    pub background: Color,
    pub border: Border,
    pub rounding: f32,
}

/// Something that the mouse is on, or that is chosen.
#[derive(Debug, Clone, Copy, Deserialize)]
pub struct State {
    pub background: Color,
    pub color: Color,
}

#[derive(Debug, Clone, Deserialize)]
pub struct TitleBar {
    pub background: Color,
    pub text: Color,
    pub buttons: Color,
}

#[derive(Debug, Clone, Deserialize)]
pub struct Cover {
    pub border: Border,
    pub rounding: f32,
}

#[derive(Debug, Clone, Deserialize)]
pub struct Song {
    pub title: Color,
    pub artist: Color,
}

#[derive(Debug, Clone, Deserialize)]
pub struct Playlist {
    #[serde(flatten)]
    pub frame: Box,
    pub title: Color,
    pub text: Color,
    pub details: Color,
    pub odd: Color,
    pub line_rounding: f32,
    pub hovered: State,
    pub selected: State,
    pub playing: State,
}

#[derive(Debug, Clone, Deserialize)]
pub struct ScrollBar {
    pub width: f32,
    pub background: Color,
    pub handle: Color,
    pub hovered: Color,
    pub rounding: f32,
}

#[derive(Debug, Clone, Deserialize)]
pub struct Search {
    #[serde(flatten)]
    pub frame: Box,
    pub text: Color,
}

#[derive(Debug, Clone, Deserialize)]
pub struct Controls {
    pub background: Color,
}

#[derive(Debug, Clone, Deserialize)]
pub struct Button {
    pub color: Color,
    pub quiet: Color,
    pub on: Color,
    pub rounding: f32,
    pub hovered: State,
    pub pressed: State,
}

#[derive(Debug, Clone, Deserialize)]
pub struct MainButton {
    #[serde(flatten)]
    pub frame: Box,
    pub color: Color,
}

#[derive(Debug, Clone, Deserialize)]
pub struct Slide {
    /// Across its length.
    pub size: f32,
    pub before: Color,
    pub after: Color,
    pub rounding: f32,
    pub handle: Handle,
}

#[derive(Debug, Clone, Deserialize)]
pub struct Handle {
    pub background: Color,
    pub size: f32,
    pub rounding: f32,
}

#[derive(Debug, Clone, Deserialize)]
pub struct Spectrum {
    pub count: usize,
    pub gap: f32,
    pub rounding: f32,
    bars: Vec<Color>,
    pub peaks: Color,
}

impl Spectrum {
    pub fn bar(&self, index: usize) -> Color {
        let count = self.bars.len().max(1);
        self.bars.get(index % count).copied().unwrap_or(NONE)
    }
}

impl<'de> Deserialize<'de> for Color {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let text = String::deserialize(deserializer)?;
        if text == "none" {
            return Ok(NONE);
        }
        parse(&text).ok_or_else(|| de::Error::custom(format!("`{text}` is not a color")))
    }
}

/// `#rrggbb`, or `#rrggbbaa`.
fn parse(text: &str) -> Option<Color> {
    let digits = text.strip_prefix('#')?;
    if !digits.bytes().all(|byte| byte.is_ascii_hexdigit()) {
        return None;
    }
    let number = u32::from_str_radix(digits, 16).ok()?;
    match digits.len() {
        6 => Some(Color((number << 8 | 0xff).to_be_bytes())),
        8 => Some(Color(number.to_be_bytes())),
        _ => None,
    }
}

/// Puts the colors in the place of their names.
fn replace(value: &mut Value, colors: &Table) {
    match value {
        Value::String(text) => {
            if let Some(color) = colors.get(text.as_str()) {
                *value = color.clone();
            }
        }
        Value::Array(values) => values.iter_mut().for_each(|value| replace(value, colors)),
        Value::Table(table) => table
            .iter_mut()
            .for_each(|(_, value)| replace(value, colors)),
        _ => {}
    }
}

/// The settings of `over` take the place of the others.
fn merge(table: &mut Table, over: Table) {
    for (key, value) in over {
        match (table.get_mut(&key), value) {
            (Some(Value::Table(inside)), Value::Table(over)) => merge(inside, over),
            (_, value) => {
                table.insert(key, value);
            }
        }
    }
}

const DARK_FILE: &str = include_str!("dark.toml");

impl Theme {
    /// `small`: that of the small player, which has its own settings above the others.
    fn read(text: &str, small: bool) -> Result<Self, toml::de::Error> {
        let mut table: Table = text.parse()?;
        if let Some(Value::Table(own)) = table.remove("small")
            && small
        {
            merge(&mut table, own);
        }
        let colors = match table.remove("colors") {
            Some(Value::Table(colors)) => colors,
            _ => Table::new(),
        };
        let mut theme = Value::Table(table);
        replace(&mut theme, &colors);
        theme.try_into()
    }

    /// That of the program.
    pub fn dark() -> &'static Self {
        static DARK: LazyLock<Theme> =
            LazyLock::new(|| Theme::read(DARK_FILE, false).expect("the theme of the program"));
        &DARK
    }

    pub fn dark_small() -> &'static Self {
        static DARK: LazyLock<Theme> =
            LazyLock::new(|| Theme::read(DARK_FILE, true).expect("the theme of the small player"));
        &DARK
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn colors_have_names() {
        let theme = Theme::dark();
        assert_eq!(theme.window.background, Color([0x38, 0x33, 0x44, 0xff]));
        assert_eq!(theme.main_button.frame.background, theme.position.before);
        assert_eq!(theme.playlist.odd, NONE);
    }

    #[test]
    fn the_small_player_has_its_own_settings() {
        let (large, small) = (Theme::dark(), Theme::dark_small());
        assert_eq!(small.window.background, large.controls.background);
        assert_eq!(small.window.rounding, large.window.rounding);
        assert_ne!(small.window.background, large.window.background);
        assert_eq!(small.main_button.color, large.main_button.color);
    }

    #[test]
    fn bars_take_their_colors_in_turn() {
        let text = include_str!("dark.toml");
        let text = text.replace(r#"["accent"]"#, r##"["accent", "#01020304"]"##);
        let spectrum = Theme::read(&text, false).unwrap().spectrum;
        assert_eq!(spectrum.bar(3), Color([1, 2, 3, 4]));
        assert_eq!(spectrum.bar(2), spectrum.bar(0));
    }

    #[test]
    fn unknown_names_are_told() {
        let text = include_str!("dark.toml").replace(r#"before = "accent""#, r#"before = "acent""#);
        let error = Theme::read(&text, false).unwrap_err().to_string();
        assert!(error.contains("`acent` is not a color"), "{error}");
        for wrong in ["#12345", "#+12345", "123456", ""] {
            assert_eq!(parse(wrong), None, "{wrong}");
        }
    }
}
