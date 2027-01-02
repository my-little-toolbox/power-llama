//! The font of the titles of the playlist, which is that of the skin, and those of the theme of the modern view.

use std::sync::Arc;
use std::sync::mpsc::{Receiver, Sender, channel};

use eframe::egui::{Color32, Context, FontData, FontDefinitions, FontFamily, FontId, FontTweak};
use eframe::epaint::text::{TextOptions, VariationCoords};
use fontique::{
    Collection, CollectionOptions, QueryFamily, QueryStatus, SourceCache, SourceCacheOptions,
};

use crate::audio::replay::guard;
use crate::theme::package::Font;

/// Classic skins are made for the first one. The others have the same widths, or nearly.
const FALLBACKS: [&str; 5] = [
    "Arial",
    "Liberation Sans",
    "Arimo",
    "Helvetica",
    "Nimbus Sans",
];

/// Names of the families: of the titles of the playlist, then of the texts and the titles of the modern view.
pub const PLAYLIST: &str = "playlist";
pub const TEXT: &str = "theme text";
pub const TITLE: &str = "theme title";

/// `None`: that of the program.
#[derive(Clone, Default, PartialEq)]
struct Wanted {
    playlist: Option<String>,
    text: Option<Font>,
    title: Option<Font>,
}

/// By name of family.
type Found = Vec<(&'static str, FontData)>;

/// Listing the fonts of the system takes a while: a thread does it.
pub struct Fonts {
    now: Wanted,
    wanted: Sender<Wanted>,
    found: Receiver<Found>,
}

/// The fonts of the system.
struct Known(Option<(Collection, SourceCache)>);

impl Known {
    fn find<'a>(&mut self, names: impl Iterator<Item = &'a str>) -> Option<FontData> {
        let (collection, cache) = self.0.get_or_insert_with(|| {
            let options = CollectionOptions {
                shared: false,
                system_fonts: true,
            };
            let cache = SourceCache::new(SourceCacheOptions::default());
            (Collection::new(options), cache)
        });
        find(collection, cache, names)
    }

    fn get(&mut self, font: &Font) -> Option<FontData> {
        match font {
            Font::Named(name) => self.find(std::iter::once(name.as_str())),
            Font::File(bytes) => {
                let font = FontData::from_owned(bytes.to_vec());
                is_right(&font).then_some(font)
            }
        }
    }
}

/// egui stops the program when it cannot read a font. That of a theme comes from a stranger: it is tried apart.
fn is_right(font: &FontData) -> bool {
    let definitions = with(vec![(TEXT, font.clone())]);
    guard(move || {
        let mut fonts = eframe::epaint::text::Fonts::new(TextOptions::default(), definitions);
        let font = FontId::new(14.0, FontFamily::Name(TEXT.into()));
        let text = "Llamelody 0:12 \u{e9}".to_owned();
        let mut fonts = fonts.with_pixels_per_point(1.0);
        fonts.layout_no_wrap(text, font, Color32::WHITE).size().x > 0.0
    })
    .unwrap_or(false)
}

/// The fonts of the modern view, for a theme that gives none. A single file has all the weights.
fn own() -> [(&'static str, FontData); 2] {
    let text = include_bytes!("../../assets/fonts/Figtree.ttf");
    let title = include_bytes!("../../assets/fonts/BricolageGrotesque.ttf");
    let font = |bytes: &'static [u8], coords| {
        FontData::from_static(bytes).tweak(FontTweak {
            coords,
            ..Default::default()
        })
    };
    // `opsz`: drawn for titles of about this size.
    let bold = VariationCoords::new([(b"wght", 700.0), (b"opsz", 24.0)]);
    [
        (TEXT, font(text, VariationCoords::new([(b"wght", 500.0)]))),
        (TITLE, font(title, bold)),
    ]
}

/// Before anything of the modern view is drawn.
pub fn prepare(ctx: &Context) {
    ctx.set_fonts(with(Found::new()));
}

/// The fonts of the program, and these. Theirs have the characters that these lack.
fn with(mut found: Found) -> FontDefinitions {
    let mut definitions = FontDefinitions::default();
    for (name, font) in own() {
        if found.iter().all(|(other, _)| *other != name) {
            found.push((name, font));
        }
    }
    for (name, font) in found {
        definitions
            .font_data
            .insert(name.to_owned(), Arc::new(font));
        let mut family = definitions.families[&FontFamily::Proportional].clone();
        family.insert(0, name.to_owned());
        definitions
            .families
            .insert(FontFamily::Name(name.into()), family);
    }
    definitions
}

impl Fonts {
    pub fn new(wake: impl Fn() + Send + 'static) -> Self {
        let (wanted, requests) = channel::<Wanted>();
        let (sender, found) = channel();
        std::thread::spawn(move || {
            let mut fonts = Known(None);
            while let Ok(mut wanted) = requests.recv() {
                // Only the last one matters when skins change fast.
                while let Ok(newer) = requests.try_recv() {
                    wanted = newer;
                }
                let names = wanted.playlist.as_deref().into_iter().chain(FALLBACKS);
                let mut found = Found::new();
                found.extend(fonts.find(names).map(|font| (PLAYLIST, font)));
                for (family, font) in [(TEXT, wanted.text), (TITLE, wanted.title)] {
                    let font = font.and_then(|font| fonts.get(&font));
                    found.extend(font.map(|font| (family, font)));
                }
                if sender.send(found).is_err() {
                    return;
                }
                wake();
            }
        });
        Self {
            now: Wanted::default(),
            wanted,
            found,
        }
    }

    /// That of the skin.
    pub fn request(&mut self, name: Option<String>) {
        self.now.playlist = name;
        _ = self.wanted.send(self.now.clone());
    }

    /// Those of the theme. Its titles have the font of its texts when it gives no other.
    pub fn request_theme(&mut self, text: Option<Font>, title: Option<Font>) {
        let title = title.or_else(|| text.clone());
        if (&self.now.text, &self.now.title) != (&text, &title) {
            (self.now.text, self.now.title) = (text, title);
            _ = self.wanted.send(self.now.clone());
        }
    }

    /// Takes the fonts that were found.
    pub fn update(&self, ctx: &Context) {
        if let Some(found) = self.found.try_iter().last() {
            ctx.set_fonts(with(found));
        }
    }
}

/// Until the font is found, and when there is none, that of the rest of the interface.
pub fn family(ctx: &Context, name: &'static str) -> FontFamily {
    let family = FontFamily::Name(name.into());
    if ctx.fonts(|fonts| fonts.definitions().families.contains_key(&family)) {
        family
    } else {
        FontFamily::Proportional
    }
}

fn find<'a>(
    collection: &mut Collection,
    cache: &mut SourceCache,
    names: impl Iterator<Item = &'a str>,
) -> Option<FontData> {
    let mut query = collection.query(cache);
    query.set_families(names.map(QueryFamily::Named));
    let mut found = None;
    query.matches_with(|font| {
        found = Some(font.clone());
        QueryStatus::Stop
    });
    let font = found?;
    let (blob, _) = font.blob.into_raw_parts();
    Some(FontData::from_blob(blob, font.index))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_damaged_font_is_refused() {
        let definitions = FontDefinitions::default();
        let good = definitions.font_data.values().next().unwrap();
        assert!(is_right(good));
        for bytes in [b"llama".to_vec(), Vec::new()] {
            assert!(!is_right(&FontData::from_owned(bytes)));
        }
    }

    #[test]
    fn the_font_of_a_theme_comes_before_ours() {
        let bytes = |font: &FontData| (*font.font).as_ref().to_vec();
        let first = |fonts: &FontDefinitions, name: &'static str| {
            let family = &fonts.families[&FontFamily::Name(name.into())];
            // What it lacks comes from the others.
            assert!(family.len() > 1);
            bytes(&fonts.font_data[&family[0]])
        };
        let [(_, text), (_, title)] = own();
        let ours = with(Found::new());
        assert!(first(&ours, TEXT) == bytes(&text) && first(&ours, TITLE) == bytes(&title));

        let given = with(vec![(TITLE, text.clone())]);
        assert!(first(&given, TITLE) == bytes(&text));
        assert!(own().iter().all(|(_, font)| is_right(font)));
    }
}
