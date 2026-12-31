//! The versions published on GitHub.

use std::io::Read;
use std::time::Duration;

use aws_lc_rs::signature::{ED25519, UnparsedPublicKey};
use semver::Version;
use serde_json::Value;

use super::Error;

pub const REPOSITORY: &str = "https://github.com/my-little-toolbox/power-llama";
const API: &str = "https://api.github.com/repos/my-little-toolbox/power-llama/releases";
/// GitHub demands one. It says nothing about the user.
const USER_AGENT: &str = "power-llama";

/// The key that checks the updates (Ed25519, in hexadecimal). The one that signs them is not on
/// GitHub, so that a stolen account cannot publish an update. Without a key, all are refused.
/// Written by packaging/release.sh.
const KEY: &str = include_str!("key.txt");
/// The digests of all the files of a release, as sha256sum writes them. The names have the version:
/// an old release cannot pass for a new one.
const SUMS: &str = "SHA256SUMS";
const SIGNATURE: &str = "SHA256SUMS.sig";

/// A file of a release.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Package {
    pub name: String,
    pub url: String,
    pub size: u64,
    /// Addresses of `SUMS` and `SIGNATURE`. `None`: the release is not signed.
    pub sums: Option<[String; 2]>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Release {
    pub version: String,
    /// The file that replaces this program, if there is one.
    pub package: Option<Package>,
}

impl Release {
    pub fn page(&self) -> String {
        format!("{REPOSITORY}/releases/tag/v{}", self.version)
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Latest {
    UpToDate,
    Newer(Release),
    /// Nothing is published.
    NoRelease,
}

fn get(url: &str, accept: &str, body: Duration) -> Result<ureq::http::Response<ureq::Body>, Error> {
    let agent: ureq::Agent = ureq::Agent::config_builder()
        .timeout_connect(Some(Duration::from_secs(20)))
        .timeout_recv_response(Some(Duration::from_secs(30)))
        .timeout_recv_body(Some(body))
        .https_only(true)
        .http_status_as_error(false)
        .build()
        .into();
    agent
        .get(url)
        .header("Accept", accept)
        .header("User-Agent", USER_AGENT)
        .call()
        .map_err(|e| Error::Network(e.to_string()))
}

/// Asks GitHub for the last version.
pub fn latest(package_name: Option<&dyn Fn(&str) -> String>) -> Result<Latest, Error> {
    let url = format!("{API}/latest");
    let mut response = get(&url, "application/vnd.github+json", Duration::from_secs(30))?;
    match response.status().as_u16() {
        200 => {}
        404 => return Ok(Latest::NoRelease),
        code => return Err(Error::Status(code)),
    }
    let body = response.body_mut().with_config().limit(1 << 20);
    let body = body
        .read_to_vec()
        .map_err(|e| Error::Network(e.to_string()))?;
    let release = serde_json::from_slice(&body).map_err(|_| Error::Answer)?;
    compare(env!("CARGO_PKG_VERSION"), &release, package_name)
}

fn compare(
    running: &str,
    release: &Value,
    package_name: Option<&dyn Fn(&str) -> String>,
) -> Result<Latest, Error> {
    let tag = release["tag_name"].as_str().ok_or(Error::Answer)?;
    let version = tag.strip_prefix('v').unwrap_or(tag);
    let parse = |text: &str| Version::parse(text).map_err(|_| Error::Answer);
    if parse(version)? <= parse(running)? {
        return Ok(Latest::UpToDate);
    }
    Ok(Latest::Newer(Release {
        version: version.to_owned(),
        package: package_name.and_then(|name| package(release, &name(version))),
    }))
}

/// The file `name` of a release, if it comes from the repository.
fn package(release: &Value, name: &str) -> Option<Package> {
    let assets = release["assets"].as_array()?;
    let find = |name: &str| assets.iter().find(|asset| asset["name"] == name);
    let url = |asset: &Value| {
        let url = asset["url"].as_str()?;
        url.strip_prefix(API)?.strip_prefix("/assets/")?;
        Some(url.to_owned())
    };
    let asset = find(name)?;
    let sums = || Some([url(find(SUMS)?)?, url(find(SIGNATURE)?)?]);
    Some(Package {
        name: name.to_owned(),
        url: url(asset)?,
        size: asset["size"].as_u64()?,
        sums: sums(),
    })
}

/// The digest that a file must have (SHA-256, in hexadecimal), once its signature is checked.
pub fn digest(package: &Package) -> Result<String, Error> {
    let [sums, signature] = package.sums.as_ref().ok_or(Error::Signature)?;
    let read = |url: &str| {
        let mut response = get(url, "application/octet-stream", Duration::from_secs(30))?;
        match response.status().as_u16() {
            200 => {}
            code => return Err(Error::Status(code)),
        }
        let body = response.body_mut().with_config().limit(1 << 16);
        body.read_to_vec()
            .map_err(|e| Error::Network(e.to_string()))
    };
    signed_digest(KEY, &read(sums)?, &read(signature)?, &package.name).ok_or(Error::Signature)
}

fn signed_digest(key: &str, sums: &[u8], signature: &[u8], name: &str) -> Option<String> {
    let key = key.trim().as_bytes().chunks(2).map(|byte| {
        let byte = std::str::from_utf8(byte).ok()?;
        u8::from_str_radix(byte, 16).ok()
    });
    let key: Vec<u8> = key.collect::<Option<_>>()?;
    let key = UnparsedPublicKey::new(&ED25519, key);
    key.verify(sums, signature).ok()?;
    let mut lines = std::str::from_utf8(sums).ok()?.lines();
    lines.find_map(|line| {
        let (digest, file) = line.split_once("  ")?;
        (file == name).then(|| digest.to_owned())
    })
}

pub fn download(package: &Package) -> Result<Box<dyn Read>, Error> {
    // An hour, for slow connections.
    let hour = Duration::from_secs(3600);
    let response = get(&package.url, "application/octet-stream", hour)?;
    match response.status().as_u16() {
        200 => {}
        code => return Err(Error::Status(code)),
    }
    // One more byte than expected is enough to tell that the file is wrong.
    let body = response
        .into_body()
        .into_with_config()
        .limit(package.size + 1);
    Ok(Box::new(body.reader()))
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn release(tag: &str, url: &str) -> Value {
        json!({
            "tag_name": tag,
            "assets": [
                { "name": "other", "url": url, "size": 1 },
                { "name": "app-1.10.0", "url": url, "size": 5 },
            ],
        })
    }

    #[test]
    fn compares_versions() {
        let url = format!("{API}/assets/1");
        let name = |version: &str| format!("app-{version}");
        let compare = |running| compare(running, &release("v1.10.0", &url), Some(&name));
        assert_eq!(compare("1.10.0"), Ok(Latest::UpToDate));
        assert_eq!(compare("2.0.0"), Ok(Latest::UpToDate));
        let Ok(Latest::Newer(newer)) = compare("1.9.3") else {
            panic!("1.10.0 is newer");
        };
        assert_eq!(newer.version, "1.10.0");
        let package = newer.package.unwrap();
        assert_eq!((package.name.as_str(), package.size), ("app-1.10.0", 5));
        // Shown, but never installed.
        assert_eq!(digest(&package), Err(Error::Signature));
    }

    #[test]
    fn refuses_what_it_cannot_trust() {
        let name = |version: &str| format!("app-{version}");
        let elsewhere = release("v1.10.0", "https://example.com/assets/1");
        let Ok(Latest::Newer(newer)) = compare("1.0.0", &elsewhere, Some(&name)) else {
            panic!("1.10.0 is newer");
        };
        assert_eq!(newer.package, None);
        assert_eq!(compare("1.0.0", &json!({}), None), Err(Error::Answer));
        assert_eq!(
            compare("1.0.0", &release("nightly", ""), None),
            Err(Error::Answer)
        );
    }

    #[test]
    fn only_believes_what_is_signed() {
        use aws_lc_rs::signature::{Ed25519KeyPair, KeyPair as _};

        let pair = |seed| Ed25519KeyPair::from_seed_unchecked(&[seed; 32]).unwrap();
        let hexadecimal = |pair: &Ed25519KeyPair| -> String {
            let key = pair.public_key().as_ref().iter();
            key.map(|byte| format!("{byte:02x}")).collect()
        };
        let (ours, other) = (pair(1), pair(2));
        let key = hexadecimal(&ours) + "\n";
        let sums = b"aa  app-1.0.0\nbb  app-1.0.0.zip\n";
        let signature = ours.sign(sums);
        let signature = signature.as_ref();
        let find = |name| signed_digest(&key, sums, signature, name);
        assert_eq!(find("app-1.0.0").as_deref(), Some("aa"));
        assert_eq!(find("app-1.0.0.zip").as_deref(), Some("bb"));
        // An old release, with the name of a new one.
        assert_eq!(find("app-1.1.0"), None);

        let changed = b"cc  app-1.0.0\nbb  app-1.0.0.zip\n";
        assert_eq!(signed_digest(&key, changed, signature, "app-1.0.0"), None);
        let forged = other.sign(sums);
        let forged = forged.as_ref();
        assert_eq!(signed_digest(&key, sums, forged, "app-1.0.0"), None);
        assert_eq!(signed_digest(&key, sums, b"", "app-1.0.0"), None);
        for no_key in ["", "\n", "é", "00"] {
            assert_eq!(signed_digest(no_key, sums, signature, "app-1.0.0"), None);
        }
    }

    #[test]
    fn has_no_key_or_a_whole_one() {
        let key = KEY.trim();
        assert!(key.is_empty() || key.len() == 64 && key.bytes().all(|b| b.is_ascii_hexdigit()));
    }
}
