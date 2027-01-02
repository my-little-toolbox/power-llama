//! How the modern view looks: colors, pictures, borders, sizes. What draws it takes everything from here. It
//! does not say where things are, and does not know egui.
//!
//! `dark.toml` is the theme of the program, and has every setting. `package.rs` reads those of the user, which
//! only say what differs from it.

mod colors;
pub mod package;
mod watch;

use std::collections::BTreeMap;

use serde::{Deserialize, Deserializer, de};
use toml::{Table, Value};

pub use colors::{Color, NONE, Palette};
pub use package::Package;
pub use watch::Watch;

/// Names of the signs that a theme can draw.
pub const ICONS: [&str; 21] = [
    "play",
    "pause",
    "stop",
    "previous",
    "next",
    "shuffle",
    "repeat",
    "volume",
    "muted",
    "equalizer",
    "visuals",
    "search",
    "add",
    "menu",
    "classic",
    "small",
    "large",
    "minimize",
    "maximize",
    "close",
    "list",
];

/// The cover that the program draws by itself.
pub const PLACEHOLDER: &str = "llamelody";

/// What is behind something.
#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(try_from = "Value")]
pub enum Fill {
    Plain(Color),
    /// The angle is in degrees: 0 goes up, 90 to the right.
    Gradient {
        from: Color,
        to: Color,
        angle: f32,
    },
    Picture(Picture),
}

#[derive(Debug, Clone, PartialEq)]
pub struct Picture {
    /// The name of its file.
    pub image: String,
    pub fit: Fit,
    /// Over it.
    pub shade: Color,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Fit {
    Stretch,
    /// Cut where it is too large.
    Cover,
    /// Its height in points. `None`: that of the place.
    Tile(Option<f32>),
}

#[derive(Debug, Clone, PartialEq, Deserialize)]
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
    /// Pictures, by the name of the sign.
    pub icons: BTreeMap<String, String>,
    pub position: Position,
    pub volume: Slide,
    pub equalizer: Slide,
    pub spectrum: Spectrum,
    pub bottom: Bottom,
}

/// Sizes are in points.
#[derive(Debug, Clone, Copy, PartialEq, Deserialize)]
pub struct Border {
    pub color: Color,
    #[serde(deserialize_with = "points::<_, 20>")]
    pub width: f32,
}

#[derive(Debug, Clone, PartialEq, Deserialize)]
pub struct Box {
    pub background: Fill,
    pub border: Border,
    #[serde(deserialize_with = "points::<_, 100>")]
    pub rounding: f32,
}

/// Something that the mouse is on, or that is chosen.
#[derive(Debug, Clone, PartialEq, Deserialize)]
pub struct State {
    pub background: Fill,
    pub color: Color,
}

#[derive(Debug, Clone, PartialEq, Deserialize)]
pub struct TitleBar {
    pub background: Fill,
    pub text: Color,
    pub buttons: Color,
}

#[derive(Debug, Clone, PartialEq, Deserialize)]
pub struct Cover {
    pub border: Border,
    #[serde(deserialize_with = "points::<_, 200>")]
    pub rounding: f32,
    /// `PLACEHOLDER`, or a picture of the theme.
    pub placeholder: String,
}

#[derive(Debug, Clone, PartialEq, Deserialize)]
pub struct Song {
    pub title: Color,
    pub artist: Color,
}

#[derive(Debug, Clone, PartialEq, Deserialize)]
pub struct Playlist {
    #[serde(flatten)]
    pub frame: Box,
    pub title: Color,
    pub text: Color,
    pub details: Color,
    pub odd: Fill,
    #[serde(deserialize_with = "points::<_, 100>")]
    pub line_rounding: f32,
    pub hovered: State,
    pub selected: State,
    pub playing: State,
}

#[derive(Debug, Clone, PartialEq, Deserialize)]
pub struct ScrollBar {
    #[serde(deserialize_with = "points::<_, 30>")]
    pub width: f32,
    pub background: Fill,
    pub handle: Fill,
    pub hovered: Fill,
    pub border: Border,
    #[serde(deserialize_with = "points::<_, 100>")]
    pub rounding: f32,
}

#[derive(Debug, Clone, PartialEq, Deserialize)]
pub struct Search {
    #[serde(flatten)]
    pub frame: Box,
    pub text: Color,
}

#[derive(Debug, Clone, PartialEq, Deserialize)]
pub struct Controls {
    pub background: Fill,
    pub border: Border,
}

#[derive(Debug, Clone, PartialEq, Deserialize)]
pub struct Button {
    #[serde(flatten)]
    pub frame: Box,
    pub color: Color,
    pub quiet: Color,
    pub on: Color,
    pub hovered: State,
    pub pressed: State,
}

#[derive(Debug, Clone, PartialEq, Deserialize)]
pub struct MainButton {
    #[serde(flatten)]
    pub frame: Box,
    pub color: Color,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Place {
    Inside,
    Edge,
}

#[derive(Debug, Clone, PartialEq, Deserialize)]
pub struct Position {
    pub place: Place,
    #[serde(flatten)]
    pub slide: Slide,
}

#[derive(Debug, Clone, PartialEq, Deserialize)]
pub struct Slide {
    /// Across its length.
    #[serde(deserialize_with = "points::<_, 36>")]
    pub size: f32,
    pub before: Fill,
    pub after: Fill,
    pub border: Border,
    #[serde(deserialize_with = "points::<_, 100>")]
    pub rounding: f32,
    pub handle: Handle,
}

#[derive(Debug, Clone, PartialEq, Deserialize)]
pub struct Handle {
    pub background: Fill,
    #[serde(deserialize_with = "points::<_, 48>")]
    pub size: f32,
    #[serde(deserialize_with = "points::<_, 100>")]
    pub rounding: f32,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Style {
    Bars,
    Line,
}

#[derive(Debug, Clone, PartialEq, Deserialize)]
pub struct Spectrum {
    pub style: Style,
    #[serde(deserialize_with = "count")]
    pub count: usize,
    #[serde(deserialize_with = "points::<_, 50>")]
    pub gap: f32,
    #[serde(deserialize_with = "points::<_, 100>")]
    pub rounding: f32,
    pub background: Fill,
    #[serde(deserialize_with = "bars")]
    bars: Vec<Fill>,
    pub peaks: Color,
}

#[derive(Debug, Clone, PartialEq, Deserialize)]
pub struct Bottom {
    pub background: Fill,
    #[serde(deserialize_with = "points::<_, 14>")]
    pub height: f32,
}

impl Spectrum {
    pub fn bar(&self, index: usize) -> &Fill {
        // Never empty: see `bars`.
        &self.bars[index % self.bars.len()]
    }
}

impl Fill {
    /// The color that is the nearest of it, where nothing else can be drawn.
    pub fn color(&self) -> Color {
        match self {
            Self::Plain(color) => *color,
            Self::Gradient { from, .. } => *from,
            Self::Picture(picture) => picture.shade,
        }
    }
}

fn points<'de, D: Deserializer<'de>, const MOST: u32>(deserializer: D) -> Result<f32, D::Error> {
    let value = f32::deserialize(deserializer)?;
    if (0.0..=MOST as f32).contains(&value) {
        Ok(value)
    } else {
        Err(de::Error::custom(format!(
            "{value} is not between 0 and {MOST}"
        )))
    }
}

fn count<'de, D: Deserializer<'de>>(deserializer: D) -> Result<usize, D::Error> {
    let value = i64::deserialize(deserializer)?;
    if (2..=128).contains(&value) {
        Ok(value as usize)
    } else {
        Err(de::Error::custom(format!(
            "{value} is not between 2 and 128"
        )))
    }
}

fn bars<'de, D: Deserializer<'de>>(deserializer: D) -> Result<Vec<Fill>, D::Error> {
    let bars = Vec::deserialize(deserializer)?;
    if (1..=128).contains(&bars.len()) {
        Ok(bars)
    } else {
        Err(de::Error::custom("between 1 and 128 bars are needed"))
    }
}

impl<'de> Deserialize<'de> for Color {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        named(&String::deserialize(deserializer)?).map_err(de::Error::custom)
    }
}

/// The names of the theme have already been replaced.
fn named(text: &str) -> Result<Color, String> {
    if text == "none" {
        return Ok(NONE);
    }
    Color::parse(text).ok_or_else(|| format!("`{text}` is not a color, nor the name of one"))
}

impl TryFrom<Value> for Fill {
    type Error = String;

    fn try_from(value: Value) -> Result<Self, String> {
        let table = match value {
            Value::String(text) => return named(&text).map(Self::Plain),
            Value::Table(table) => table,
            _ => return Err("a color, a gradient or a picture is needed".to_owned()),
        };
        let only = |known: &[&str]| match table.keys().find(|key| !known.contains(&key.as_str())) {
            Some(key) => Err(format!("`{key}` is not known here")),
            None => Ok(()),
        };
        let text = |key: &str| match table.get(key) {
            Some(Value::String(text)) => Ok(Some(text.as_str())),
            Some(_) => Err(format!("`{key}` must be a text, between quotes")),
            None => Ok(None),
        };
        let color = |key: &str| text(key)?.map(named).transpose();
        let number = |key: &str, low: f32, high: f32| {
            let value = match table.get(key) {
                Some(Value::Integer(value)) => *value as f32,
                Some(Value::Float(value)) => *value as f32,
                Some(_) => return Err(format!("`{key}` must be a number")),
                None => return Ok(None),
            };
            if (low..=high).contains(&value) {
                Ok(Some(value))
            } else {
                Err(format!("`{key}` must be between {low} and {high}"))
            }
        };
        if let Some(image) = text("image")? {
            only(&["image", "fit", "tile", "size", "shade"])?;
            let tile = match table.get("tile") {
                Some(Value::Boolean(tile)) => *tile,
                Some(_) => return Err("`tile` must be true or false".to_owned()),
                None => false,
            };
            let size = number("size", 4.0, 1000.0)?;
            let fit = match (tile, text("fit")?) {
                (true, None) => Fit::Tile(size),
                (true, Some(_)) => return Err("`fit` and `tile` do not go together".to_owned()),
                (false, None | Some("stretch")) => Fit::Stretch,
                (false, Some("cover")) => Fit::Cover,
                (false, Some(_)) => return Err("`fit` is \"stretch\" or \"cover\"".to_owned()),
            };
            return Ok(Self::Picture(Picture {
                image: image.to_owned(),
                fit,
                shade: color("shade")?.unwrap_or(NONE),
            }));
        }
        if let Some(color) = color("color")? {
            only(&["color", "opacity"])?;
            let opacity = number("opacity", 0.0, 1.0)?.unwrap_or(1.0);
            return Ok(Self::Plain(color.with_opacity(opacity)));
        }
        if let (Some(from), Some(to)) = (color("from")?, color("to")?) {
            only(&["from", "to", "angle"])?;
            let angle = number("angle", -360.0, 360.0)?.unwrap_or(180.0);
            return Ok(Self::Gradient { from, to, angle });
        }
        Err("`color`, `from` and `to`, or `image` is needed".to_owned())
    }
}

/// Settings whose texts are not colors.
const WORDS: [&str; 6] = ["image", "fit", "place", "style", "placeholder", "icons"];

/// Puts the colors in the place of their names.
fn replace(value: &mut Value, colors: &Palette) {
    match value {
        Value::String(text) => {
            if let Some(color) = colors.get(text.as_str()) {
                *text = color.text();
            }
        }
        Value::Array(values) => values.iter_mut().for_each(|value| replace(value, colors)),
        Value::Table(table) => {
            let words = |key: &str| WORDS.contains(&key);
            for (_, value) in table.iter_mut().filter(|(key, _)| !words(key)) {
                replace(value, colors);
            }
        }
        _ => {}
    }
}

/// The settings of `over` take the place of the others.
fn merge(table: &mut Table, over: &Table) {
    for (key, value) in over {
        match (table.get_mut(key), value) {
            (Some(Value::Table(inside)), Value::Table(over)) => merge(inside, over),
            _ => {
                table.insert(key.clone(), value.clone());
            }
        }
    }
}

impl Theme {
    /// `table` has every setting of `dark.toml`.
    fn from_table(table: &Table, colors: &Palette) -> Result<Self, toml::de::Error> {
        let mut value = Value::Table(table.clone());
        replace(&mut value, colors);
        value.try_into()
    }
}
