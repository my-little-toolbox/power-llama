//! `power-llama://install?url=ADDRESS`: a page of a website gives a skin or a plugin to the player.
//!
//! Any page can open such an address. What comes from Power Llama is installed at once. For the rest, the user
//! is asked first, and nothing is downloaded before.

use std::ffi::{OsStr, OsString};
use std::io::Cursor;
use std::path::Path;
use std::sync::mpsc::{Receiver, channel};

use url::Url;
use zip::ZipArchive;

use crate::plugins::package;
use crate::skin::Skin;
use crate::update::{self, files};

/// Also in the launcher of Linux, in the registry of Windows, and in the application for macOS.
pub const SCHEME: &str = "power-llama";
/// In bytes: as for the plugins and the skins that are opened from a file.
const LARGEST: u64 = package::LARGEST;
/// Of the name of a skin, in characters.
const LONGEST_NAME: usize = 80;
const LONGEST: usize = 4096;

/// Ours: any repository of the organization, but only what is merged or published. GitHub also shows under
/// `github.com/power-llama/`, by the number of a commit or of a pull request, what anyone pushed to a fork.
const OURS: [(&str, &[&str], &[&str]); 3] = [
    (
        "github.com",
        &["power-llama"],
        &["raw", "refs", "heads", "main"],
    ),
    ("github.com", &["power-llama"], &["releases", "download"]),
    (
        "raw.githubusercontent.com",
        &["power-llama"],
        &["refs", "heads", "main"],
    ),
];

/// What to install.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Target(Url);

pub fn is_link(text: &OsStr) -> bool {
    let start = text.as_encoded_bytes().get(..SCHEME.len() + 1);
    start.is_some_and(|start| {
        let (scheme, colon) = start.split_at(SCHEME.len());
        scheme.eq_ignore_ascii_case(SCHEME.as_bytes()) && colon == b":"
    })
}

/// What a desktop gives to open: a link, an address, or a file, which may also come as an address.
pub fn opened(argument: OsString) -> OsString {
    let is_file = |text: &&str| {
        let start = text.get(..5);
        start.is_some_and(|start| start.eq_ignore_ascii_case("file:"))
    };
    let path = argument.to_str().filter(is_file).and_then(|text| {
        let mut address = Url::parse(text).ok()?;
        // Some desktops write the name of the computer there.
        if cfg!(unix) {
            address.set_host(Some("localhost")).ok()?;
        }
        address.to_file_path().ok()
    });
    path.map_or(argument, |path| path.into_os_string())
}

impl Target {
    /// `None`: not a link that this version knows, or not an address in `https`.
    pub fn read(link: &str) -> Option<Self> {
        if link.len() > LONGEST {
            return None;
        }
        let link = Url::parse(link).ok()?;
        // Windows adds a slash after the name.
        let has_more = !matches!(link.path(), "" | "/");
        if link.scheme() != SCHEME || link.host_str() != Some("install") || has_more {
            return None;
        }
        let mut addresses = link.query_pairs().filter(|(name, _)| name == "url");
        let (_, address) = addresses.next()?;
        if addresses.next().is_some() {
            return None;
        }
        let address = Url::parse(&address).ok()?;
        let is_plain = address.username().is_empty() && address.password().is_none();
        let is_right = address.scheme() == "https" && address.host_str().is_some() && is_plain;
        is_right.then_some(Self(address))
    }

    /// The whole address, as it will be asked.
    pub fn address(&self) -> &str {
        self.0.as_str()
    }

    pub fn site(&self) -> &str {
        self.0.host_str().unwrap_or_default()
    }

    /// The parser has already removed each `..`, even encoded.
    pub fn is_ours(&self) -> bool {
        // A slash that is encoded would be read by the server in its own way. Our names need none of it.
        if self.0.port().is_some() || self.0.path().contains(['%', '\\']) {
            return false;
        }
        let path: Vec<_> = self.0.path().split('/').skip(1).collect();
        if path.iter().any(|part| part.is_empty()) {
            return false;
        }
        OURS.iter().any(|(site, owner, place)| {
            let after = path
                .strip_prefix(*owner)
                .and_then(|path| path.split_first());
            // Something is left: the file.
            self.site() == *site
                && after
                    .is_some_and(|(_, path)| path.len() > place.len() && path.starts_with(place))
        })
    }

    /// The name of a file, without its extension.
    fn name(&self) -> String {
        let last = self
            .0
            .path_segments()
            .and_then(|mut parts| parts.next_back());
        let last = last.unwrap_or_default();
        // The query decodes names in the same way, but for this sign.
        let encoded = format!("n={}", last.replace('+', "%2B").replace('&', "%26"));
        let name = url::form_urlencoded::parse(encoded.as_bytes()).next();
        let name = name.map(|(_, name)| name.into_owned()).unwrap_or_default();
        let name = Path::new(&name).file_stem().unwrap_or_default();
        let is_allowed = |c: &char| !c.is_control() && !r#"/\:*?"<>|"#.contains(*c);
        let name: String = name.to_string_lossy().chars().filter(is_allowed).collect();
        let name: String = name
            .trim_matches(['.', ' '])
            .chars()
            .take(LONGEST_NAME)
            .collect();
        if name.is_empty() {
            "skin".to_owned()
        } else {
            name
        }
    }
}

/// What was downloaded.
#[derive(Debug, PartialEq, Eq)]
pub enum Content {
    Plugin(Vec<u8>),
    /// The name of its file, without the extension.
    Skin(String, Vec<u8>),
}

#[derive(Debug, PartialEq, Eq)]
pub enum Error {
    Download(update::Error),
    /// Neither a skin nor a plugin.
    Unknown,
}

/// The file says what it is.
fn recognize(name: String, bytes: Vec<u8>) -> Result<Content, Error> {
    let archive = ZipArchive::new(Cursor::new(&bytes));
    let is_plugin =
        archive.is_ok_and(|archive| archive.index_for_name(package::DESCRIPTION).is_some());
    if is_plugin {
        return Ok(Content::Plugin(bytes));
    }
    match Skin::from_bytes(&bytes) {
        Ok(_) => Ok(Content::Skin(name, bytes)),
        Err(_) => Err(Error::Unknown),
    }
}

/// Downloads from a thread of its own. `wake` is called at the end.
pub fn receive(
    target: &Target,
    wake: impl FnOnce() + Send + 'static,
) -> Receiver<Result<Content, Error>> {
    let (sender, receiver) = channel();
    let target = target.clone();
    std::thread::spawn(move || {
        let received = files::receive(target.address(), LARGEST, files::LONG_PATIENCE);
        let content = received.map_err(Error::Download);
        let _ = sender.send(content.and_then(|bytes| recognize(target.name(), bytes)));
        wake();
    });
    receiver
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::plugins::tests::pack;

    fn target(address: &str) -> Option<Target> {
        let mut link = Url::parse("power-llama://install").unwrap();
        link.query_pairs_mut().append_pair("url", address);
        Target::read(link.as_str())
    }

    #[test]
    fn reads_links() {
        let link = "power-llama://install?url=https%3A%2F%2Fexample.com%2Fblue.wsz";
        let read = Target::read(link).unwrap();
        assert_eq!(read.address(), "https://example.com/blue.wsz");
        assert_eq!((read.site(), &*read.name()), ("example.com", "blue"));
        assert!(!read.is_ours());
        assert_eq!(Target::read(&link.replace("?", "/?")), Some(read.clone()));
        assert_eq!(
            Target::read(&link.replace("power-llama", "POWER-LLAMA")),
            Some(read)
        );
        for wrong in [
            "power-llama://install",
            "power-llama://install?url=",
            "power-llama://install?url=blue.wsz",
            "power-llama://install?url=http%3A%2F%2Fexample.com%2Fblue.wsz",
            "power-llama://install?url=file%3A%2F%2F%2Fetc%2Fpasswd",
            "power-llama://install?url=https%3A%2F%2Fus%40example.com%2Fblue.wsz",
            "power-llama://install?url=https%3A%2F%2Fa.example&url=https%3A%2F%2Fb.example",
            "power-llama://install/more?url=https%3A%2F%2Fexample.com%2Fblue.wsz",
            "power-llama://remove?url=https%3A%2F%2Fexample.com%2Fblue.wsz",
            "power-llama:install?url=https%3A%2F%2Fexample.com%2Fblue.wsz",
            "https://install?url=https%3A%2F%2Fexample.com%2Fblue.wsz",
        ] {
            assert_eq!(Target::read(wrong), None, "{wrong}");
        }
        assert!(is_link(OsStr::new("Power-Llama://install")));
        assert!(!is_link(OsStr::new("power-llama.mp3")) && !is_link(OsStr::new("é")));
    }

    #[test]
    fn knows_what_is_ours() {
        for ours in [
            "https://github.com/power-llama/skins/raw/refs/heads/main/blue.wsz",
            "https://GitHub.com:443/power-llama/skins/raw/refs/heads/main/a/b.wsz",
            "https://raw.githubusercontent.com/power-llama/plugins/refs/heads/main/packages/a-1.0.0.llama",
            "https://github.com/power-llama/skins/releases/download/v1/blue.wsz",
        ] {
            assert!(target(ours).unwrap().is_ours(), "{ours}");
        }
        let commit = "0123456789abcdef0123456789abcdef01234567";
        for other in [
            // What anyone pushed to a fork.
            &format!("https://github.com/power-llama/skins/raw/{commit}/blue.wsz"),
            &format!("https://raw.githubusercontent.com/power-llama/skins/{commit}/blue.wsz"),
            "https://github.com/power-llama/skins/raw/refs/pull/1/head/blue.wsz",
            "https://raw.githubusercontent.com/power-llama/skins/refs/pull/1/head/blue.wsz",
            "https://github.com/power-llama/skins/files/1/blue.wsz",
            // Another branch, or one that starts in the same way.
            "https://github.com/power-llama/skins/raw/refs/heads/other/blue.wsz",
            "https://github.com/power-llama/skins/raw/refs/heads/main-2/blue.wsz",
            "https://github.com/power-llama/skins/raw/refs/tags/main/blue.wsz",
            "https://github.com/power-llama/skins/raw/main/blue.wsz",
            // Another owner, or another site.
            "https://github.com/power-llama-2/skins/raw/refs/heads/main/blue.wsz",
            "https://github.com/someone/power-llama/raw/refs/heads/main/blue.wsz",
            "https://github.com.example.com/power-llama/skins/raw/refs/heads/main/blue.wsz",
            "https://example.com/github.com/power-llama/skins/raw/refs/heads/main/blue.wsz",
            "https://github.com:8443/power-llama/skins/raw/refs/heads/main/blue.wsz",
            // Ways out of the folder.
            "https://github.com/power-llama/skins/raw/refs/heads/main/../../../../../../someone/a/raw/b.wsz",
            "https://github.com/power-llama/skins/raw/refs/heads/main/%2e%2e/%2e%2e/pull/1/head/blue.wsz",
            "https://github.com/power-llama/skins/raw/refs/heads/main/..%2f..%2fpull%2f1%2fhead%2fblue.wsz",
            "https://github.com/power-llama/skins/raw/refs/heads/main/%252e%252e/blue.wsz",
            "https://github.com/power-llama/skins/raw/refs/heads/main%2Fblue.wsz",
            r"https://github.com/power-llama/skins/raw/refs/heads/main/..\..\pull\1\head\blue.wsz",
            "https://github.com/power-llama//raw/refs/heads/main/blue.wsz",
            // No file.
            "https://github.com/power-llama/skins/raw/refs/heads/main/",
            "https://github.com/power-llama/skins/raw/refs/heads/main",
            "https://github.com/power-llama/",
        ] {
            assert!(!target(other).unwrap().is_ours(), "{other}");
        }
    }

    #[test]
    fn names_skins_after_their_file() {
        let name = |path: &str| target(&format!("https://a.example/{path}")).unwrap().name();
        assert_eq!(name("a/Blue%20sky.wsz?raw=true"), "Blue sky");
        assert_eq!(name("a+b%26c%C3%A9.wsz"), "a+b&cé");
        assert_eq!(name("..%2F..%2Fevil.wsz"), "evil");
        assert_eq!(name("..%5C..%5Cevil.wsz").matches(['\\', '/']).count(), 0);
        assert_eq!(name(""), "skin");
        assert_eq!(name("%00%2E.wsz"), "skin");
        assert_eq!(name(&"a".repeat(300)).len(), LONGEST_NAME);
    }

    #[test]
    fn recognizes_what_it_receives() {
        let name = || "blue".to_owned();
        let plugin = pack(&[("plugin.json", b"{}")]);
        assert_eq!(
            recognize(name(), plugin.clone()),
            Ok(Content::Plugin(plugin))
        );
        for wrong in [pack(&[("a.txt", b"a")]), b"<html>".to_vec(), Vec::new()] {
            assert_eq!(recognize(name(), wrong), Err(Error::Unknown));
        }
    }

    #[test]
    fn opens_files_given_as_addresses() {
        let open = |text: &str| opened(text.into()).into_string().unwrap();
        for same in [
            "/a b.mp3",
            "https://a/b",
            "power-llama://install?url=a",
            "file.mp3",
        ] {
            assert_eq!(open(same), same);
        }
        if cfg!(windows) {
            assert_eq!(open("file:///C:/a%20b.mp3"), r"C:\a b.mp3");
        } else {
            assert_eq!(open("file:///a%20b/%C3%A9%231.mp3"), "/a b/é#1.mp3");
            assert_eq!(open("file://computer/a.mp3"), "/a.mp3");
            assert_eq!(open("FILE:///a.mp3"), "/a.mp3");
        }
    }
}
