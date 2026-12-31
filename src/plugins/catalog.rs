//! The list of the official plugins, which says what each one does without downloading it.

use std::path::Path;

use serde::Deserialize;
use serde_json::Value;

use super::package::{Description, is_id};

/// A plugin that can be downloaded.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct Entry {
    #[serde(flatten)]
    pub description: Description,
    pub size: u64,
    pub sha256: String,
}

/// `None`: it is not a catalog. An entry that this version cannot read, such as one of a kind that came
/// later, does not hide the others.
pub fn read(bytes: &[u8]) -> Option<Vec<Entry>> {
    #[derive(Deserialize)]
    struct Catalog {
        plugins: Vec<Value>,
    }
    let catalog: Catalog = serde_json::from_slice(bytes).ok()?;
    let entries = catalog.plugins.into_iter();
    let entries = entries.filter_map(|entry| serde_json::from_value::<Entry>(entry).ok());
    Some(entries.filter(|e| is_id(&e.description.id)).collect())
}

/// The plugin that plays a file, from its first bytes, or else from its name.
pub fn which_plays<'a>(entries: &'a [Entry], path: &Path, start: &[u8]) -> Option<&'a Entry> {
    let mut all = entries.iter();
    all.find(|entry| entry.description.recognizes(start))
        .or_else(|| {
            let mut all = entries.iter();
            all.find(|entry| entry.description.has_extension(path))
        })
}
