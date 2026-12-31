//! Keys that a Wayland desktop gives, through its portal: the user accepts them there.
//! <https://flatpak.github.io/xdg-desktop-portal/docs/doc-org.freedesktop.portal.GlobalShortcuts.html>

use std::collections::{BTreeMap, HashMap};
use std::sync::{Arc, Mutex, PoisonError};

use zbus::blocking::{Connection, Proxy, connection, proxy};
use zbus::proxy::CacheProperties;
use zbus::zvariant::{DynamicType, OwnedObjectPath, OwnedValue, Value};

use super::keys::Keys;
use super::{Deed, Shared};

const DESKTOP: &str = "org.freedesktop.portal.Desktop";
const PATH: &str = "/org/freedesktop/portal/desktop";
const SHORTCUTS: &str = "org.freedesktop.portal.GlobalShortcuts";
/// The name of the launcher.
const APP: &str = "power-llama";

type Wanted = Vec<(&'static Deed, String, Option<Keys>)>;
type Options = HashMap<&'static str, Value<'static>>;

#[derive(Default)]
struct Open {
    connection: Option<Connection>,
    session: Option<OwnedObjectPath>,
    /// The user turned the shortcuts off, maybe before the desktop answered.
    ended: bool,
}

/// The keys are given back with it.
pub struct Session(Arc<Mutex<Open>>);

impl Session {
    /// The desktop may ask the user: this happens in a thread.
    pub fn new(wanted: Wanted, shared: Arc<Shared>) -> Self {
        let open = Arc::new(Mutex::new(Open::default()));
        let session = open.clone();
        std::thread::spawn(move || {
            if serve(&wanted, &shared, &session).is_err() && !lock(&session).ended {
                shared.answer().refused = true;
                (shared.send)(None);
            }
        });
        Self(open)
    }

    /// Only recent desktops have this.
    pub fn configure(&self) {
        let open = lock(&self.0);
        if let (Some(connection), Some(session)) = (&open.connection, &open.session) {
            let (connection, session) = (connection.clone(), session.clone());
            std::thread::spawn(move || {
                let options = Options::new();
                let portal = portal(&connection, SHORTCUTS)?;
                portal.call_method("ConfigureShortcuts", &(session, "", options))
            });
        }
    }
}

impl Drop for Session {
    fn drop(&mut self) {
        let mut open = lock(&self.0);
        open.ended = true;
        if let Some(connection) = open.connection.take() {
            // The desktop ends the session of a program that leaves.
            std::thread::spawn(move || connection.close());
        }
    }
}

fn lock(open: &Mutex<Open>) -> std::sync::MutexGuard<'_, Open> {
    open.lock().unwrap_or_else(PoisonError::into_inner)
}

fn portal(connection: &Connection, interface: &'static str) -> zbus::Result<Proxy<'static>> {
    proxy::Builder::new(connection)
        .destination(DESKTOP)?
        .path(PATH)?
        .interface(interface)?
        .cache_properties(CacheProperties::No)
        .build()
}

fn serve(wanted: &Wanted, shared: &Shared, open: &Mutex<Open>) -> zbus::Result<()> {
    let connection = connection::Builder::session()?.build()?;
    {
        let mut open = lock(open);
        if open.ended {
            return Ok(());
        }
        open.connection = Some(connection.clone());
    }
    // Tells which program this is, outside of a sandbox. Old portals do without.
    let _ = portal(&connection, "org.freedesktop.host.portal.Registry")
        .and_then(|registry| registry.call_method("Register", &(APP, Options::new())));

    let portal = portal(&connection, SHORTCUTS)?;
    let mut options = Options::from([("session_handle_token", Value::from("power_llama"))]);
    options.insert("handle_token", Value::from("power_llama_1"));
    let answer = ask(&portal, "CreateSession", "power_llama_1", &(options,))?;
    let session = answer.get("session_handle").ok_or(zbus::Error::Failure(
        "the desktop gave no session".to_owned(),
    ))?;
    let session = OwnedObjectPath::try_from(<&str>::try_from(session)?)?;
    lock(open).session = Some(session.clone());

    // Before the shortcuts exist: none is missed.
    let events = portal.receive_all_signals()?;
    let list: Vec<(&str, Options)> = wanted
        .iter()
        .map(|(deed, text, keys)| {
            let mut details = Options::from([("description", Value::from(text.clone()))]);
            if let Some(keys) = keys {
                details.insert("preferred_trigger", Value::from(keys.trigger()));
            }
            (deed.id, details)
        })
        .collect();
    let options = Options::from([("handle_token", Value::from("power_llama_2"))]);
    let body = (&session, list, "", options);
    let answer = ask(&portal, "BindShortcuts", "power_llama_2", &body)?;
    if let Some(list) = answer.get("shortcuts") {
        shared.answer().chosen = chosen(list);
    }
    (shared.send)(None);

    for event in events {
        let header = event.header();
        let body = event.body();
        match header.member().map(|name| name.as_str()) {
            Some("Activated") => {
                type Activated = (OwnedObjectPath, String, u64, HashMap<String, OwnedValue>);
                let (of, id, ..): Activated = body.deserialize()?;
                let deed = wanted.iter().find(|(deed, ..)| deed.id == id);
                if let Some((deed, ..)) = deed.filter(|_| of == session) {
                    (shared.send)(Some(deed.order.clone()));
                }
            }
            Some("ShortcutsChanged") => {
                let (of, list): (OwnedObjectPath, OwnedValue) = match body.deserialize() {
                    Ok((of, list)) => {
                        let list: Vec<(String, HashMap<String, OwnedValue>)> = list;
                        (of, Value::from(list).try_into()?)
                    }
                    Err(_) => continue,
                };
                if of == session {
                    shared.answer().chosen = chosen(&list);
                    (shared.send)(None);
                }
            }
            _ => {}
        }
    }
    Ok(())
}

/// The name of each shortcut, and its keys, for the user to read.
fn chosen(list: &Value) -> BTreeMap<String, String> {
    let list = list.try_clone().ok();
    let list = list.and_then(|list| Vec::<(String, HashMap<String, Value>)>::try_from(list).ok());
    let keys = |details: &HashMap<String, Value>| match details.get("trigger_description") {
        Some(Value::Str(text)) => text.to_string(),
        _ => String::new(),
    };
    let list = list.unwrap_or_default().into_iter();
    list.map(|(id, details)| (id, keys(&details))).collect()
}

/// Calls a method whose answer comes later, once the user made a choice.
fn ask(
    portal: &Proxy,
    method: &str,
    token: &str,
    body: &(impl serde::Serialize + DynamicType),
) -> zbus::Result<HashMap<String, OwnedValue>> {
    let connection = portal.connection();
    let name = connection.unique_name().map(ToString::to_string);
    let name = name.unwrap_or_default().replace('.', "_");
    let path = format!("{PATH}/request/{}/{token}", name.trim_start_matches(':'));
    let request: Proxy = proxy::Builder::new(connection)
        .destination(DESKTOP)?
        .path(path)?
        .interface("org.freedesktop.portal.Request")?
        .cache_properties(CacheProperties::No)
        .build()?;
    // Listens first: the answer may come before the call returns.
    let mut answers = request.receive_signal("Response")?;
    portal.call_method(method, body)?;
    let failed = |why: &str| zbus::Error::Failure(why.to_owned());
    let answer = answers.next().ok_or_else(|| failed("no answer"))?;
    let (code, results): (u32, HashMap<String, OwnedValue>) = answer.body().deserialize()?;
    match code {
        0 => Ok(results),
        _ => Err(failed("the user or the desktop refused")),
    }
}
