//! The font of the titles of the playlist: that of the skin, looked for in the system.

use std::sync::Arc;
use std::sync::mpsc::{Receiver, Sender, channel};

use eframe::egui::{Context, FontData, FontDefinitions, FontFamily};
use fontique::{
    Collection, CollectionOptions, QueryFamily, QueryStatus, SourceCache, SourceCacheOptions,
};

/// Classic skins are made for the first one. The others have the same widths, or nearly.
const FALLBACKS: [&str; 5] = [
    "Arial",
    "Liberation Sans",
    "Arimo",
    "Helvetica",
    "Nimbus Sans",
];
const NAME: &str = "playlist";

/// Listing the fonts of the system takes a while: a thread does it.
pub struct Fonts {
    wanted: Sender<Option<String>>,
    found: Receiver<Option<FontData>>,
}

impl Fonts {
    pub fn new(wake: impl Fn() + Send + 'static) -> Self {
        let (wanted, requests) = channel::<Option<String>>();
        let (sender, found) = channel();
        std::thread::spawn(move || {
            let mut fonts = None;
            while let Ok(mut name) = requests.recv() {
                // Only the last one matters when skins change fast.
                while let Ok(newer) = requests.try_recv() {
                    name = newer;
                }
                let (collection, cache) = fonts.get_or_insert_with(|| {
                    let options = CollectionOptions {
                        shared: false,
                        system_fonts: true,
                    };
                    let cache = SourceCache::new(SourceCacheOptions::default());
                    (Collection::new(options), cache)
                });
                let names = name.as_deref().into_iter().chain(FALLBACKS);
                if sender.send(find(collection, cache, names)).is_err() {
                    return;
                }
                wake();
            }
        });
        Self { wanted, found }
    }

    pub fn request(&self, name: Option<String>) {
        _ = self.wanted.send(name);
    }

    /// Takes the fonts that were found.
    pub fn update(&self, ctx: &Context) {
        let Some(font) = self.found.try_iter().last() else {
            return;
        };
        let mut definitions = FontDefinitions::default();
        if let Some(font) = font {
            definitions
                .font_data
                .insert(NAME.to_owned(), Arc::new(font));
            // The others have the characters that it lacks.
            let mut family = definitions.families[&FontFamily::Proportional].clone();
            family.insert(0, NAME.to_owned());
            definitions.families.insert(playlist_family(), family);
        }
        ctx.set_fonts(definitions);
    }
}

fn playlist_family() -> FontFamily {
    FontFamily::Name(NAME.into())
}

/// Until the font is found, that of the rest of the interface.
pub fn family(ctx: &Context) -> FontFamily {
    let family = playlist_family();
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
