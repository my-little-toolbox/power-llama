//! Texts of the interface, in the Fluent files of `locales/`.
//!
//! English is the source of all the translations. Those of the other languages than French are in
//! <https://github.com/power-llama/i18n>, which checks them against it.
//!
//! A folder of the user can have others, each one in a file: `de.ftl`. They need no new program, and
//! also replace the texts of the other languages. Another folder has those that the program
//! downloaded: `src/translations.rs`.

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
    /// `folders`: the languages of the user, then those that were downloaded.
    pub fn new(code: Option<&str>, [user, downloaded]: &[PathBuf; 2]) -> Self {
        let system = sys_locale::get_locale();
        let outside = [outside(user), outside(downloaded)];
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

/// Whether a code is written as we do, such as `de`, `pt-BR` or `zh-Hans`.
pub fn is_code(code: &str) -> bool {
    code_of(code).is_some_and(|known| known == code)
}

/// The code that suits a locale best: the same one, the language alone, or another country. Never another
/// script: `zh-Hans` is for `zh-CN`, not for `zh-TW`.
pub fn closest<'a>(locale: &str, codes: impl Iterator<Item = &'a str>) -> Option<&'a str> {
    let likely = |mut code: LanguageIdentifier| {
        code.maximize();
        code
    };
    let wanted = code_of(locale)?;
    let full = likely(wanted.clone());
    let distance = |code: &str| {
        let code = code_of(code)?;
        let other = likely(code.clone());
        if (other.language, other.script) != (full.language, full.script) {
            return None;
        }
        Some(match code {
            code if code == wanted => 0,
            _ if other.region == full.region => 1,
            code if code.region.is_none() => 2,
            _ => 3,
        })
    };
    let known = codes.filter_map(|code| Some((distance(code)?, code)));
    known.min().map(|(_, code)| code)
}

/// Whether the texts of a locale are the English ones, which only change with the program.
pub fn is_source(locale: &str) -> bool {
    code_of(locale).is_none_or(|code| code.language.as_str() == LANGUAGES[0].0)
}

/// Whether the program has the texts of a locale, or downloaded them in this folder. `exact`: only those of
/// this very code will do.
pub fn is_there(locale: &str, exact: bool, downloaded: &Path) -> bool {
    let outside = outside(downloaded);
    if exact {
        let mut codes = outside.iter().map(|(code, _)| code.as_str());
        return LANGUAGES.iter().any(|(code, _)| *code == locale) || codes.any(|c| c == locale);
    }
    let codes = outside.iter().map(|(code, _)| code.as_str());
    // One that cannot be read, such as `C`, has no texts to look for.
    code_of(locale).is_none()
        || closest(locale, codes.chain(LANGUAGES.map(|(code, _)| code))).is_some()
}

/// The texts of a locale: those of the user first, then those that were downloaded. A language does for
/// all its countries.
fn bundles(locale: &str, [user, downloaded]: &[Vec<(String, PathBuf)>; 2]) -> Vec<Bundle> {
    let Some(wanted) = code_of(locale) else {
        return Vec::new();
    };
    let language = wanted.language.to_string();
    let find = |code: &str| user.iter().find(|(known, _)| known == code);
    let mut bundles = Vec::new();
    if let Some((code, path)) = find(&wanted.to_string()).or_else(|| find(&language))
        && let Ok(text) = fs::read_to_string(path)
    {
        bundles.push(bundle(code, &text));
    }
    let codes = downloaded.iter().map(|(code, _)| code.as_str());
    if let Some(code) = closest(locale, codes)
        && let Some((_, path)) = downloaded.iter().find(|(known, _)| known == code)
        && let Ok(text) = fs::read_to_string(path)
    {
        bundles.push(bundle(code, &text));
    }
    let known = LANGUAGES.into_iter().find(|(code, _)| *code == language);
    bundles.extend(known.map(|(code, text)| bundle(code, text)));
    bundles
}

/// Code and file of each language of a folder.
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

/// Code and name, in itself, of each language: those of the program, of the user, and `others`, which can be
/// downloaded.
pub fn languages(
    [user, downloaded]: &[PathBuf; 2],
    others: impl Iterator<Item = (String, String)>,
) -> Vec<(String, String)> {
    let mut languages: Vec<(String, String)> = Vec::new();
    let known = LANGUAGES
        .into_iter()
        .map(|(code, text)| (code.to_owned(), Some(text.to_owned())));
    // Those of the user may have no name.
    let outside = outside(downloaded)
        .into_iter()
        .chain(outside(user))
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
    for (code, name) in others {
        if !languages.iter().any(|(other, _)| *other == code) {
            languages.push((code, name));
        }
    }
    let first = LANGUAGES.len();
    languages[first..].sort_by_key(|(_, name)| name.to_lowercase());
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

    fn nowhere() -> [PathBuf; 2] {
        Default::default()
    }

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
        let french = I18n::new(Some("fr"), &nowhere());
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
        let texts = |locale| bundles(locale, &Default::default()).len();
        assert_eq!(texts("fr_CA.UTF-8"), 1);
        assert_eq!(texts("de-DE"), 0);
        assert_eq!(texts("C"), 0);
    }

    #[test]
    fn presets_have_names() {
        for (code, _) in LANGUAGES {
            let texts = I18n::new(Some(code), &nowhere());
            for preset in crate::audio::presets::builtin() {
                let name = texts.preset(&preset.name);
                assert!(!name.starts_with("preset-"), "{name} in {code}");
            }
        }
    }

    #[test]
    fn finds_the_closest_language() {
        let codes = ["de", "ja", "pt-BR", "zh-Hans"];
        let closest = |locale| closest(locale, codes.into_iter());
        assert_eq!(closest("de_AT.UTF-8"), Some("de"));
        assert_eq!(closest("ja_JP.UTF-8"), Some("ja"));
        assert_eq!(closest("pt-PT"), Some("pt-BR"));
        for simplified in ["zh", "zh_CN.UTF-8", "zh-SG", "zh-Hans-CN", "zh-Hans"] {
            assert_eq!(closest(simplified), Some("zh-Hans"), "{simplified}");
        }
        for other in ["zh_TW.UTF-8", "zh-HK", "zh-MO", "zh-Hant-TW", "it", "C"] {
            assert_eq!(closest(other), None, "{other}");
        }
        let both = ["pt", "pt-BR"].into_iter();
        assert_eq!(super::closest("pt-AO", both.clone()), Some("pt"));
        assert_eq!(super::closest("pt-BR", both), Some("pt-BR"));
        assert!(is_code("zh-Hans") && !is_code("zh_hans") && !is_code("../de"));
    }

    #[test]
    fn texts_of_the_user_win_over_downloaded_ones() {
        let name = format!("power-llama-downloaded-{}", std::process::id());
        let root = std::env::temp_dir().join(name);
        let folders = [root.join("languages"), root.join("translations")];
        for (folder, text) in folders.iter().zip([
            "menu-play = Los\n",
            "language-name = Deutsch\nmenu-play = Abspielen\nmenu-stop = Stopp\n",
        ]) {
            fs::create_dir_all(folder).unwrap();
            fs::write(folder.join("de.ftl"), text).unwrap();
        }
        let german = I18n::new(Some("de-CH"), &folders);
        assert_eq!(german.text("menu-play"), "Los");
        assert_eq!(german.text("menu-stop"), "Stopp");
        assert_eq!(german.text("menu-next"), "Next");

        let names = languages(&folders, std::iter::empty());
        assert_eq!(names[2], ("de".to_owned(), "Deutsch".to_owned()));

        fs::remove_file(folders[0].join("de.ftl")).unwrap();
        let there = |locale, exact| is_there(locale, exact, &folders[1]);
        assert!(there("de-CH", false) && there("de", true) && there("fr", true));
        assert!(!there("de-CH", true) && !there("ja", false));
        let others = [("de", "Deutsch"), ("ja", "日本語"), ("es", "Español")];
        let others = others.map(|(code, name)| (code.to_owned(), name.to_owned()));
        let codes = languages(&folders, others.into_iter());
        let codes: Vec<_> = codes.iter().map(|(code, _)| code.as_str()).collect();
        assert_eq!(codes, ["en", "fr", "de", "es", "ja"]);
        let _ = fs::remove_dir_all(&root);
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
        let folders = [folder.clone(), PathBuf::new()];
        let list = languages(&folders, std::iter::empty());
        let list: Vec<_> = list.iter().map(|(c, n)| (c.as_str(), n.as_str())).collect();
        let known = [("en", "English"), ("fr", "Français")];
        assert_eq!(
            list,
            [&known[..], &[("de", "Deutsch"), ("pt-BR", "pt-BR")]].concat()
        );

        let play = |code| I18n::new(Some(code), &folders).text("menu-play");
        assert_eq!(play("de"), "Abspielen");
        assert_eq!(play("de_AT.UTF-8"), "Abspielen");
        assert_eq!(play("pt-BR"), "Tocar");
        assert_eq!(play("fr"), "Jouer");
        // What the file does not have.
        let stop = |code| I18n::new(Some(code), &folders).text("menu-stop");
        assert_eq!(stop("de"), "Stop");
        assert_eq!(stop("fr"), "Arrêter");
        let _ = fs::remove_dir_all(&folder);
    }
}
