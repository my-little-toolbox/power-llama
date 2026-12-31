//! Languages of <https://github.com/power-llama/i18n>, downloaded when the user needs one.
//!
//! They are kept in a folder of the program, apart from the files of the user. A file is only written
//! once it is complete and checked: an error leaves what was there.

use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::Duration;
use std::{fs, io};

use serde::Deserialize;

use crate::i18n;
use crate::update::Error;
use crate::update::install::sha256;
use crate::update::release::get;

const SOURCE: &str = "https://raw.githubusercontent.com/power-llama/i18n/main";
/// The list, there and in the folder of the program.
const LIST: &str = "languages.json";
/// In bytes. A language has about 20,000 of them.
const LARGEST: u64 = 1 << 20;
const PATIENCE: Duration = Duration::from_secs(30);

/// A language of the list.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct Language {
    pub code: String,
    /// In itself: `Deutsch`.
    pub name: String,
    size: u64,
    sha256: String,
}

#[derive(Deserialize)]
struct List {
    languages: Vec<Language>,
}

#[derive(Default)]
struct Shared {
    languages: Vec<Language>,
    /// The list was received since the program started.
    fresh: bool,
    /// Number of the last request: the result of an older one is not shown.
    last: u32,
    working: bool,
    /// The user asked for the last request: its result is told.
    asked: bool,
    /// Of the last request: whether it changed the texts.
    result: Option<Result<bool, Error>>,
    /// A new file is there.
    arrived: bool,
}

pub struct Translations {
    folder: PathBuf,
    shared: Arc<Mutex<Shared>>,
    wake: Arc<dyn Fn() + Send + Sync>,
}

impl Translations {
    /// `wake` is called after each change, from another thread.
    pub fn new(folder: PathBuf, wake: impl Fn() + Send + Sync + 'static) -> Self {
        let list = fs::read(folder.join(LIST)).ok();
        let shared = Shared {
            languages: list.and_then(|list| read(&list).ok()).unwrap_or_default(),
            ..Shared::default()
        };
        Self {
            folder,
            shared: Arc::new(Mutex::new(shared)),
            wake: Arc::new(wake),
        }
    }

    /// The languages that can be downloaded, as far as we know.
    pub fn languages(&self) -> Vec<Language> {
        self.shared.lock().unwrap().languages.clone()
    }

    pub fn is_working(&self) -> bool {
        self.shared.lock().unwrap().working
    }

    /// What to tell about the last request: key of the text, and its detail.
    pub fn message(&self) -> Option<(&'static str, String)> {
        let shared = self.shared.lock().unwrap();
        let key = match &shared.result {
            Some(Err(error)) => return Some(error.message()),
            _ if !shared.asked => return None,
            None => "update-checking",
            Some(Ok(true)) => "prefs-translations-new",
            Some(Ok(false)) => "prefs-translations-current",
        };
        Some((key, String::new()))
    }

    /// Whether a language arrived since the last call.
    pub fn take_arrived(&self) -> bool {
        std::mem::take(&mut self.shared.lock().unwrap().arrived)
    }

    /// Downloads the list, once.
    pub fn list(&self) {
        let shared = self.shared.lock().unwrap();
        if !shared.fresh && !shared.working {
            drop(shared);
            self.run(None, false, false);
        }
    }

    /// Downloads the language of the user, unless it is there. `code`: chosen by the user. `None`: that
    /// of the system. `update`: also takes a newer file.
    pub fn need(&self, code: Option<&str>, update: bool) {
        let is_needed = |locale: &String| {
            let is_there = i18n::is_there(locale, code.is_some(), &self.folder);
            !is_there || (update && !i18n::is_source(locale))
        };
        match locale(code).filter(is_needed) {
            Some(locale) => self.run(Some(locale), update, false),
            None => {
                // An older request may go on: it does not matter any more.
                let mut shared = self.shared.lock().unwrap();
                shared.last += 1;
                shared.working = false;
                shared.asked = false;
                shared.result = None;
            }
        }
    }

    /// Downloads what is new for the language of the user, who asks for it.
    pub fn check(&self, code: Option<&str>) {
        self.run(locale(code), true, true);
    }

    fn run(&self, locale: Option<String>, update: bool, asked: bool) {
        let number = {
            let mut shared = self.shared.lock().unwrap();
            shared.last += 1;
            shared.working = true;
            shared.asked = asked;
            shared.result = None;
            shared.last
        };
        let (shared, wake) = (self.shared.clone(), self.wake.clone());
        let folder = self.folder.clone();
        std::thread::spawn(move || {
            let result = download(&folder, locale.as_deref(), update, &shared);
            let mut shared = shared.lock().unwrap();
            shared.arrived |= result == Ok(true);
            if shared.last == number {
                shared.working = false;
                shared.result = Some(result);
            }
            drop(shared);
            wake();
        });
    }
}

fn locale(code: Option<&str>) -> Option<String> {
    code.map(str::to_owned).or_else(sys_locale::get_locale)
}

/// Whether a language was written. One that nobody translated is not an error. `update`: replaces a file
/// that is not the one of the list.
fn download(
    folder: &Path,
    locale: Option<&str>,
    update: bool,
    shared: &Mutex<Shared>,
) -> Result<bool, Error> {
    let list = receive(LIST)?;
    let languages = read(&list)?;
    {
        let mut shared = shared.lock().unwrap();
        shared.languages.clone_from(&languages);
        shared.fresh = true;
    }
    write(folder, LIST, &list)?;
    let codes = languages.iter().map(|language| language.code.as_str());
    let Some(code) = locale.and_then(|locale| i18n::closest(locale, codes)) else {
        return Ok(false);
    };
    let language = languages.iter().find(|language| language.code == code);
    let language = language.expect("a language of the list");
    if !is_wanted(folder, language, update) {
        return Ok(false);
    }
    let text = receive(&format!("locales/{code}.ftl"))?;
    check(language, &text)?;
    write(folder, &format!("{code}.ftl"), &text)?;
    Ok(true)
}

fn is_wanted(folder: &Path, language: &Language, update: bool) -> bool {
    let file = fs::read(folder.join(format!("{}.ftl", language.code)));
    file.map_or(true, |text| update && check(language, &text).is_err())
}

fn receive(name: &str) -> Result<Vec<u8>, Error> {
    let mut response = get(&format!("{SOURCE}/{name}"), "*/*", PATIENCE)?;
    match response.status().as_u16() {
        200 => {}
        code => return Err(Error::Status(code)),
    }
    let body = response.body_mut().with_config().limit(LARGEST);
    body.read_to_vec()
        .map_err(|e| Error::Network(e.to_string()))
}

/// The languages of a list. Codes become names of files: only those written as we do are taken.
fn read(list: &[u8]) -> Result<Vec<Language>, Error> {
    let list: List = serde_json::from_slice(list).map_err(|_| Error::Answer)?;
    let mut languages = list.languages;
    languages.retain(|language| i18n::is_code(&language.code));
    Ok(languages)
}

fn check(language: &Language, text: &[u8]) -> Result<(), Error> {
    let is_right = text.len() as u64 == language.size
        && sha256(text) == language.sha256
        && std::str::from_utf8(text).is_ok();
    is_right.then_some(()).ok_or(Error::Damaged)
}

fn write(folder: &Path, name: &str, bytes: &[u8]) -> Result<(), Error> {
    let path = folder.join(name);
    // Two downloads may write at the same time.
    let part = folder.join(format!("{name}.{:?}.part", std::thread::current().id()));
    let result: io::Result<()> = (|| {
        fs::create_dir_all(folder)?;
        fs::write(&part, bytes)?;
        fs::rename(&part, &path)
    })();
    result.map_err(|e| {
        let _ = fs::remove_file(&part);
        Error::Write(format!("{} ({e})", path.display()))
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_the_list() {
        let list = br#"{ "languages": [
            { "code": "de", "name": "Deutsch", "file": "locales/de.ftl", "version": 3, "size": 2, "sha256": "ab" },
            { "code": "../de", "name": "Not a code", "size": 2, "sha256": "ab" }
        ] }"#;
        let languages = read(list).unwrap();
        assert_eq!(languages.len(), 1);
        assert_eq!(languages[0].name, "Deutsch");
        assert_eq!(read(b"404: Not Found"), Err(Error::Answer));
    }

    #[test]
    fn refuses_damaged_files() {
        let text = b"menu-play = Abspielen\n";
        let language = Language {
            code: "de".to_owned(),
            name: "Deutsch".to_owned(),
            size: text.len() as u64,
            sha256: sha256(text),
        };
        assert_eq!(check(&language, text), Ok(()));
        assert_eq!(check(&language, &text[1..]), Err(Error::Damaged));
        assert_eq!(
            check(&language, b"menu-play = Abspielem\n"),
            Err(Error::Damaged)
        );
    }

    #[test]
    fn keeps_the_list_and_replaces_files() {
        let name = format!("power-llama-translations-{}", std::process::id());
        let folder = std::env::temp_dir().join(name);
        write(&folder, "de.ftl", b"old").unwrap();
        write(&folder, "de.ftl", b"new").unwrap();
        assert_eq!(fs::read(folder.join("de.ftl")).unwrap(), b"new");
        let list = br#"{"languages":[{"code":"de","name":"Deutsch","size":2,"sha256":"ab"}]}"#;
        write(&folder, LIST, list).unwrap();
        assert_eq!(fs::read_dir(&folder).unwrap().count(), 2);
        let translations = Translations::new(folder.clone(), || ());
        assert_eq!(translations.languages()[0].code, "de");
        // Nothing to download.
        for there in ["de", "en", "fr"] {
            translations.need(Some(there), false);
            assert!(!translations.is_working(), "{there}");
        }
        // English is the source.
        translations.need(Some("en-GB"), true);
        translations.need(Some("en"), true);
        assert!(!translations.is_working());
        assert_eq!(translations.message(), None);
        let _ = fs::remove_dir_all(&folder);
    }

    #[test]
    fn replaces_what_changed() {
        let name = format!("power-llama-newer-{}", std::process::id());
        let folder = std::env::temp_dir().join(name);
        let language = Language {
            code: "de".to_owned(),
            name: "Deutsch".to_owned(),
            size: 3,
            sha256: sha256(b"new"),
        };
        let wanted = |update| is_wanted(&folder, &language, update);
        assert!(wanted(false) && wanted(true));
        write(&folder, "de.ftl", b"old").unwrap();
        assert!(!wanted(false) && wanted(true));
        write(&folder, "de.ftl", b"new").unwrap();
        assert!(!wanted(false) && !wanted(true));
        let _ = fs::remove_dir_all(&folder);
    }
}
