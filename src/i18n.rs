//! Texts of the interface, in the Fluent files of `locales/`.
//!
//! To add a language: copy `locales/en` to a folder named after its code, translate it, and add
//! it to `LANGUAGES`. The tests tell what is missing.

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

type Bundle = FluentBundle<FluentResource>;

fn bundle(code: &str, text: &str) -> Bundle {
    let language: LanguageIdentifier = code.parse().expect("a language code");
    let mut bundle = FluentBundle::new(vec![language]);
    // No invisible characters around the values: the font of skins lacks them.
    bundle.set_use_isolating(false);
    // The tests check that the files are right. Otherwise, what can be read is kept.
    let resource = FluentResource::try_new(text.to_owned()).unwrap_or_else(|(kept, _)| kept);
    bundle.add_resource_overriding(resource);
    bundle
}

pub struct I18n {
    chosen: Bundle,
    fallback: Bundle,
}

impl I18n {
    /// `code`: chosen by the user. `None`, or unknown: the language of the system.
    pub fn new(code: Option<&str>) -> Self {
        let system = sys_locale::get_locale();
        let (code, text) = code
            .and_then(find)
            .or_else(|| find(system.as_deref()?))
            .unwrap_or(LANGUAGES[0]);
        Self {
            chosen: bundle(code, text),
            fallback: bundle(LANGUAGES[0].0, LANGUAGES[0].1),
        }
    }

    /// Code of the language of the texts.
    pub fn code(&self) -> String {
        self.chosen.locales[0].to_string()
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
        [&self.chosen, &self.fallback]
            .into_iter()
            .find_map(|bundle| {
                let pattern = bundle.get_message(key)?.value()?;
                let text = bundle.format_pattern(pattern, Some(&args), &mut Vec::new());
                Some(text.into_owned())
            })
            .unwrap_or_else(|| key.to_owned())
    }
}

/// The language of a locale such as `fr-CA` or `fr_FR.UTF-8`.
fn find(locale: &str) -> Option<(&'static str, &'static str)> {
    let code = locale.split(['-', '_', '.']).next()?.to_lowercase();
    LANGUAGES.into_iter().find(|(known, _)| *known == code)
}

/// Code and name, in itself, of each language.
pub fn languages() -> Vec<(&'static str, String)> {
    let name = |(code, text)| (code, bundle_text(&bundle(code, text), "language-name"));
    LANGUAGES.into_iter().map(name).collect()
}

fn bundle_text(bundle: &Bundle, key: &str) -> String {
    let pattern = bundle.get_message(key).and_then(|message| message.value());
    pattern.map_or(key.to_owned(), |pattern| {
        let text = bundle.format_pattern(pattern, None, &mut Vec::new());
        text.into_owned()
    })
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
                    let prefixes = ["menu-", "display-", "dialog-", "info-", "update-", "error-"];
                    let is_key = prefixes.iter().any(|p| word.starts_with(p) && word != *p);
                    // A program of the desktop, not a text.
                    let is_key = is_key && word != "update-desktop-database";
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
        let french = I18n::new(Some("fr"));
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
        assert_eq!(find("fr_CA.UTF-8").unwrap().0, "fr");
        assert!(find("de-DE").is_none());
    }
}
