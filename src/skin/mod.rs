//! Classic Winamp skins (.wsz).

mod archive;
mod builtin;
pub mod canvas;
mod settings;
pub mod sprites;
pub mod text;

use std::collections::HashMap;
use std::fmt;
use std::path::Path;
use std::sync::LazyLock;

use archive::Archive;
use canvas::{Canvas, Color};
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
    /// The digits come from nums_ex.bmp, which has its own minus sign.
    pub extended_numbers: bool,
    pub vis_colors: VisColors,
    pub playlist: PlaylistColors,
    pub regions: Regions,
}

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
        let mut found = false;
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
                found = true;
            }
        }
        if !found {
            return Err(SkinError::NotASkin);
        }
        if let Some(text) = archive.text("viscolor.txt") {
            skin.vis_colors = settings::vis_colors(&text, &skin.vis_colors);
        }
        if let Some(text) = archive.text("pledit.txt") {
            skin.playlist = settings::playlist_colors(&text, &skin.playlist);
        }
        if let Some(text) = archive.text("region.txt") {
            skin.regions = settings::regions(&text);
        }
        Ok(skin)
    }

    pub fn sheet(&self, sheet: Sheet) -> &Canvas {
        &self.sheets[&sheet]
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

    /// Color of the line `y` (0 to 18) of the equalizer graph.
    pub fn graph_color(&self, y: i32) -> Color {
        let (x, top) = sprites::equalizer::GRAPH_COLORS;
        self.sheet(Sheet::EqMain)
            .get(x, top + y)
            .unwrap_or(self.vis_colors[2])
    }
}

fn picture(archive: &Archive, name: &str) -> Option<Canvas> {
    ["bmp", "png"].iter().find_map(|extension| {
        let bytes = archive.get(&format!("{name}.{extension}"))?;
        // The content decides: some files have the wrong extension.
        let mut reader = image::ImageReader::new(std::io::Cursor::new(bytes))
            .with_guessed_format()
            .ok()?;
        let mut limits = image::Limits::default();
        limits.max_image_width = Some(4096);
        limits.max_image_height = Some(4096);
        reader.limits(limits);
        let picture = reader.decode().ok()?.into_rgba8();
        let (width, height) = picture.dimensions();
        Some(Canvas::from_rgba(width, height, &picture))
    })
}
