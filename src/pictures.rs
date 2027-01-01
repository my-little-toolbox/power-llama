//! The picture of the splash screen, when a plugin has others. Its code chooses one: the program only says when and
//! where it is, and shows what it is given.

use std::hash::{BuildHasher, Hasher, RandomState};
use std::io::Cursor;
use std::sync::Arc;
use std::time::Duration;

use image::RgbaImage;
use serde::{Deserialize, Serialize};

use crate::i18n;
use crate::plugins::package::{Kind, Plugin};

/// The player waits for it.
const PATIENCE: Duration = Duration::from_millis(500);
/// On a side.
const LARGEST: u32 = 4096;
/// Width and height: that of the splash screen.
const SHAPE: (u32, u32) = (16, 9);

/// What a plugin may want to know to choose.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Moment {
    /// `2026-12-24`, where the user is.
    date: String,
    /// `18:30:00`.
    time: String,
    /// Of the interface, such as `fr`.
    language: String,
    /// Of the system, with its country, such as `en-US`.
    locale: Option<String>,
    /// Such as `Europe/Paris`: it tells the hemisphere.
    zone: Option<String>,
    /// Another number each time: plugins have nothing random.
    chance: u32,
}

impl Moment {
    /// `language`: code of that of the interface.
    pub fn now(language: String) -> Self {
        let now = jiff::ZonedDateTime::now();
        Self {
            date: now.strftime("%Y-%m-%d").to_string(),
            time: now.strftime("%H:%M:%S").to_string(),
            language,
            locale: i18n::system(),
            zone: now.time_zone().iana_name().map(str::to_owned),
            chance: RandomState::new().build_hasher().finish() as u32,
        }
    }
}

/// The picture that the plugins choose. `None`: that of the program, also after any error.
pub fn choose(plugins: &[Arc<Plugin>], moment: &Moment) -> Option<RgbaImage> {
    let mut plugins = plugins.iter();
    plugins.find_map(|plugin| {
        if plugin.description.kind != Kind::Pictures {
            return None;
        }
        let name = ask(plugin, moment).ok()??;
        decode(&plugin.file(&name).ok()?)
    })
}

/// The name of a file of the plugin.
fn ask(plugin: &Plugin, moment: &Moment) -> Result<Option<String>, String> {
    #[derive(Deserialize)]
    struct Answer {
        picture: Option<String>,
    }
    let question = serde_json::to_vec(moment).map_err(|e| e.to_string())?;
    let mut machine = plugin.code()?.start()?;
    let place = machine.give(&question)?;
    let answer = machine.call("power_picture", place, PATIENCE)?;
    let answer: Answer =
        serde_json::from_slice(machine.read(answer)?).map_err(|e| e.to_string())?;
    Ok(answer.picture)
}

fn decode(file: &[u8]) -> Option<RgbaImage> {
    let mut reader = image::ImageReader::new(Cursor::new(file))
        .with_guessed_format()
        .ok()?;
    let mut limits = image::Limits::default();
    limits.max_image_width = Some(LARGEST);
    limits.max_image_height = Some(LARGEST);
    reader.limits(limits);
    let picture = reader.decode().ok()?;
    let has_shape = picture.width() * SHAPE.1 == picture.height() * SHAPE.0;
    has_shape.then(|| picture.into_rgba8())
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;
    use crate::plugins::Plugins;
    use crate::plugins::package::INTERFACE;
    use crate::plugins::tests::{folder, pack};

    fn moment() -> Moment {
        Moment {
            date: "2026-12-24".to_owned(),
            time: "18:30:00".to_owned(),
            language: "fr".to_owned(),
            locale: Some("fr-FR".to_owned()),
            zone: Some("Europe/Paris".to_owned()),
            chance: 7,
        }
    }

    fn picture(width: u32, height: u32) -> Vec<u8> {
        let mut file = Cursor::new(Vec::new());
        let picture = image::RgbImage::new(width, height);
        picture
            .write_to(&mut file, image::ImageFormat::Png)
            .unwrap();
        file.into_inner()
    }

    /// Of a plugin that always gives this answer.
    fn chosen(answer: &str) -> Option<(u32, u32)> {
        let code = format!(
            r#"(module
                (memory (export "memory") 1)
                (data (i32.const 1024) "{}")
                (func (export "power_alloc") (param i32) (result i32) (i32.const 2048))
                (func (export "power_picture") (param i32 i32) (result i64)
                    (i64.or (i64.shl (i64.const 1024) (i64.const 32)) (i64.const {}))))"#,
            answer.replace('"', "\\22"),
            answer.len()
        );
        let description = json!({
            "id": "llamas", "kind": "pictures", "name": "", "description": "",
            "version": "1.0.0", "interface": INTERFACE, "license": "MIT",
        });
        let folder = folder(&format!(
            "pictures-{}",
            crate::update::install::sha256(answer.as_bytes())
        ));
        let plugins = Plugins::new(folder.clone(), || ());
        let file = pack(&[
            ("plugin.json", description.to_string().as_bytes()),
            ("pictures.wasm", code.as_bytes()),
            ("1.png", &picture(32, 18)),
            ("square.png", &picture(18, 18)),
            ("damaged.png", b"llama"),
        ]);
        plugins.add(&file).unwrap();
        let chosen = choose(&plugins.installed(), &moment());
        let _ = std::fs::remove_dir_all(&folder);
        chosen.map(|picture| picture.dimensions())
    }

    #[test]
    fn shows_what_the_plugin_chooses() {
        assert_eq!(chosen(r#"{"picture":"1.png"}"#), Some((32, 18)));
        for answer in [
            r#"{"picture":null}"#,
            r#"{"picture":"missing.png"}"#,
            r#"{"picture":"square.png"}"#,
            r#"{"picture":"damaged.png"}"#,
            r#"{"error":"why"}"#,
            "llama",
        ] {
            assert_eq!(chosen(answer), None, "{answer}");
        }
        assert!(choose(&[], &moment()).is_none());
    }

    /// Plugins that are already installed read it.
    #[test]
    fn says_when_and_where() {
        let expected = json!({
            "date": "2026-12-24", "time": "18:30:00", "language": "fr", "locale": "fr-FR",
            "zone": "Europe/Paris", "chance": 7,
        });
        assert_eq!(serde_json::to_value(moment()).unwrap(), expected);
        let now = Moment::now("fr".to_owned());
        assert_eq!((now.date.len(), now.time.len()), (10, 8));
    }
}
