//! Global shortcuts: keys that drive the player while another program has the focus.

mod direct;
pub mod keys;
#[cfg(target_os = "linux")]
mod portal;

use std::collections::BTreeMap;
use std::sync::mpsc::{Receiver, channel};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use serde::{Deserialize, Serialize};

use crate::instance::Action;
use crate::media::Order;
use keys::Keys;

const VOLUME: f32 = 0.04;
/// In seconds.
const STEP: f32 = 5.0;

/// What a shortcut does.
#[derive(Debug, PartialEq)]
pub struct Deed {
    /// In the settings, and the end of the key of its text.
    pub id: &'static str,
    pub order: Order,
    keys: &'static str,
}

const fn deed(id: &'static str, order: Order, keys: &'static str) -> Deed {
    Deed { id, order, keys }
}

pub static DEEDS: [Deed; 11] = [
    deed("play", Order::Act(Action::Play), "Ctrl+Alt+Insert"),
    deed("pause", Order::Act(Action::PlayPause), "Ctrl+Alt+Home"),
    deed("stop", Order::Act(Action::Stop), "Ctrl+Alt+End"),
    deed("previous", Order::Act(Action::Previous), "Ctrl+Alt+PageUp"),
    deed("next", Order::Act(Action::Next), "Ctrl+Alt+PageDown"),
    deed("louder", Order::VolumeBy(VOLUME), "Ctrl+Alt+Up"),
    deed("quieter", Order::VolumeBy(-VOLUME), "Ctrl+Alt+Down"),
    deed("forward", Order::SeekBy(STEP), "Ctrl+Alt+Right"),
    deed("back", Order::SeekBy(-STEP), "Ctrl+Alt+Left"),
    deed("show", Order::ShowOrHide, ""),
    deed("quit", Order::Quit, ""),
];

/// The settings.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    pub on: bool,
    /// Those that the user changed: empty for none.
    pub keys: BTreeMap<String, String>,
}

impl Settings {
    pub fn keys(&self, deed: &Deed) -> Option<Keys> {
        let changed = self.keys.get(deed.id).map(String::as_str);
        changed.unwrap_or(deed.keys).parse().ok()
    }

    /// The same keys only do one thing.
    pub fn set(&mut self, id: &str, keys: Option<Keys>) {
        if let Some(keys) = keys {
            for other in &DEEDS {
                if self.keys(other) == Some(keys) {
                    self.keys.insert(other.id.to_owned(), String::new());
                }
            }
        }
        let text = keys.map(|keys| keys.to_string()).unwrap_or_default();
        self.keys.insert(id.to_owned(), text);
    }

    fn wanted(&self) -> Vec<(&'static Deed, Option<Keys>)> {
        DEEDS.iter().map(|deed| (deed, self.keys(deed))).collect()
    }
}

/// What the system answers.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Answer {
    /// This desktop has no global shortcuts for programs.
    pub refused: bool,
    /// Those that another program has.
    pub taken: Vec<&'static str>,
    /// On Wayland, the desktop chooses the keys, and says which ones, in its own words.
    pub chosen: BTreeMap<String, String>,
}

/// Shared with the thread that receives the keys.
struct Shared {
    answer: Mutex<Answer>,
    send: Box<dyn Fn(Option<Order>) + Send + Sync>,
}

impl Shared {
    fn answer(&self) -> MutexGuard<'_, Answer> {
        self.answer.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

enum System {
    Direct(direct::Keyboard),
    #[cfg(target_os = "linux")]
    Portal(portal::Session),
}

/// The keys are given back with it.
pub struct Shortcuts {
    orders: Receiver<Order>,
    shared: Arc<Shared>,
    settings: Settings,
    system: System,
}

impl Shortcuts {
    /// From the thread of the windows. `wayland`: only the desktop can give keys there. `text`: what a
    /// deed does. `wake` is called when there is something new, from any thread.
    pub fn new(
        settings: Settings,
        wayland: bool,
        text: impl Fn(&Deed) -> String,
        wake: impl Fn() + Send + Sync + 'static,
    ) -> Self {
        let (sender, orders) = channel();
        let shared = Arc::new(Shared {
            answer: Mutex::default(),
            send: Box::new(move |order| {
                if let Some(order) = order {
                    let _ = sender.send(order);
                }
                wake();
            }),
        });
        let wanted = settings.wanted();
        #[cfg(target_os = "linux")]
        let system = if wayland {
            let wanted = wanted.into_iter();
            let wanted = wanted.map(|(deed, keys)| (deed, text(deed), keys));
            System::Portal(portal::Session::new(wanted.collect(), shared.clone()))
        } else {
            System::Direct(direct::Keyboard::new(&wanted, shared.clone()))
        };
        #[cfg(not(target_os = "linux"))]
        let system = {
            let _ = (wayland, text);
            System::Direct(direct::Keyboard::new(&wanted, shared.clone()))
        };
        Self {
            orders,
            shared,
            settings,
            system,
        }
    }

    pub fn next(&self) -> Option<Order> {
        self.orders.try_recv().ok()
    }

    pub fn answer(&self) -> Answer {
        self.shared.answer().clone()
    }

    /// To call often: it only does something for what changes. On Wayland, the desktop has the last
    /// word: it only hears of our keys the first time.
    pub fn update(&mut self, settings: &Settings) {
        if self.settings != *settings {
            self.settings = settings.clone();
            match &mut self.system {
                System::Direct(keyboard) => keyboard.set(&settings.wanted()),
                #[cfg(target_os = "linux")]
                System::Portal(_) => {}
            }
        }
    }

    /// Opens the settings of the desktop, on Wayland.
    pub fn configure(&self) {
        #[cfg(target_os = "linux")]
        if let System::Portal(session) = &self.system {
            session.configure();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_first_keys_are_all_different() {
        let settings = Settings::default();
        let mut found = Vec::new();
        for deed in &DEEDS {
            let keys = settings.keys(deed);
            assert_eq!(keys.is_none(), deed.keys.is_empty(), "{}", deed.id);
            assert!(keys.is_none() || !found.contains(&keys), "{}", deed.id);
            found.push(keys);
        }
    }

    #[test]
    fn keys_only_do_one_thing() {
        let mut settings = Settings::default();
        let deed = |id: &str| DEEDS.iter().find(|deed| deed.id == id).unwrap();
        let next = settings.keys(deed("next"));
        settings.set("show", next);
        assert_eq!(settings.keys(deed("show")), next);
        assert_eq!(settings.keys(deed("next")), None);
        settings.set("show", None);
        assert_eq!(settings.keys(deed("show")), None);
        assert!(settings.keys(deed("play")).is_some());
        settings.keys.insert("play".into(), "nonsense".into());
        assert_eq!(settings.keys(deed("play")), None);
    }
}
