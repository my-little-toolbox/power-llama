//! Finds radios in a directory on the Internet, [Radio Browser](https://api.radio-browser.info/).
//! Nothing is sent before one asks for them.

use std::collections::HashSet;
use std::path::PathBuf;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::audio::stream::is_address;
use crate::playlist::shuffle;

pub const PAGE: &str = "https://www.radio-browser.info/";
/// Leads to any of the servers, of which it gives the list.
const ANY_SERVER: &str = "https://all.api.radio-browser.info";
const DOMAIN: &str = ".api.radio-browser.info";
/// The directory wants to know which program asks. It says nothing about the user.
const USER_AGENT: &str = concat!("power-llama/", env!("CARGO_PKG_VERSION"));

const TIMEOUT: Duration = Duration::from_secs(10);
/// Servers to try before giving up.
const ATTEMPTS: usize = 3;
/// Radios to ask for.
const MOST: &str = "300";
/// The largest answer, in bytes.
const LARGEST: u64 = 4 << 20;
/// What `audio::stream` decodes, as the directory calls it.
const CODECS: [&str; 4] = ["MP3", "AAC", "AAC+", "OGG"];

/// Those to choose from, with what the directory calls them: a radio has any words that its listeners
/// gave it. More precise ones that contain them are found too, such as `classic rock`.
pub const GENRES: [(&str, &str); 33] = [
    ("pop", "pop"),
    ("rock", "rock"),
    ("metal", "metal"),
    ("punk", "punk"),
    ("indie", "indie"),
    ("electro", "electro"),
    ("house", "house"),
    ("techno", "techno"),
    ("dance", "dance"),
    ("disco", "disco"),
    ("hiphop", "hip hop"),
    ("rap", "rap"),
    ("rnb", "rnb"),
    ("soul", "soul"),
    ("funk", "funk"),
    ("jazz", "jazz"),
    ("blues", "blues"),
    ("classical", "classical"),
    ("country", "country"),
    ("folk", "folk"),
    ("reggae", "reggae"),
    ("latin", "latin"),
    ("chill", "chill"),
    ("ambient", "ambient"),
    ("oldies", "oldies"),
    ("seventies", "1970s"),
    ("eighties", "1980s"),
    ("nineties", "1990s"),
    ("noughties", "2000s"),
    ("news", "news"),
    ("talk", "talk"),
    ("sport", "sport"),
    ("christian", "christian"),
];

/// Those that have radios, by their code.
pub const COUNTRIES: &str = "AD AE AF AG AI AL AM AO AQ AR AS AT AU AW AZ BA BB BD BE BF BG BH BI BJ BM BN BO BQ BR BS BT BW BY BZ CA CC CD CF CG CH CI CK CL CM CN CO CR CU CV CW CX CY CZ DE DK DM DO DZ EC EE EG ER ES ET FI FJ FK FM FO FR GA GB GD GE GF GG GH GI GL GM GN GP GQ GR GT GU GW GY HK HN HR HT HU ID IE IL IM IN IO IQ IR IS IT JE JM JO JP KE KG KH KI KM KN KP KR KW KY KZ LA LB LC LI LK LR LS LT LU LV LY MA MC MD ME MF MG MH MK ML MM MN MO MP MQ MR MS MT MU MV MW MX MY MZ NA NC NE NG NI NL NO NP NU NZ OM PA PE PF PG PH PK PL PM PR PS PT PW PY QA RE RO RS RU RW SA SC SD SE SG SH SI SK SL SM SN SO SR SS SV SX SY TC TD TF TG TH TJ TL TM TN TO TR TT TW TZ UA UG UM UN US UY UZ VA VC VE VG VI VN VU WF WS XK YE YT ZA ZM ZW";

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Radio {
    /// In the directory.
    id: String,
    pub name: String,
    pub address: PathBuf,
    /// Two letters, or nothing.
    pub country: String,
    pub codec: String,
    pub kbps: Option<u64>,
}

impl Radio {
    /// `None` for those that cannot be played.
    fn read(value: &Value) -> Option<Self> {
        let text = |key: &str| {
            let words = value[key].as_str().unwrap_or_default();
            let words = words.split(|c: char| c.is_whitespace() || c.is_control());
            let words: Vec<_> = words.filter(|word| !word.is_empty()).collect();
            words.join(" ")
        };
        let codec = text("codec").to_uppercase();
        if value["hls"].as_u64() == Some(1) || !CODECS.contains(&codec.as_str()) {
            return None;
        }
        // The first one is where the other led when the directory checked it.
        let addresses = ["url_resolved", "url"].map(|key| PathBuf::from(text(key)));
        let radio = Self {
            id: text("stationuuid"),
            name: text("name"),
            address: addresses.into_iter().find(|address| is_address(address))?,
            country: text("countrycode"),
            codec,
            kbps: value["bitrate"].as_u64().filter(|kbps| *kbps > 0),
        };
        // It becomes a part of an address.
        let is_id = |c: char| c.is_ascii_alphanumeric() || c == '-';
        let is_right =
            !radio.name.is_empty() && !radio.id.is_empty() && radio.id.chars().all(is_id);
        is_right.then_some(radio)
    }

    /// `FR  MP3  128 kbps`
    pub fn details(&self) -> String {
        let kbps = self.kbps.map(|kbps| format!("{kbps} kbps"));
        let parts = [self.country.clone(), self.codec.clone()];
        let parts = parts.into_iter().chain(kbps);
        let parts: Vec<_> = parts.filter(|part| !part.is_empty()).collect();
        parts.join("  ")
    }
}

/// Which radios to look for.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Filter {
    /// One of `GENRES`. `None`: all of them.
    pub genre: Option<String>,
    /// One of `COUNTRIES`. `None`: all of them.
    pub country: Option<String>,
}

impl Filter {
    fn tag(&self) -> Option<&'static str> {
        let genre = self.genre.as_deref()?;
        let mut genres = GENRES.into_iter();
        genres.find_map(|(name, tag)| (name == genre).then_some(tag))
    }

    fn country(&self) -> Option<&'static str> {
        let country = self.country.as_deref()?;
        COUNTRIES.split(' ').find(|code| *code == country)
    }

    /// Without what is not in the lists: the file of the settings can be edited.
    pub fn known(self) -> Self {
        Self {
            genre: self.tag().and(self.genre.clone()),
            country: self.country().map(str::to_owned),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum State {
    Searching,
    Found,
    Failed,
}

struct Shared {
    /// Number of the last search: the answers of those before are too late.
    search: u64,
    state: State,
    radios: Arc<Vec<Radio>>,
    /// Once they are known.
    servers: Vec<String>,
}

#[derive(Clone)]
pub struct Directory {
    shared: Arc<Mutex<Shared>>,
    wake: Arc<dyn Fn() + Send + Sync>,
}

impl Directory {
    /// `wake` is called after each answer, from another thread.
    pub fn new(wake: impl Fn() + Send + Sync + 'static) -> Self {
        Self {
            shared: Arc::new(Mutex::new(Shared {
                search: 0,
                state: State::Searching,
                radios: Arc::default(),
                servers: Vec::new(),
            })),
            wake: Arc::new(wake),
        }
    }

    fn lock(&self) -> MutexGuard<'_, Shared> {
        self.shared.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// The radios stay those of the search before until the next ones come.
    pub fn found(&self) -> (State, Arc<Vec<Radio>>) {
        let shared = self.lock();
        (shared.state, shared.radios.clone())
    }

    /// Looks for radios by their name, those that are listened to the most first. Without a name, it
    /// finds these among all.
    pub fn search(&self, name: &str, filter: &Filter) {
        let search = {
            let mut shared = self.lock();
            shared.search += 1;
            shared.state = State::Searching;
            shared.search
        };
        let (directory, name) = (self.clone(), name.trim().to_owned());
        let (genre, country) = (filter.tag(), filter.country());
        std::thread::spawn(move || {
            let mut query = vec![
                ("name", name.as_str()),
                ("order", "clickcount"),
                ("reverse", "true"),
                ("hidebroken", "true"),
                ("limit", MOST),
            ];
            query.extend(genre.map(|genre| ("tag", genre)));
            query.extend(country.map(|country| ("countrycode", country)));
            let answer = ask(&directory.servers(), "/json/stations/search", &query);
            let radios = answer.as_ref().and_then(read);
            {
                let mut shared = directory.lock();
                if shared.search != search {
                    return;
                }
                shared.state = match radios {
                    Some(radios) => {
                        shared.radios = Arc::new(radios);
                        State::Found
                    }
                    None => {
                        // Others may be there the next time.
                        shared.servers.clear();
                        State::Failed
                    }
                };
            }
            (directory.wake)();
        });
    }

    /// Tells the directory that a radio plays, as it wants: this makes its order.
    pub fn count(&self, radio: &Radio) {
        let (directory, path) = (self.clone(), format!("/json/url/{}", radio.id));
        std::thread::spawn(move || ask(&directory.servers(), &path, &[]));
    }

    /// In any order, to share the work between them.
    fn servers(&self) -> Vec<String> {
        let known = self.lock().servers.clone();
        if !known.is_empty() {
            return known;
        }
        let any = [ANY_SERVER.to_owned()];
        let list = ask(&any, "/json/servers", &[]);
        let mut servers = list.as_ref().map(read_servers).unwrap_or_default();
        shuffle(&mut servers);
        servers.extend(any);
        self.lock().servers.clone_from(&servers);
        servers
    }
}

fn read_servers(list: &Value) -> Vec<String> {
    let names = list.as_array().into_iter().flatten();
    let names = names.filter_map(|server| server["name"].as_str());
    let is_name = |c: char| c.is_ascii_alphanumeric() || c == '-';
    let names = names.filter(|name| {
        name.strip_suffix(DOMAIN)
            .is_some_and(|first| !first.is_empty() && first.chars().all(is_name))
    });
    // They come once for each of their IP addresses.
    let names: HashSet<_> = names.collect();
    names.iter().map(|name| format!("https://{name}")).collect()
}

/// `None` when this is not a list.
fn read(list: &Value) -> Option<Vec<Radio>> {
    let mut seen = HashSet::new();
    let radios = list.as_array()?.iter().filter_map(Radio::read);
    // Some are there several times.
    Some(
        radios
            .filter(|radio| seen.insert(radio.address.clone()))
            .collect(),
    )
}

/// The answer of the first server that gives one.
fn ask(servers: &[String], path: &str, query: &[(&str, &str)]) -> Option<Value> {
    let agent: ureq::Agent = ureq::Agent::config_builder()
        .timeout_global(Some(TIMEOUT))
        .build()
        .into();
    servers.iter().take(ATTEMPTS).find_map(|server| {
        let request = agent
            .get(format!("{server}{path}"))
            .query_pairs(query.iter().copied())
            .header("User-Agent", USER_AGENT);
        let mut response = request.call().ok()?;
        let body = response.body_mut().with_config().limit(LARGEST);
        serde_json::from_slice(&body.read_to_vec().ok()?).ok()
    })
}

#[cfg(test)]
mod tests {
    use std::io::{BufRead as _, BufReader, Write as _};
    use std::net::TcpListener;

    use serde_json::json;

    use super::*;

    fn station(name: &str, address: &str) -> Value {
        json!({
            "stationuuid": "d28420a4-eccf", "name": name, "url": "http://a/list.m3u",
            "url_resolved": address, "countrycode": "FR", "codec": "MP3", "bitrate": 128, "hls": 0,
        })
    }

    fn with(key: &str, value: Value) -> Value {
        let mut station = station("Radio", "http://a/b");
        station[key] = value;
        station
    }

    #[test]
    fn reads_radios() {
        let list = json!([
            station(" One\n radio\t", "http://a/one"),
            station("The same", "http://a/one"),
            station("Two", ""),
        ]);
        let radios = read(&list).unwrap();
        let names: Vec<_> = radios.iter().map(|radio| radio.name.as_str()).collect();
        assert_eq!(names, ["One radio", "Two"]);
        assert_eq!(radios[1].address, PathBuf::from("http://a/list.m3u"));
        assert_eq!(radios[0].details(), "FR  MP3  128 kbps");
        assert_eq!(read(&json!({"error": "no"})), None);
    }

    #[test]
    fn leaves_out_what_does_not_play() {
        assert!(Radio::read(&with("codec", json!("aac+"))).is_some());
        for (key, value) in [
            ("hls", json!(1)),
            ("codec", json!("AAC,H.264")),
            ("codec", Value::Null),
            ("name", json!(" ")),
            ("stationuuid", json!("../a")),
        ] {
            assert_eq!(
                Radio::read(&with(key, value.clone())),
                None,
                "{key} {value}"
            );
        }
    }

    #[test]
    fn unknown_details_are_not_shown() {
        let mut station = with("bitrate", json!(0));
        station["countrycode"] = Value::Null;
        assert_eq!(Radio::read(&station).unwrap().details(), "MP3");
    }

    #[test]
    fn genres_and_countries_have_names() {
        for (code, _) in crate::i18n::LANGUAGES {
            let texts = crate::i18n::I18n::new(Some(code), std::path::Path::new(""));
            let genres = GENRES.iter().map(|(name, _)| format!("genre-{name}"));
            let countries = COUNTRIES.split(' ').map(|code| format!("country-{code}"));
            for key in genres.chain(countries) {
                assert_ne!(texts.text(&key), key, "{code}");
            }
        }
    }

    #[test]
    fn forgets_unknown_filters() {
        let filter = |genre: &str, country: &str| Filter {
            genre: Some(genre.to_owned()),
            country: Some(country.to_owned()),
        };
        assert_eq!(filter("hiphop", "FR").tag(), Some("hip hop"));
        assert_eq!(filter("hiphop", "FR").known(), filter("hiphop", "FR"));
        assert_eq!(filter("noise", "France").known(), Filter::default());
    }

    #[test]
    fn only_trusts_the_servers_of_the_directory() {
        let list = json!([
            {"name": "de1.api.radio-browser.info"}, {"name": "de1.api.radio-browser.info"},
            {"name": "example.com"}, {"name": "a/b.api.radio-browser.info"}, {},
        ]);
        assert_eq!(read_servers(&list), ["https://de1.api.radio-browser.info"]);
    }

    #[test]
    fn asks_the_next_server_when_one_fails() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let server = format!("http://{}", listener.local_addr().unwrap());
        let thread = std::thread::spawn(move || {
            let mut lines = Vec::new();
            for answer in [
                "500 Error\r\nContent-Length: 0",
                "200 OK\r\nContent-Length: 2",
            ] {
                let mut socket = BufReader::new(listener.accept().unwrap().0);
                let mut first = String::new();
                socket.read_line(&mut first).unwrap();
                let mut line = String::new();
                while line != "\r\n" {
                    line.clear();
                    socket.read_line(&mut line).unwrap();
                }
                let end = format!("HTTP/1.1 {answer}\r\nConnection: close\r\n\r\n[]");
                socket.get_mut().write_all(end.as_bytes()).unwrap();
                lines.push(first);
            }
            lines
        });
        let servers = [server.clone(), server];
        assert_eq!(ask(&servers, "/a", &[("name", "é & b")]), Some(json!([])));
        let lines = thread.join().unwrap();
        assert!(
            lines[1].starts_with("GET /a?name=%C3%A9%20%26%20b "),
            "{}",
            lines[1]
        );
    }
}
