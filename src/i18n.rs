//! Texts of the interface, in the Fluent files of `locales/`.
//!
//! The program only has English, the source of the translations. These are in
//! <https://github.com/power-llama/i18n>, which checks them against it: `src/translations.rs` downloads
//! them in a folder, each one in a file such as `de.ftl`.
//!
//! The user can have others in another folder, which win over them.

use std::path::{Path, PathBuf};
use std::{fs, io};

use fluent_bundle::{FluentArgs, FluentBundle, FluentResource, FluentValue};
use unic_langid::LanguageIdentifier;

/// The language of the program. It fills in for the others.
const SOURCE: &str = "en";
const TEXTS: &str = include_str!("../locales/en/main.ftl");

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
        bundles.push(bundle(SOURCE, TEXTS));
        Self { bundles }
    }

    /// Code of the language of the texts.
    pub fn code(&self) -> String {
        self.bundles[0].locales[0].to_string()
    }

    pub fn text(&self, key: &str) -> String {
        self.format(key, &[])
    }

    /// A text with its `detail`, as the parts behind the interface tell what happened.
    pub fn explain(&self, (key, detail): &(&str, String)) -> String {
        self.format(key, &[("detail", detail)])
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

/// The locale of the system, written as we do, with its country: `en-US`.
pub fn system() -> Option<String> {
    Some(code_of(&sys_locale::get_locale()?)?.to_string())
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
    code_of(locale).is_none_or(|code| code.language.as_str() == SOURCE)
}

/// Whether the program has the texts of a locale, or downloaded them in this folder. `exact`: only those of
/// this very code will do.
pub fn is_there(locale: &str, exact: bool, downloaded: &Path) -> bool {
    let outside = outside(downloaded);
    if exact {
        let mut codes = outside.iter().map(|(code, _)| code.as_str());
        return locale == SOURCE || codes.any(|code| code == locale);
    }
    let codes = outside.iter().map(|(code, _)| code.as_str());
    // One that cannot be read, such as `C`, has no texts to look for.
    is_source(locale) || closest(locale, codes).is_some()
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
    if language == SOURCE {
        bundles.push(bundle(SOURCE, TEXTS));
    }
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
    let known = [(SOURCE.to_owned(), Some(TEXTS.to_owned()))].into_iter();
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
    languages[1..].sort_by_key(|(_, name)| name.to_lowercase());
    languages
}

/// Prepares the folder of the user, with the texts to translate.
pub fn write_model(folder: &Path) -> io::Result<()> {
    fs::create_dir_all(folder)?;
    let help = "# Copy this file, and name the copy after the code of your language: de.ftl, pt-BR.ftl...\n\
                # Translate what follows each \"=\", then choose the language in the preferences, again after each change.\n\
                # Texts that are missing are in English. This file is written again: do not change it.\n\n";
    fs::write(folder.join(MODEL), format!("{help}{TEXTS}"))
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
                        "sources-", "link-", "modern-", "themes-", "first-",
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
        visit(std::path::Path::new("src"), &keys(TEXTS));
    }

    /// A folder with a file.
    fn folder(name: &str, file: &str, text: &str) -> PathBuf {
        let name = format!("power-llama-{name}-{}", std::process::id());
        let folder = std::env::temp_dir().join(name);
        fs::create_dir_all(&folder).unwrap();
        fs::write(folder.join(file), text).unwrap();
        folder
    }

    #[test]
    fn translates() {
        let text = "display-volume = Volume : { $percent } %\n\
                    preset-full-bass-treble = Basses et aigus à fond\n\
                    info-format-value = { $channels ->\n    [2] stéréo\n   *[other] { $channels } canaux\n}\n";
        let downloaded = folder("french", "fr.ftl", text);
        let folders = [PathBuf::new(), downloaded.clone()];
        let french = I18n::new(Some("fr_CA.UTF-8"), &folders);
        let volume = french.format("display-volume", &[("percent", "50")]);
        assert_eq!(volume, "Volume : 50 %");
        let channels = |n| french.format("info-format-value", &[("channels", n)]);
        assert_eq!(channels("2"), "stéréo");
        assert_eq!(channels("6"), "6 canaux");
        let preset = french.preset("Full Bass & Treble");
        assert_eq!(preset, "Basses et aigus à fond");
        assert_eq!(french.text("menu-play"), "Play");
        assert_eq!(french.text("unknown"), "unknown");
        assert_eq!(french.code(), "fr");
        let _ = fs::remove_dir_all(&downloaded);
    }

    #[test]
    fn only_has_english() {
        let texts = |locale| bundles(locale, &Default::default()).len();
        assert_eq!(texts("en_GB.UTF-8"), 1);
        for other in ["fr-FR", "de-DE", "C"] {
            assert_eq!(texts(other), 0, "{other}");
        }
        let nowhere = Path::new("");
        // French is not in the program: it is downloaded, chosen or not.
        assert!(!is_there("fr", true, nowhere) && !is_there("fr_FR.UTF-8", false, nowhere));
        assert!(is_there("en", true, nowhere) && is_there("en-GB", false, nowhere));
        assert!(is_there("C", false, nowhere));
        assert!(FluentResource::try_new(TEXTS.to_owned()).is_ok());
    }

    #[test]
    fn presets_have_names() {
        let texts = I18n::new(Some(SOURCE), &Default::default());
        for preset in crate::audio::presets::builtin() {
            let name = texts.preset(&preset.name);
            assert!(!name.starts_with("preset-"), "{name}");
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
        assert_eq!(names[1], ("de".to_owned(), "Deutsch".to_owned()));

        fs::remove_file(folders[0].join("de.ftl")).unwrap();
        let there = |locale, exact| is_there(locale, exact, &folders[1]);
        assert!(there("de-CH", false) && there("de", true) && there("en", true));
        assert!(!there("de-CH", true) && !there("ja", false));
        let others = [("de", "Deutsch"), ("ja", "日本語"), ("es", "Español")];
        let others = others.map(|(code, name)| (code.to_owned(), name.to_owned()));
        let codes = languages(&folders, others.into_iter());
        let codes: Vec<_> = codes.iter().map(|(code, _)| code.as_str()).collect();
        assert_eq!(codes, ["en", "de", "es", "ja"]);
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
        let known = [("en", "English"), ("de", "Deutsch")];
        assert_eq!(
            list,
            [&known[..], &[("fr", "fr"), ("pt-BR", "pt-BR")]].concat()
        );

        let play = |code| I18n::new(Some(code), &folders).text("menu-play");
        assert_eq!(play("de"), "Abspielen");
        assert_eq!(play("de_AT.UTF-8"), "Abspielen");
        assert_eq!(play("pt-BR"), "Tocar");
        assert_eq!(play("fr"), "Jouer");
        // What the file does not have.
        let stop = |code| I18n::new(Some(code), &folders).text("menu-stop");
        assert_eq!(stop("de"), "Stop");
        assert_eq!(stop("fr"), "Stop");
        let _ = fs::remove_dir_all(&folder);
    }
}
