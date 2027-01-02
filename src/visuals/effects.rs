//! The effects, which come from plugins.

use std::collections::BTreeMap;
use std::ops::Deref;
use std::sync::Arc;

use serde::Deserialize;

use crate::i18n;
use crate::plugins::package::{Kind, Plugin};

const LIST: &str = "effects.json";
/// For an effect. The oldest versions of OpenGL give 16 places, and two are taken.
const MOST_PICTURES: usize = 4;
/// For a plugin.
const MOST_EFFECTS: usize = 100;
/// Of all the files of its effects, in bytes: several may use the same one.
const LARGEST: usize = 64 << 20;

/// How the picture moves, and what is drawn over it.
#[derive(Debug, Default)]
pub struct Effect {
    /// No other effect has it: the settings keep it.
    pub id: String,
    /// In English.
    pub name: String,
    /// By code of the language.
    pub names: BTreeMap<String, String>,
    pub shader: String,
    /// Names in the shader, and files.
    pub pictures: Vec<(String, Vec<u8>)>,
}

impl Effect {
    /// `code`: that of the language of the interface.
    pub fn name(&self, code: &str) -> &str {
        let codes = self.names.keys().map(String::as_str);
        let name = i18n::closest(code, codes).and_then(|code| self.names.get(code));
        name.unwrap_or(&self.name)
    }
}

/// An effect that is shared. The same one of another version of the plugin is another scene.
#[derive(Debug, Clone)]
pub struct Scene(Arc<Effect>);

impl Scene {
    pub fn new(effect: Effect) -> Self {
        Self(Arc::new(effect))
    }

    /// Different for each scene, as long as one of its copies exists.
    pub fn key(&self) -> usize {
        Arc::as_ptr(&self.0).addr()
    }
}

impl Deref for Scene {
    type Target = Effect;

    fn deref(&self) -> &Effect {
        &self.0
    }
}

impl PartialEq for Scene {
    fn eq(&self, other: &Self) -> bool {
        self.key() == other.key()
    }
}

/// The effects of all the plugins. What cannot be read is left out.
pub fn read(plugins: &[Arc<Plugin>]) -> Vec<Scene> {
    let mut scenes: Vec<Scene> = Vec::new();
    for plugin in plugins {
        if plugin.description.kind != Kind::Visualizations {
            continue;
        }
        for effect in effects(plugin) {
            if !scenes.iter().any(|scene| scene.id == effect.id) {
                scenes.push(Scene::new(effect));
            }
        }
    }
    scenes
}

fn effects(plugin: &Plugin) -> Vec<Effect> {
    #[derive(Deserialize)]
    struct Line {
        id: String,
        name: String,
        #[serde(default)]
        names: BTreeMap<String, String>,
        shader: String,
        #[serde(default)]
        pictures: BTreeMap<String, String>,
    }
    #[derive(Deserialize)]
    struct List {
        effects: Vec<Line>,
    }
    let list = plugin.file(LIST).ok();
    let list = list.and_then(|list| serde_json::from_slice::<List>(&list).ok());
    let lines = list.map(|list| list.effects).unwrap_or_default();
    let mut left = LARGEST;
    let mut file = |name: &str| {
        let content = plugin.file(name).ok()?;
        left = left.checked_sub(content.len())?;
        Some(content)
    };
    let read = |line: Line| {
        let pictures = line.pictures.into_iter().take(MOST_PICTURES);
        let pictures = pictures.map(|(name, path)| Some((name, file(&path)?)));
        let pictures = pictures.collect::<Option<_>>()?;
        Some(Effect {
            id: line.id,
            name: line.name,
            names: line.names,
            shader: String::from_utf8(file(&line.shader)?).ok()?,
            pictures,
        })
    };
    let lines = lines.into_iter().take(MOST_EFFECTS);
    lines.filter_map(read).collect()
}

#[cfg(test)]
mod tests {
    use std::io::{Cursor, Write};

    use serde_json::json;

    use super::*;
    use crate::plugins::Plugins;

    fn plugin(id: &str, kind: &str, effects: serde_json::Value) -> Vec<u8> {
        let description = json!({
            "id": id, "kind": kind, "name": id, "description": "", "version": "1.0.0",
            "interface": 1, "license": "MIT",
        });
        let mut zip = zip::ZipWriter::new(Cursor::new(Vec::new()));
        for (name, text) in [
            ("plugin.json", description.to_string()),
            (LIST, json!({ "effects": effects }).to_string()),
            ("sun.glsl", "float fade() { return 1.0; }".to_owned()),
            ("llama.png", "a picture".to_owned()),
            // Of the kind that has no effects.
            ("pictures.wasm", "(module)".to_owned()),
        ] {
            let options = zip::write::SimpleFileOptions::default();
            zip.start_file(name, options).unwrap();
            zip.write_all(text.as_bytes()).unwrap();
        }
        zip.finish().unwrap().into_inner()
    }

    #[test]
    fn reads_the_effects_of_all_the_plugins() {
        let name = format!("power-llama-effects-{}", std::process::id());
        let folder = std::env::temp_dir().join(name);
        let plugins = Plugins::new(folder.clone(), || ());
        assert!(read(&plugins.installed()).is_empty());
        let sun = json!({ "id": "sun", "name": "Sun", "names": { "fr": "Soleil", "zh-Hans": "太阳" },
                          "shader": "sun.glsl", "pictures": { "llama": "llama.png" } });
        let lost = json!({ "id": "lost", "name": "Lost", "shader": "lost.glsl" });
        let again = json!({ "id": "sun", "name": "Again", "shader": "sun.glsl" });
        let moon = json!({ "id": "moon", "name": "Moon", "shader": "sun.glsl" });
        for bytes in [
            plugin("a", "visualizations", json!([sun, lost])),
            plugin("b", "visualizations", json!([again, moon.clone()])),
            plugin("c", "visualizations", json!("damaged")),
            plugin("d", "pictures", json!([moon])),
        ] {
            plugins.add(&bytes).unwrap();
        }
        assert!(plugins.take_changed() && !plugins.take_changed());
        let scenes = read(&plugins.installed());
        let ids: Vec<_> = scenes.iter().map(|scene| scene.id.as_str()).collect();
        assert_eq!(ids, ["sun", "moon"]);
        assert_eq!(scenes[0].pictures.len(), 1);
        for (code, name) in [
            ("fr-CA", "Soleil"),
            ("zh-CN", "太阳"),
            ("de", "Sun"),
            ("en", "Sun"),
        ] {
            assert_eq!(scenes[0].name(code), name, "{code}");
        }
        let _ = std::fs::remove_dir_all(&folder);
    }
}
