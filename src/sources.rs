//! Where plugins of sources find things to play. A plugin never reaches the network: it says what to ask, the
//! program asks, and gives it the answer. Only the servers that its description names are asked, and nothing
//! before the user opens its window.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::path::PathBuf;
use std::sync::mpsc::{Receiver, Sender, channel};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use serde::{Deserialize, Serialize};
use ureq::http::{self, Uri};

use crate::audio::stream::is_address;
use crate::i18n;
use crate::playlist::shuffle;
use crate::plugins::machine::{Code, Machine};
use crate::plugins::package::{Description, Kind, Plugin};

/// The servers want to know which program asks. It says nothing about the user.
const USER_AGENT: &str = concat!("power-llama/", env!("CARGO_PKG_VERSION"));
/// Of a request.
const TIMEOUT: Duration = Duration::from_secs(10);
/// Addresses to try before giving up.
const ATTEMPTS: usize = 3;
/// For a question: long lists come in several pages.
const MOST_REQUESTS: u32 = 50;
/// The largest answer of a server, in bytes.
const LARGEST: u64 = 4 << 20;
const MOST_ITEMS: usize = 10_000;
/// To read for a folder that is added with those below.
const MOST_FOLDERS: usize = 2_000;
/// The time that a plugin has to answer.
const PATIENCE: Duration = Duration::from_secs(2);
/// They read, or may be what a search needs.
const METHODS: [&str; 5] = ["GET", "POST", "PROPFIND", "REPORT", "SEARCH"];
/// Headers that are for the program.
const RESERVED: [&str; 7] = [
    "host",
    "authorization",
    "proxy-authorization",
    "cookie",
    "connection",
    "content-length",
    "transfer-encoding",
];

const LAYOUT: &str = "source.json";
const ENGLISH: &str = "en";

/// What was chosen in each filter: identifiers.
pub type Choices = BTreeMap<String, String>;

/// What the window of a source has.
#[derive(Debug, Default, Clone, PartialEq, Deserialize)]
#[serde(default)]
pub struct Layout {
    pub link: Option<Link>,
    pub filters: Vec<Filter>,
}

/// To the page of the service.
#[derive(Debug, Clone, PartialEq, Deserialize)]
pub struct Link {
    pub name: String,
    pub address: String,
}

#[derive(Debug, Clone, PartialEq, Deserialize)]
pub struct Filter {
    pub id: String,
    /// By their names, which change with the language.
    #[serde(default)]
    pub sorted: bool,
    pub choices: Vec<String>,
}

/// The texts of a plugin, in a language and in English.
#[derive(Debug, Default, Clone)]
pub struct Texts([HashMap<String, String>; 2]);

impl Texts {
    pub fn get(&self, key: &str) -> Option<&str> {
        let [texts, english] = &self.0;
        let text = texts.get(key).or_else(|| english.get(key));
        text.map(String::as_str)
    }
}

impl Layout {
    pub fn read(plugin: &Plugin) -> Self {
        let bytes = plugin.file(LAYOUT).unwrap_or_default();
        let mut layout: Self = serde_json::from_slice(&bytes).unwrap_or_default();
        let is_page = |link: &Link| link.address.starts_with("https://");
        layout.link = layout.link.filter(is_page);
        layout
    }

    /// Without what the filters do not have: the file of the settings can be edited, and plugins change.
    pub fn known(&self, mut choices: Choices) -> Choices {
        choices.retain(|id, choice| {
            let mut filters = self.filters.iter();
            filters.any(|filter| filter.id == *id && filter.choices.contains(choice))
        });
        choices
    }
}

/// `code`: that of the language of the interface.
pub fn texts(plugin: &Plugin, code: &str) -> Texts {
    let read = |code: &str| {
        let bytes = plugin.file(&format!("texts/{code}.json"));
        serde_json::from_slice(&bytes.unwrap_or_default()).unwrap_or_default()
    };
    let codes = plugin.description.translations.keys().map(String::as_str);
    let code = i18n::closest(code, codes);
    Texts([code.map(read).unwrap_or_default(), read(ENGLISH)])
}

pub fn is_source(description: &Description) -> bool {
    description.kind == Kind::Sources
}

/// What to look for.
#[derive(Debug, Default, Clone, PartialEq, Eq, Serialize)]
pub struct Question {
    pub search: String,
    pub filters: Choices,
    /// What the plugin calls it. `None`: the first one.
    pub folder: Option<String>,
}

/// Something to play, or a folder.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct Found {
    /// For the plugin.
    pub id: String,
    pub name: String,
    #[serde(default)]
    pub details: String,
    #[serde(default)]
    pub address: PathBuf,
    #[serde(default)]
    pub folder: bool,
}

impl Found {
    /// On a line, and `None` when it is of no use.
    fn checked(mut self) -> Option<Self> {
        self.name = one_line(&self.name);
        // Spaces separate the parts.
        self.details = self.details.replace(char::is_control, " ");
        let is_right = self.folder || is_address(&self.address);
        (is_right && !self.name.is_empty()).then_some(self)
    }
}

fn one_line(text: &str) -> String {
    let words = text.split(|c: char| c.is_whitespace() || c.is_control());
    let words: Vec<_> = words.filter(|word| !word.is_empty()).collect();
    words.join(" ")
}

#[derive(Debug, Default, Clone, PartialEq, Eq, Deserialize)]
#[serde(default)]
struct Request {
    /// They give the same thing.
    addresses: Vec<String>,
    method: String,
    headers: BTreeMap<String, String>,
    body: String,
}

/// What a plugin answers.
#[derive(Debug, Deserialize)]
#[serde(rename_all = "lowercase")]
enum Reply {
    Request(Request),
    Items(Vec<Found>),
    Error(String),
}

/// What a server answered, without the body.
#[derive(Debug, Default, PartialEq, Eq, Serialize)]
struct Head {
    /// `None`: none of them did.
    status: Option<u16>,
    headers: BTreeMap<String, String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum State {
    Searching,
    Found,
    Failed,
}

struct Shared {
    /// Number of the last question: the answers to those before are too late.
    question: u64,
    state: State,
    found: Arc<Vec<Found>>,
    /// Why the last question failed, in English.
    trouble: String,
    gathering: bool,
    gathered: Option<Gathered>,
    closed: bool,
}

/// What is in a folder and in those below.
pub struct Gathered {
    pub files: Vec<Found>,
    /// All the folders could be read.
    pub complete: bool,
    /// Or else it is added to the playlist.
    pub plays: bool,
}

enum Message {
    Ask(u64, Question),
    /// Of a server, for this question.
    Answer(u64, Head, Vec<u8>),
    Played(String),
    Close,
}

/// A plugin that finds things, until its window is closed.
pub struct Session {
    plugin: Arc<Plugin>,
    wake: Arc<dyn Fn() + Send + Sync>,
    shared: Arc<Mutex<Shared>>,
    sender: Sender<Message>,
}

impl Session {
    /// `wake` is called after each result, from another thread.
    pub fn new(plugin: Arc<Plugin>, wake: impl Fn() + Send + Sync + 'static) -> Self {
        let shared = Arc::new(Mutex::new(Shared {
            question: 0,
            state: State::Searching,
            found: Arc::default(),
            trouble: String::new(),
            gathering: false,
            gathered: None,
            closed: false,
        }));
        let wake: Arc<dyn Fn() + Send + Sync> = Arc::new(wake);
        let (sender, receiver) = channel();
        let worker = Worker {
            running: Running::new(plugin.clone()),
            shared: shared.clone(),
            sender: sender.clone(),
            wake: wake.clone(),
            question: 0,
            left: 0,
        };
        std::thread::spawn(move || worker.run(&receiver));
        Self {
            plugin,
            wake,
            shared,
            sender,
        }
    }

    /// What was found stays until the next answer.
    pub fn found(&self) -> (State, Arc<Vec<Found>>) {
        let shared = lock(&self.shared);
        (shared.state, shared.found.clone())
    }

    /// Why the last question failed.
    pub fn trouble(&self) -> String {
        lock(&self.shared).trouble.clone()
    }

    pub fn ask(&self, question: Question) {
        let mut shared = lock(&self.shared);
        shared.question += 1;
        shared.state = State::Searching;
        let _ = self.sender.send(Message::Ask(shared.question, question));
    }

    /// Some servers want to know what plays.
    pub fn played(&self, found: &Found) {
        let _ = self.sender.send(Message::Played(found.id.clone()));
    }

    /// Reads a folder and those below, behind the program. One at a time.
    pub fn gather(&self, folder: &Found, plays: bool) {
        if std::mem::replace(&mut lock(&self.shared).gathering, true) {
            return;
        }
        let (shared, wake) = (self.shared.clone(), self.wake.clone());
        let (plugin, folder) = (self.plugin.clone(), folder.id.clone());
        std::thread::spawn(move || {
            // Of its own: the user may go on with the window.
            let is_wanted = || !lock(&shared).closed;
            let (files, complete) = Running::new(plugin).gather(folder, &is_wanted);
            {
                let mut shared = lock(&shared);
                shared.gathering = false;
                shared.gathered = Some(Gathered {
                    files,
                    complete,
                    plays,
                });
            }
            wake();
        });
    }

    /// Until `take_gathered` gives the result.
    pub fn is_gathering(&self) -> bool {
        let shared = lock(&self.shared);
        shared.gathering || shared.gathered.is_some()
    }

    pub fn take_gathered(&self) -> Option<Gathered> {
        lock(&self.shared).gathered.take()
    }
}

impl Drop for Session {
    fn drop(&mut self) {
        lock(&self.shared).closed = true;
        let _ = self.sender.send(Message::Close);
    }
}

fn lock(shared: &Mutex<Shared>) -> MutexGuard<'_, Shared> {
    shared.lock().unwrap_or_else(PoisonError::into_inner)
}

/// A plugin that runs. It remembers things from a question to the next, until it fails: then it starts again.
struct Running {
    plugin: Arc<Plugin>,
    machine: Option<(Code, Machine)>,
}

impl Running {
    fn new(plugin: Arc<Plugin>) -> Self {
        Self {
            plugin,
            machine: None,
        }
    }

    fn servers(&self) -> Vec<String> {
        self.plugin.description.servers.clone()
    }

    fn call(
        &mut self,
        run: impl FnOnce(&mut Machine) -> Result<u64, String>,
    ) -> Result<Reply, String> {
        let (code, mut machine) = match self.machine.take() {
            Some(running) => running,
            None => {
                let code = self.plugin.code()?;
                let machine = code.start()?;
                (code, machine)
            }
        };
        let answer = run(&mut machine)?;
        let reply = serde_json::from_slice(machine.read(answer)?).map_err(|e| e.to_string())?;
        self.machine = Some((code, machine));
        Ok(reply)
    }

    fn ask(&mut self, question: &Question) -> Result<Reply, String> {
        let question = serde_json::to_vec(question).expect("only texts");
        self.call(|machine| {
            let place = machine.give(&question)?;
            machine.call("power_ask", place, PATIENCE)
        })
    }

    fn answer(&mut self, head: &Head, body: &[u8]) -> Result<Reply, String> {
        let head = serde_json::to_vec(head).expect("only texts");
        self.call(|machine| {
            let (head, head_size) = machine.give(&head)?;
            let (body, body_size) = machine.give(body)?;
            let parameters = (head, head_size, body, body_size);
            machine.call("power_answer", parameters, PATIENCE)
        })
    }

    /// What to send to the server, if it wants to know what plays.
    fn played(&mut self, id: &str) -> Option<Request> {
        let (code, _) = self.machine.as_ref()?;
        if !code.has("power_played") {
            return None;
        }
        let reply = self.call(|machine| {
            let place = machine.give(id.as_bytes())?;
            machine.call("power_played", place, PATIENCE)
        });
        match reply {
            Ok(Reply::Request(request)) => Some(request),
            _ => None,
        }
    }

    /// What is in a folder. Waits for the network.
    fn list(&mut self, question: &Question) -> Option<Vec<Found>> {
        let servers = self.servers();
        let mut reply = self.ask(question);
        for _ in 0..MOST_REQUESTS {
            let Ok(Reply::Request(request)) = reply else {
                break;
            };
            let (head, body) = fetch(request, &servers);
            reply = self.answer(&head, &body);
        }
        match reply {
            Ok(Reply::Items(items)) => Some(checked(items)),
            _ => None,
        }
    }

    /// What is in a folder and in those below, in their order, and whether all of them could be read.
    fn gather(&mut self, folder: String, is_wanted: &dyn Fn() -> bool) -> (Vec<Found>, bool) {
        // They may lead to each other.
        let mut seen = HashSet::from([folder.clone()]);
        let mut left = vec![folder];
        let (mut files, mut complete) = (Vec::new(), true);
        while let Some(folder) = left.pop().filter(|_| is_wanted()) {
            let question = Question {
                folder: Some(folder),
                ..Question::default()
            };
            let Some(items) = self.list(&question) else {
                complete = false;
                continue;
            };
            let (folders, found): (Vec<_>, Vec<_>) =
                items.into_iter().partition(|item| item.folder);
            files.extend(found);
            // The first one is the next to be read.
            let folders = folders.into_iter().rev().map(|folder| folder.id);
            left.extend(folders.filter(|id| seen.insert(id.clone())));
            if files.len() > MOST_ITEMS || seen.len() > MOST_FOLDERS {
                files.truncate(MOST_ITEMS);
                return (files, false);
            }
        }
        (files, complete)
    }
}

fn checked(items: Vec<Found>) -> Vec<Found> {
    let items = items.into_iter().filter_map(Found::checked);
    items.take(MOST_ITEMS).collect()
}

struct Worker {
    running: Running,
    shared: Arc<Mutex<Shared>>,
    /// Given to the threads that wait for the network.
    sender: Sender<Message>,
    wake: Arc<dyn Fn() + Send + Sync>,
    /// The one that waits for a server.
    question: u64,
    /// Requests that it may still do.
    left: u32,
}

impl Worker {
    fn run(mut self, receiver: &Receiver<Message>) {
        for message in receiver {
            let reply = match message {
                Message::Close => return,
                Message::Ask(number, question) => {
                    (self.question, self.left) = (number, MOST_REQUESTS);
                    self.running.ask(&question)
                }
                Message::Answer(number, head, body) if number == self.question => {
                    self.running.answer(&head, &body)
                }
                Message::Answer(..) => continue,
                Message::Played(id) => {
                    if let Some(request) = self.running.played(&id) {
                        let servers = self.running.servers();
                        std::thread::spawn(move || fetch(request, &servers));
                    }
                    continue;
                }
            };
            self.follow(reply);
        }
    }

    fn follow(&mut self, reply: Result<Reply, String>) {
        let found = match reply {
            Ok(Reply::Request(request)) if self.left > 0 => {
                self.left -= 1;
                let (sender, number) = (self.sender.clone(), self.question);
                let servers = self.running.servers();
                std::thread::spawn(move || {
                    let (head, body) = fetch(request, &servers);
                    let _ = sender.send(Message::Answer(number, head, body));
                });
                return;
            }
            Ok(Reply::Items(items)) => Ok(checked(items)),
            Ok(Reply::Request(_)) => Err("the plugin asks for too much".to_owned()),
            Ok(Reply::Error(error)) | Err(error) => Err(one_line(&error)),
        };
        {
            let mut shared = lock(&self.shared);
            if shared.question != self.question {
                return;
            }
            shared.state = match found {
                Ok(found) => {
                    shared.found = Arc::new(found);
                    State::Found
                }
                Err(trouble) => {
                    shared.trouble = trouble;
                    State::Failed
                }
            };
        }
        (self.wake)();
    }
}

/// Whether a plugin that names these servers can ask this address. `*.example.com` is for all that is
/// below `example.com`.
fn is_allowed(address: &Uri, servers: &[String]) -> bool {
    let (Some(host), Some(authority)) = (address.host(), address.authority()) else {
        return false;
    };
    // Tests never use the Internet.
    if cfg!(test) && host == "127.0.0.1" {
        return true;
    }
    let is_plain =
        !authority.as_str().contains('@') && matches!(address.port_u16(), None | Some(443));
    let host = host.to_ascii_lowercase();
    let mut servers = servers.iter();
    let is_named = servers.any(|server| match server.strip_prefix('*') {
        Some(domain) => {
            domain.starts_with('.') && host.len() > domain.len() && host.ends_with(domain)
        }
        None => host == *server,
    });
    address.scheme_str() == Some("https") && is_plain && is_named
}

/// The first good answer of the addresses, or else the last one.
fn fetch(request: Request, servers: &[String]) -> (Head, Vec<u8>) {
    let mut last = (Head::default(), Vec::new());
    let addresses = request.addresses.iter();
    let addresses = addresses.filter_map(|address| address.parse::<Uri>().ok());
    let mut addresses: Vec<_> = addresses.filter(|a| is_allowed(a, servers)).collect();
    // To share the work between them.
    shuffle(&mut addresses);
    for address in addresses.into_iter().take(ATTEMPTS) {
        let Some(answer) = send(&request, address) else {
            continue;
        };
        let is_good = answer
            .0
            .status
            .is_some_and(|code| (200..300).contains(&code));
        last = answer;
        if is_good {
            break;
        }
    }
    last
}

/// `None` without an answer, or when the plugin asks for what it may not.
fn send(request: &Request, address: Uri) -> Option<(Head, Vec<u8>)> {
    let method = match request.method.as_str() {
        "" => "GET",
        method => METHODS.into_iter().find(|known| *known == method)?,
    };
    let mut ready = http::Request::builder().method(method).uri(address);
    for (name, value) in &request.headers {
        if RESERVED.contains(&name.to_ascii_lowercase().as_str()) {
            return None;
        }
        ready = ready.header(name, value);
    }
    let ready = ready.header("User-Agent", USER_AGENT);
    let agent: ureq::Agent = ureq::Agent::config_builder()
        .timeout_global(Some(TIMEOUT))
        // They could lead to a server that the plugin does not name.
        .max_redirects(0)
        .http_status_as_error(false)
        .allow_non_standard_methods(true)
        .build()
        .into();
    let mut response = if method == "GET" {
        agent.run(ready.body(()).ok()?).ok()?
    } else {
        agent.run(ready.body(&request.body).ok()?).ok()?
    };
    let headers = response.headers().iter();
    let headers = headers.filter(|(name, _)| *name != http::header::SET_COOKIE);
    let headers = headers.filter_map(|(name, value)| {
        Some((name.as_str().to_owned(), value.to_str().ok()?.to_owned()))
    });
    let head = Head {
        status: Some(response.status().as_u16()),
        headers: headers.collect(),
    };
    let body = response.body_mut().with_config().limit(LARGEST);
    Some((head, body.read_to_vec().ok()?))
}

#[cfg(test)]
mod tests;
