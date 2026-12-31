//! Texts of the interface, in the Fluent files of `locales/`.
//!
//! English is the source of all the translations. Those of the other languages than French are in
//! <https://github.com/power-llama/i18n>, which checks them against it.
//!
//! A folder of the user can have others, each one in a file: `de.ftl`. They need no new program, and
//! also replace the texts of the languages that are here.

use std::path::{Path, PathBuf};
use std::{fs, io};

use fluent_bundle::{FluentArgs, FluentBundle, FluentResource, FluentValue};
use unic_langid::LanguageIdentifier;

/// The files of a language.
macro_rules! texts {
    ($code:literal) => {
        concat!(
            include_str!(concat!("../locales/", $code, "/main.ftl")),
            "\n",
            include_str!(concat!("../locales/", $code, "/countries.ftl")),
        )
    };
}

/// Code and texts of each language. The first one fills in for the others.
pub const LANGUAGES: [(&str, &str); 2] = [("en", texts!("en")), ("fr", texts!("fr"))];

/// What translators copy, in the folder of the user. It is written again each time, and never read.
const MODEL: &str = "en.ftl";

type Bundle = FluentBundle<FluentResource>;

fn bundle(code: &str, text: &str) -> Bundle {
    let language: LanguageIdentifier = code.parse().unwrap_or_default();
    let mut bundle = FluentBundle::new(vec![language]);
    // No invisible characters around the values: the font of skins lacks them.
    bundle.set_use_isolating(false);
    // The tests check that the files are right. Otherwise, what can be read is kept.
    let resource = FluentResource::try_new(text.to_owned()).unwrap_or_else(|(kept, _)| kept);
    bundle.add_resource_overriding(resource);
    bundle
}

pub struct I18n {
    /// The first one that has a text gives it.
    bundles: Vec<Bundle>,
}

impl I18n {
    /// `code`: chosen by the user. `None`, or unknown: the language of the system.
    /// `folder`: the languages of the user.
    pub fn new(code: Option<&str>, folder: &Path) -> Self {
        let system = sys_locale::get_locale();
        let outside = outside(folder);
        let bundles = [code, system.as_deref()]
            .into_iter()
            .flatten()
            .map(|locale| bundles(locale, &outside))
            .find(|bundles| !bundles.is_empty());
        let mut bundles = bundles.unwrap_or_default();
        bundles.push(bundle(LANGUAGES[0].0, LANGUAGES[0].1));
        Self { bundles }
    }

    /// Code of the language of the texts.
    pub fn code(&self) -> String {
        self.bundles[0].locales[0].to_string()
    }

    pub fn text(&self, key: &str) -> String {
        self.format(key, &[])
    }

    pub fn format(&self, key: &str, values: &[(&str, &str)]) -> String {
        let mut args = FluentArgs::new();
        for (name, value) in values {
            // Only whole numbers matter for plurals.
            let value = match value.parse::<u32>() {
                Ok(number) if number.to_string() == *value => FluentValue::from(number),
                _ => FluentValue::from(*value),
            };
            args.set(*name, value);
        }
        self.bundles
            .iter()
            .find_map(|bundle| {
                let pattern = bundle.get_message(key)?.value()?;
                let text = bundle.format_pattern(pattern, Some(&args), &mut Vec::new());
                Some(text.into_owned())
            })
            .unwrap_or_else(|| key.to_owned())
    }

    /// The name of a preset of the program, such as `Full Bass & Treble`.
    pub fn preset(&self, name: &str) -> String {
        let words = name.split(|c: char| !c.is_alphanumeric());
        let words: Vec<_> = words.filter(|word| !word.is_empty()).collect();
        self.text(&format!("preset-{}", words.join("-").to_lowercase()))
    }
}

/// `pt-BR` for a locale such as `pt_BR.UTF-8`.
fn code_of(locale: &str) -> Option<LanguageIdentifier> {
    locale.split(['.', '@']).next()?.parse().ok()
}

/// The texts of a locale: those of the user first. A language does for all its countries.
fn bundles(locale: &str, outside: &[(String, PathBuf)]) -> Vec<Bundle> {
    let Some(wanted) = code_of(locale) else {
        return Vec::new();
    };
    let language = wanted.language.to_string();
    let find = |code: &str| outside.iter().find(|(known, _)| known == code);
    let mut bundles = Vec::new();
    if let Some((code, path)) = find(&wanted.to_string()).or_else(|| find(&language))
        && let Ok(text) = fs::read_to_string(path)
    {
        bundles.push(bundle(code, &text));
    }
    let known = LANGUAGES.into_iter().find(|(code, _)| *code == language);
    bundles.extend(known.map(|(code, text)| bundle(code, text)));
    bundles
}

/// Code and file of each language of the user.
fn outside(folder: &Path) -> Vec<(String, PathBuf)> {
    let files = fs::read_dir(folder).into_iter().flatten().flatten();
    let mut languages: Vec<_> = files
        .map(|file| file.path())
        .filter(|path| path.extension().is_some_and(|e| e == "ftl") && !path.ends_with(MODEL))
        .filter_map(|path| Some((code_of(path.file_stem()?.to_str()?)?.to_string(), path)))
        .collect();
    languages.sort();
    languages
}

/// Code and name, in itself, of each language.
pub fn languages(folder: &Path) -> Vec<(String, String)> {
    let mut languages: Vec<(String, String)> = Vec::new();
    let known = LANGUAGES
        .into_iter()
        .map(|(code, text)| (code.to_owned(), Some(text.to_owned())));
    let outside = outside(folder)
        .into_iter()
        .map(|(code, path)| (code, fs::read_to_string(path).ok()));
    for (code, text) in known.chain(outside) {
        if languages.iter().any(|(other, _)| *other == code) {
            continue;
        }
        let bundle = text.map(|text| bundle(&code, &text));
        let name = bundle.and_then(|bundle| {
            let name = bundle.get_message("language-name")?.value()?;
            let name = bundle.format_pattern(name, None, &mut Vec::new());
            Some(name.into_owned())
        });
        languages.push((code.clone(), name.unwrap_or(code)));
    }
    languages
}

/// Prepares the folder of the user, with the texts to translate.
pub fn write_model(folder: &Path) -> io::Result<()> {
    fs::create_dir_all(folder)?;
    let help = "# Copy this file, and name the copy after the code of your language: de.ftl, pt-BR.ftl...\n\
                # Translate what follows each \"=\", then choose the language in the preferences, again after each change.\n\
                # Texts that are missing are in English. This file is written again: do not change it.\n\n";
    fs::write(folder.join(MODEL), format!("{help}{}", LANGUAGES[0].1))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::{BTreeMap, BTreeSet};

    /// Keys of a file, with the variables of each text.
    fn keys(text: &str) -> BTreeMap<String, BTreeSet<String>> {
        assert!(FluentResource::try_new(text.to_owned()).is_ok());
        let mut keys = BTreeMap::new();
        let mut key = String::new();
        for line in text.lines().filter(|line| !line.starts_with('#')) {
            if let Some((name, _)) = line.split_once(" = ")
                && !line.starts_with(' ')
            {
                key = name.to_owned();
            }
            let variables: &mut BTreeSet<String> = keys.entry(key.clone()).or_default();
            for part in line.split('$').skip(1) {
                variables.insert(part.chars().take_while(|c| c.is_alphanumeric()).collect());
            }
        }
        keys
    }

    #[test]
    fn languages_have_the_same_texts() {
        let reference = keys(LANGUAGES[0].1);
        for (code, text) in LANGUAGES {
            assert_eq!(keys(text), reference, "{code}");
        }
    }

    #[test]
    fn the_code_only_uses_known_keys() {
        fn visit(folder: &std::path::Path, known: &BTreeMap<String, BTreeSet<String>>) {
            for entry in std::fs::read_dir(folder).unwrap() {
                let path = entry.unwrap().path();
                if path.is_dir() {
                    visit(&path, known);
                    continue;
                }
                let code = std::fs::read_to_string(&path).unwrap();
                for word in code.split('"') {
                    let prefixes = [
                        "menu-", "display-", "dialog-", "info-", "update-", "error-", "prefs-",
                    ];
                    let is_key = prefixes.iter().any(|p| word.starts_with(p) && word != *p);
                    // Programs of the desktop, not texts.
                    let is_key = is_key && !word.ends_with("-database");
                    if is_key && word.chars().all(|c| c.is_ascii_lowercase() || c == '-') {
                        assert!(known.contains_key(word), "{word} in {}", path.display());
                    }
                }
            }
        }
        visit(std::path::Path::new("src"), &keys(LANGUAGES[0].1));
    }

    #[test]
    fn translates() {
        let french = I18n::new(Some("fr"), Path::new(""));
        assert_eq!(
            french.format("display-volume", &[("percent", "50")]),
            "Volume : 50 %"
        );
        let channels = |n| {
            let values = [("kbps", "320"), ("hertz", "44100"), ("channels", n)];
            french.format("info-format-value", &values)
        };
        assert!(channels("2").ends_with("stéréo"));
        assert!(channels("6").ends_with("6 canaux"));
        assert_eq!(french.text("unknown"), "unknown");
        assert_eq!(french.code(), "fr");
        assert_eq!(
            french.preset("Full Bass & Treble"),
            "Basses et aigus à fond"
        );
        let texts = |locale| bundles(locale, &[]).len();
        assert_eq!(texts("fr_CA.UTF-8"), 1);
        assert_eq!(texts("de-DE"), 0);
        assert_eq!(texts("C"), 0);
    }

    #[test]
    fn presets_have_names() {
        for (code, _) in LANGUAGES {
            let texts = I18n::new(Some(code), Path::new(""));
            for preset in crate::audio::presets::builtin() {
                let name = texts.preset(&preset.name);
                assert!(!name.starts_with("preset-"), "{name} in {code}");
            }
        }
    }

    #[test]
    fn the_user_adds_languages() {
        let folder = std::env::temp_dir().join(format!("power-llama-texts-{}", std::process::id()));
        write_model(&folder).unwrap();
        let write = |name: &str, text: &str| fs::write(folder.join(name), text).unwrap();
        write("de.ftl", "language-name = Deutsch\nmenu-play = Abspielen\n");
        write("pt-BR.ftl", "menu-play = Tocar\nnot a text\n");
        write("fr.ftl", "menu-play = Jouer\n");
        write("what is this.ftl", "menu-play = No\n");
        let list = languages(&folder);
        let list: Vec<_> = list.iter().map(|(c, n)| (c.as_str(), n.as_str())).collect();
        let known = [("en", "English"), ("fr", "Français")];
        assert_eq!(
            list,
            [&known[..], &[("de", "Deutsch"), ("pt-BR", "pt-BR")]].concat()
        );

        let play = |code| I18n::new(Some(code), &folder).text("menu-play");
        assert_eq!(play("de"), "Abspielen");
        assert_eq!(play("de_AT.UTF-8"), "Abspielen");
        assert_eq!(play("pt-BR"), "Tocar");
        assert_eq!(play("fr"), "Jouer");
        // What the file does not have.
        let stop = |code| I18n::new(Some(code), &folder).text("menu-stop");
        assert_eq!(stop("de"), "Stop");
        assert_eq!(stop("fr"), "Arrêter");
        let _ = fs::remove_dir_all(&folder);
    }
}
