//! The versions published on GitHub.

use std::io::Read;
use std::time::Duration;

use semver::Version;
use serde_json::Value;

use super::Error;

pub const REPOSITORY: &str = "https://github.com/power-llama/power-llama";
const API: &str = "https://api.github.com/repos/power-llama/power-llama/releases";
/// GitHub demands one. It says nothing about the user.
const USER_AGENT: &str = "power-llama";

/// A file of a release, that can be checked.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Package {
    pub url: String,
    /// Computed by GitHub when it received the file.
    pub sha256: String,
    pub size: u64,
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

/// Only `https`, also after a redirection.
pub fn get(
    url: &str,
    accept: &str,
    body: Duration,
) -> Result<ureq::http::Response<ureq::Body>, Error> {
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

/// Whether this version is a beta or a release candidate.
pub fn is_prerelease() -> bool {
    env!("CARGO_PKG_VERSION").contains('-')
}

/// Asks GitHub for the last version. `prereleases`: also betas and release candidates, which a player that is one of
/// them always gets. The latest release of GitHub is never one.
pub fn latest(
    prereleases: bool,
    package_name: Option<&dyn Fn(&str) -> String>,
) -> Result<Latest, Error> {
    let running = env!("CARGO_PKG_VERSION");
    let prereleases = prereleases || is_prerelease();
    let url = match prereleases {
        true => format!("{API}?per_page=20"),
        false => format!("{API}/latest"),
    };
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
    let answer: Value = serde_json::from_slice(&body).map_err(|_| Error::Answer)?;
    if !prereleases {
        return compare(running, &answer, package_name);
    }
    let releases = answer.as_array().ok_or(Error::Answer)?;
    match newest(releases) {
        Some(release) => compare(running, release, package_name),
        None => Ok(Latest::NoRelease),
    }
}

/// They come by date: a correction of an old version may be the first one.
fn newest(releases: &[Value]) -> Option<&Value> {
    let version =
        |release: &Value| Version::parse(release["tag_name"].as_str()?.strip_prefix('v')?).ok();
    let releases = releases.iter().filter(|release| release["draft"] != true);
    let releases = releases.filter_map(|release| Some((version(release)?, release)));
    let newest = releases.max_by(|(a, _), (b, _)| a.cmp(b));
    newest.map(|(_, release)| release)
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

/// The file `name` of a release, if it comes from the repository and can be checked.
fn package(release: &Value, name: &str) -> Option<Package> {
    let assets = release["assets"].as_array()?;
    let asset = assets.iter().find(|asset| asset["name"] == name)?;
    let url = asset["url"].as_str()?;
    url.strip_prefix(API)?.strip_prefix("/assets/")?;
    Some(Package {
        url: url.to_owned(),
        sha256: asset["digest"]
            .as_str()?
            .strip_prefix("sha256:")?
            .to_owned(),
        size: asset["size"].as_u64()?,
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
                { "name": "other", "url": url, "digest": "sha256:00", "size": 1 },
                { "name": "app-1.10.0", "url": url, "digest": "sha256:ab", "size": 5 },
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
        assert_eq!(newer.package.unwrap().sha256, "ab");
    }

    #[test]
    fn prereleases_lead_to_the_final_version() {
        let newest = |tags: &[&str]| {
            let releases: Vec<_> = tags.iter().map(|tag| release(tag, "")).collect();
            newest(&releases).map(|release| release["tag_name"].as_str().unwrap().to_owned())
        };
        let betas = ["v0.9.4", "v1.0.0-beta2", "v1.0.0-beta1", "nightly"];
        assert_eq!(newest(&betas).as_deref(), Some("v1.0.0-beta2"));
        let candidates = ["v1.0.0-beta9", "v1.0.0-rc2", "v1.0.0-rc1", "v0.9.4"];
        assert_eq!(newest(&candidates).as_deref(), Some("v1.0.0-rc2"));
        let last = ["v1.0.0", "v1.0.0-rc2", "v1.0.0-beta2"];
        assert_eq!(newest(&last).as_deref(), Some("v1.0.0"));
        assert_eq!(newest(&["nightly"]), None);
        let compare = |tag| compare("1.0.0-beta1", &release(tag, ""), None);
        assert!(matches!(compare("v1.0.0-beta2"), Ok(Latest::Newer(_))));
        assert!(matches!(compare("v1.0.0-rc1"), Ok(Latest::Newer(_))));
        assert!(matches!(compare("v1.0.0"), Ok(Latest::Newer(_))));
        assert_eq!(compare("v0.9.4"), Ok(Latest::UpToDate));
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
}
