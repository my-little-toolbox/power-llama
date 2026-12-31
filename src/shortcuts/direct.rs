//! Keys that the system gives at once: on X11, Windows and macOS.

use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use global_hotkey::hotkey::{Code, HotKey, Modifiers};
use global_hotkey::{GlobalHotKeyEvent, GlobalHotKeyManager, HotKeyState};

use super::keys::Keys;
use super::{Deed, Shared};
use crate::media::Order;

/// Who receives the keys. The library only takes one answer for the whole life of the program, while the
/// user may turn the shortcuts off, then on.
static LISTENER: Mutex<Option<Listener>> = Mutex::new(None);

struct Listener {
    orders: Vec<(u32, Order)>,
    shared: Arc<Shared>,
}

fn listener() -> MutexGuard<'static, Option<Listener>> {
    LISTENER.lock().unwrap_or_else(PoisonError::into_inner)
}

pub struct Keyboard {
    manager: Option<GlobalHotKeyManager>,
    registered: Vec<HotKey>,
    shared: Arc<Shared>,
}

impl Keyboard {
    pub fn new(wanted: &[(&'static Deed, Option<Keys>)], shared: Arc<Shared>) -> Self {
        GlobalHotKeyEvent::set_event_handler(Some(pressed));
        let mut keyboard = Self {
            manager: GlobalHotKeyManager::new().ok(),
            registered: Vec::new(),
            shared,
        };
        keyboard.set(wanted);
        keyboard
    }

    pub fn set(&mut self, wanted: &[(&'static Deed, Option<Keys>)]) {
        self.give_back();
        let mut answer = self.shared.answer();
        answer.taken.clear();
        let Some(manager) = &self.manager else {
            answer.refused = true;
            return;
        };
        let mut orders = Vec::new();
        for (deed, keys) in wanted {
            // Held down, the keys of the volume go on.
            let repeat = matches!(deed.order, Order::VolumeBy(_) | Order::SeekBy(_));
            let Some(key) = keys.and_then(|keys| hot_key(keys, repeat)) else {
                continue;
            };
            if manager.register(key).is_ok() {
                self.registered.push(key);
                orders.push((key.id(), deed.order.clone()));
            } else {
                answer.taken.push(deed.id);
            }
        }
        let shared = self.shared.clone();
        *listener() = Some(Listener { orders, shared });
    }

    fn give_back(&mut self) {
        *listener() = None;
        for key in self.registered.drain(..) {
            if let Some(manager) = &self.manager {
                let _ = manager.unregister(key);
            }
        }
    }
}

impl Drop for Keyboard {
    fn drop(&mut self) {
        self.give_back();
    }
}

fn hot_key(keys: Keys, repeat: bool) -> Option<HotKey> {
    let held = keys.modifiers;
    let mut modifiers = Modifiers::empty();
    modifiers.set(Modifiers::CONTROL, held.ctrl);
    modifiers.set(Modifiers::ALT, held.alt);
    modifiers.set(Modifiers::SHIFT, held.shift);
    modifiers.set(Modifiers::META, held.logo);
    let code: Code = keys.code().parse().ok()?;
    Some(HotKey::new_with_repeat(Some(modifiers), code, repeat))
}

fn pressed(event: GlobalHotKeyEvent) {
    if event.state() == HotKeyState::Pressed
        && let Some(listener) = &*listener()
        && let Some((_, order)) = listener.orders.iter().find(|(id, _)| *id == event.id())
    {
        (listener.shared.send)(Some(order.clone()));
    }
}

#[cfg(test)]
mod tests {
    use super::super::{DEEDS, Settings};
    use super::*;

    #[test]
    fn the_library_knows_the_keys() {
        for deed in &DEEDS {
            if let Some(keys) = Settings::default().keys(deed) {
                assert!(hot_key(keys, false).is_some(), "{keys}");
            }
        }
        for text in ["Ctrl+1", "Alt+Z", "F12", "Ctrl+Equals", "Super+Space"] {
            assert!(hot_key(text.parse().unwrap(), true).is_some(), "{text}");
        }
    }
}
