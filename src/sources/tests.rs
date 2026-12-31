use std::io::{BufRead as _, BufReader, Read as _, Write as _};
use std::net::TcpListener;
use std::sync::mpsc::channel;

use serde_json::json;

use super::*;
use crate::plugins::Plugins;
use crate::plugins::tests::{folder, pack};

/// Answers one request after the other, and gives what was asked.
fn serve(answers: Vec<(&'static str, String)>) -> (String, std::thread::JoinHandle<Vec<String>>) {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let server = format!("http://{}", listener.local_addr().unwrap());
    let thread = std::thread::spawn(move || {
        let mut asked = Vec::new();
        for (status, body) in answers {
            let mut socket = BufReader::new(listener.accept().unwrap().0);
            let mut request = String::new();
            while !request.ends_with("\r\n\r\n") {
                socket.read_line(&mut request).unwrap();
            }
            let lower = request.to_lowercase();
            if let Some((_, rest)) = lower.split_once("content-length: ") {
                let length = rest.lines().next().unwrap().parse().unwrap();
                let mut body = vec![0; length];
                socket.read_exact(&mut body).unwrap();
                request += &String::from_utf8(body).unwrap();
            }
            let length = body.len();
            let answer = format!(
                "HTTP/1.1 {status}\r\nContent-Length: {length}\r\nSet-Cookie: a=b\r\nX-Next: 2\r\n\
                 Connection: close\r\n\r\n{body}"
            );
            socket.get_mut().write_all(answer.as_bytes()).unwrap();
            asked.push(request);
        }
        asked
    });
    (server, thread)
}

fn get(addresses: &[String]) -> Request {
    Request {
        addresses: addresses.to_vec(),
        ..Request::default()
    }
}

#[test]
fn only_asks_the_servers_of_the_plugin() {
    let servers = ["example.com", "*.radio.example"].map(str::to_owned);
    let allowed = |address: &str| is_allowed(&address.parse().unwrap(), &servers);
    for address in [
        "https://example.com/a?b",
        "https://EXAMPLE.com:443/",
        "https://a.radio.example/",
        "https://a.b.radio.example/",
    ] {
        assert!(allowed(address), "{address}");
    }
    for address in [
        "http://example.com/",
        "https://a.example.com/",
        "https://radio.example/",
        "https://myradio.example/",
        "https://example.com.other/",
        "https://example.com@other.net/",
        "https://me@example.com/",
        "https://example.com:8443/",
        "/a",
    ] {
        assert!(!allowed(address), "{address}");
    }
    // Nothing is sent.
    let request = get(&["https://other.example/".to_owned(), "not one".to_owned()]);
    assert_eq!(fetch(request, &servers), (Head::default(), Vec::new()));
}

#[test]
fn asks_the_next_server_when_one_fails() {
    let (server, thread) = serve(vec![
        ("500 Error", String::new()),
        ("200 OK", "[]".to_owned()),
    ]);
    let address = format!("{server}/a?name=%C3%A9");
    let (head, body) = fetch(get(&[address.clone(), address]), &[]);
    assert_eq!((head.status, &body[..]), (Some(200), &b"[]"[..]));
    assert_eq!(head.headers.get("x-next").map(String::as_str), Some("2"));
    assert!(!head.headers.contains_key("set-cookie"));
    assert!(thread.join().unwrap()[1].starts_with("GET /a?name=%C3%A9 "));
}

#[test]
fn sends_what_other_services_need() {
    let (server, thread) = serve(vec![("207 Multi-Status", "<a/>".to_owned())]);
    let mut request = get(&[format!("{server}/music/")]);
    request.method = "PROPFIND".to_owned();
    request.headers = [("Depth".to_owned(), "1".to_owned())].into();
    request.body = "<propfind/>".to_owned();
    let (head, body) = fetch(request.clone(), &[]);
    assert_eq!((head.status, &body[..]), (Some(207), &b"<a/>"[..]));
    let asked = thread.join().unwrap().remove(0);
    assert!(asked.starts_with("PROPFIND /music/ "), "{asked}");
    assert!(asked.to_lowercase().contains("\r\ndepth: 1\r\n"), "{asked}");
    assert!(asked.ends_with("\r\n\r\n<propfind/>"), "{asked}");

    for (method, header) in [("DELETE", "Depth"), ("GET", "Authorization")] {
        request.method = method.to_owned();
        request.headers = [(header.to_owned(), "1".to_owned())].into();
        // Nobody listens any more: it would be the same if it was sent, but not for `send`.
        assert!(send(&request, server.parse().unwrap()).is_none());
    }
}

#[test]
fn does_not_follow_to_another_server() {
    let (server, thread) = serve(vec![(
        "302 Found\r\nLocation: http://127.0.0.1:9/",
        String::new(),
    )]);
    assert_eq!(fetch(get(&[server]), &[]).0.status, Some(302));
    thread.join().unwrap();
}

/// A plugin whose replies are texts: `ask` to a question with a folder or not, `answer` to an answer.
fn plugin(name: &str, first: &str, below: &str, answer: &str) -> (PathBuf, Arc<Plugin>) {
    let data = |text: &str| text.replace('\\', "\\\\").replace('"', "\\\"");
    let reply = |place: usize, text: &str| {
        format!(
            "(i64.or (i64.shl (i64.const {place}) (i64.const 32)) (i64.const {}))",
            text.len()
        )
    };
    // The folder is `null` or a name: the last letter before the end of the question tells.
    let code = format!(
        r#"(module (memory (export "memory") 1)
            (data (i32.const 1000) "{}") (data (i32.const 3000) "{}") (data (i32.const 5000) "{}")
            (func (export "power_alloc") (param i32) (result i32) (i32.const 20000))
            (func (export "power_ask") (param i32 i32) (result i64)
                (if (result i64) (i32.eq (i32.const 108)
                        (i32.load8_u (i32.add (local.get 0) (i32.sub (local.get 1) (i32.const 2)))))
                    (then {}) (else {})))
            (func (export "power_answer") (param i32 i32 i32 i32) (result i64) {}))"#,
        data(first),
        data(below),
        data(answer),
        reply(1000, first),
        reply(3000, below),
        reply(5000, answer),
    );
    let texts = json!({ "name": "Musique", "description": "Des sons" });
    let description = json!({
        "id": "music", "kind": "sources", "name": "Music", "description": "Sounds", "version": "1.0.0",
        "interface": 3, "license": "MIT", "servers": ["example.com"], "translations": { "fr": texts },
    });
    let layout = json!({ "filters": [{ "id": "genre", "choices": ["pop", "rock"] }],
                         "link": { "name": "Page", "address": "file:///etc" } });
    let bytes = pack(&[
        ("plugin.json", description.to_string().as_bytes()),
        ("source.wasm", code.as_bytes()),
        ("source.json", layout.to_string().as_bytes()),
        (
            "texts/en.json",
            br#"{"title":"Music","genre":"All genres"}"#,
        ),
        ("texts/fr.json", br#"{"title":"Musique"}"#),
    ]);
    let folder = folder(&format!("source-{name}"));
    let plugins = Plugins::new(folder.clone(), || ());
    plugins.add(&bytes).unwrap();
    (folder, plugins.installed().remove(0))
}

fn item(id: &str, folder: bool) -> serde_json::Value {
    json!({ "id": id, "name": id, "address": format!("https://a/{id}"), "folder": folder })
}

#[test]
fn reads_what_the_window_needs() {
    let (folder, plugin) = plugin("layout", "{}", "{}", "{}");
    let layout = Layout::read(&plugin);
    assert_eq!(layout.link, None);
    let choices = |list: &[(&str, &str)]| -> Choices {
        let list = list.iter();
        list.map(|(id, choice)| ((*id).to_owned(), (*choice).to_owned()))
            .collect()
    };
    let kept = layout.known(choices(&[("genre", "rock"), ("country", "FR")]));
    assert_eq!(kept, choices(&[("genre", "rock")]));
    assert_eq!(layout.known(choices(&[("genre", "noise")])), Choices::new());
    let french = texts(&plugin, "fr-FR");
    assert_eq!(french.get("title"), Some("Musique"));
    assert_eq!(french.get("genre"), Some("All genres"));
    assert_eq!(texts(&plugin, "ja").get("title"), Some("Music"));
    assert_eq!(french.get("search"), None);
    let _ = std::fs::remove_dir_all(&folder);
}

fn ask(session: &Session, woken: &Receiver<()>, folder: Option<&str>) -> (State, Vec<Found>) {
    session.ask(Question {
        folder: folder.map(str::to_owned),
        ..Question::default()
    });
    woken.recv_timeout(Duration::from_secs(20)).unwrap();
    let (state, found) = session.found();
    (state, found.to_vec())
}

fn session(plugin: Arc<Plugin>) -> (Session, Receiver<()>) {
    let (sender, woken) = channel();
    let session = Session::new(plugin, move || _ = sender.send(()));
    (session, woken)
}

#[test]
fn finds_things_with_requests() {
    let (server, thread) = serve(vec![("200 OK", "[]".to_owned())]);
    let request = json!({ "request": { "addresses": [server] } }).to_string();
    let mut nameless = item("c", false);
    nameless["name"] = json!(" \n");
    let mut elsewhere = item("d", false);
    elsewhere["address"] = json!("file:///etc/passwd");
    let items = json!({ "items": [item("a\n b", false), nameless, elsewhere, item("e", true)] });
    let (folder, plugin) = plugin(
        "requests",
        &request,
        "{\"error\":\"no\"}",
        &items.to_string(),
    );
    let (session, woken) = session(plugin);
    let (state, found) = ask(&session, &woken, None);
    assert_eq!(state, State::Found);
    let names: Vec<_> = found.iter().map(|item| item.name.as_str()).collect();
    assert_eq!(names, ["a b", "e"]);
    assert_eq!(thread.join().unwrap().len(), 1);
    // What was found stays.
    let (state, found) = ask(&session, &woken, Some("x"));
    assert_eq!(session.trouble(), "no");
    assert_eq!((state, found.len()), (State::Failed, 2));
    let _ = std::fs::remove_dir_all(&folder);
}

#[test]
fn stops_a_plugin_that_never_ends() {
    // Its server is not one that it names: each request fails at once.
    let request = r#"{"request":{"addresses":["https://other.example/"]}}"#;
    let (folder, plugin) = plugin("endless", request, "no reply", request);
    let (session, woken) = session(plugin);
    assert_eq!(ask(&session, &woken, None).0, State::Failed);
    assert_eq!(ask(&session, &woken, Some("x")).0, State::Failed);
    let _ = std::fs::remove_dir_all(&folder);
}

#[test]
fn takes_a_folder_with_those_below() {
    // Every folder has the same things, itself among them.
    let first = json!({ "items": [item("top", true)] }).to_string();
    let below = json!({ "items": [item("x", true), item("y", true), item("one", false)] });
    let (folder, plugin) = plugin("folders", &first, &below.to_string(), "{}");
    let (session, woken) = session(plugin);
    let (_, found) = ask(&session, &woken, None);
    session.gather(&found[0], true);
    woken.recv_timeout(Duration::from_secs(20)).unwrap();
    let gathered = session.take_gathered().unwrap();
    // The first folder, `x` and `y`, once each.
    assert_eq!(gathered.files.len(), 3);
    assert!(gathered.complete && gathered.plays && !session.is_gathering());
    let _ = std::fs::remove_dir_all(&folder);
}
