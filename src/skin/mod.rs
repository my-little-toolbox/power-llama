//! Classic Winamp skins (.wsz).

mod archive;
mod bitmap;
mod builtin;
pub mod canvas;
pub mod cursor;
mod generic;
mod settings;
pub mod sprites;
pub mod text;

use std::collections::{HashMap, HashSet};
use std::fmt;
use std::path::Path;
use std::sync::LazyLock;

use archive::Archive;
use canvas::{Canvas, Color};
use cursor::Cursor;
pub use generic::GenericColors;
pub use settings::{PlaylistColors, Region, Regions, VisColors};
use sprites::{Sheet, Sprite};

#[derive(Debug)]
pub enum SkinError {
    Io(std::io::Error),
    Archive(String),
    TooLarge,
    /// No bitmap of a classic skin: maybe a modern skin, or another zip.
    NotASkin,
}

impl fmt::Display for SkinError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Io(e) => e.fmt(f),
            Self::Archive(e) => f.write_str(e),
            Self::TooLarge => f.write_str("archive too large"),
            Self::NotASkin => f.write_str("not a classic skin"),
        }
    }
}

impl std::error::Error for SkinError {}

impl From<std::io::Error> for SkinError {
    fn from(e: std::io::Error) -> Self {
        Self::Io(e)
    }
}

#[derive(Debug, Clone)]
pub struct Skin {
    sheets: HashMap<Sheet, Canvas>,
    /// Those that the skin really has. The others come from the skin of Power Llama.
    own: HashSet<Sheet>,
    /// The digits come from nums_ex.bmp, which has its own minus sign.
    pub extended_numbers: bool,
    pub vis_colors: VisColors,
    pub playlist: PlaylistColors,
    /// `None`: Arial.
    pub playlist_font: Option<String>,
    pub regions: Regions,
    /// By the name of their file. Where there is none, the cursor is that of the system.
    pub cursors: HashMap<&'static str, Cursor>,
}

/// What is kept of the pictures: `sprites` has nothing beyond.
const LARGEST_SHEET: i32 = 512;
/// The sides of those that are not Windows bitmaps, which must be read whole.
const LARGEST_PNG: u32 = 2048;

static BUILTIN: LazyLock<Skin> = LazyLock::new(builtin::skin);

impl Skin {
    /// The skin of Power Llama, which also replaces the missing files of others.
    pub fn builtin() -> Self {
        BUILTIN.clone()
    }

    pub fn load(path: &Path) -> Result<Self, SkinError> {
        Self::from_archive(&Archive::open(path)?)
    }

    pub fn from_bytes(bytes: &[u8]) -> Result<Self, SkinError> {
        Self::from_archive(&Archive::from_bytes(bytes)?)
    }

    fn from_archive(archive: &Archive) -> Result<Self, SkinError> {
        let mut skin = Self::builtin();
        skin.own.clear();
        for sheet in Sheet::ALL {
            let read = sheet
                .files()
                .iter()
                .find_map(|name| Some((*name, picture(archive, name)?)));
            if let Some((name, canvas)) = read {
                if sheet == Sheet::Numbers {
                    skin.extended_numbers = name == "nums_ex";
                }
                skin.sheets.insert(sheet, canvas);
                skin.own.insert(sheet);
            }
        }
        if skin.own.is_empty() {
            return Err(SkinError::NotASkin);
        }
        if let Some(text) = archive.text("viscolor.txt") {
            skin.vis_colors = settings::vis_colors(&text, &skin.vis_colors);
        }
        if let Some(text) = archive.text("pledit.txt") {
            skin.playlist = settings::playlist_colors(&text, &skin.playlist);
            skin.playlist_font = settings::playlist_font(&text);
        }
        if let Some(text) = archive.text("region.txt") {
            skin.regions = settings::regions(&text);
        }
        let cursors = cursor::FILES.into_iter().filter_map(|name| {
            let bytes = archive.get(&format!("{name}.cur"))?;
            Some((name, Cursor::read(bytes)?))
        });
        skin.cursors = cursors.collect();
        Ok(skin)
    }

    pub fn sheet(&self, sheet: Sheet) -> &Canvas {
        &self.sheets[&sheet]
    }

    fn has(&self, sheet: Sheet) -> bool {
        self.own.contains(&sheet)
    }

    pub fn draw(&self, target: &mut Canvas, sprite: Sprite, x: i32, y: i32) {
        target.blit(self.sheet(sprite.sheet), sprite.rect, x, y);
    }

    pub fn draw_text(&self, target: &mut Canvas, value: &str, x: i32, y: i32) {
        for (i, c) in value.chars().enumerate() {
            let x = x + i as i32 * text::CHAR_WIDTH;
            target.blit(self.sheet(Sheet::Text), text::cell(c), x, y);
        }
    }

    /// Of the characters of the font, for those that it lacks: the color farthest from what is behind.
    pub fn text_color(&self) -> Color {
        let sheet = self.sheet(Sheet::Text);
        let blank = text::cell(' ');
        let behind = sheet.get(blank.x, blank.y).unwrap_or_default();
        let distance = |color: &Color| -> u32 {
            let parts = color.iter().zip(behind).take(3);
            parts.map(|(a, b)| u32::from(a.abs_diff(b)).pow(2)).sum()
        };
        let letters = ('a'..='z').map(text::cell);
        let pixels = letters.flat_map(|cell| {
            (cell.y..cell.y + cell.h)
                .flat_map(move |y| (cell.x..cell.x + cell.w).map(move |x| (x, y)))
        });
        let colors = pixels.filter_map(|(x, y)| sheet.get(x, y));
        colors.max_by_key(distance).unwrap_or(behind)
    }

    /// Color of the line `y` (0 to 18) of the equalizer graph. Skins may have none: no graph then.
    pub fn graph_color(&self, y: i32) -> Option<Color> {
        let (x, top) = sprites::equalizer::GRAPH_COLORS;
        self.sheet(Sheet::EqMain).get(x, top + y)
    }
}

fn picture(archive: &Archive, name: &str) -> Option<Canvas> {
    ["bmp", "png"].iter().find_map(|extension| {
        let bytes = archive.get(&format!("{name}.{extension}"))?;
        // The content decides: some files have the wrong extension.
        if bytes.starts_with(b"BM") {
            return bitmap::read(bytes);
        }
        Some(decode(bytes, LARGEST_PNG)?.cropped(LARGEST_SHEET).opaque())
    })
}

/// Reads a picture that is not a Windows bitmap. `largest`: its sides.
fn decode(bytes: &[u8], largest: u32) -> Option<Canvas> {
    let mut reader = image::ImageReader::new(std::io::Cursor::new(bytes))
        .with_guessed_format()
        .ok()?;
    let mut limits = image::Limits::default();
    limits.max_image_width = Some(largest);
    limits.max_image_height = Some(largest);
    reader.limits(limits);
    let picture = reader.decode().ok()?.into_rgba8();
    let (width, height) = picture.dimensions();
    Some(Canvas::from_rgba(width, height, &picture))
}
