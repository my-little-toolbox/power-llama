//! The global shortcuts: what they do here, and their page in the preferences.

use eframe::egui::{self, Event, Key, Modifiers, ScrollArea, Vec2};

use super::App;
use super::command::Command;
use super::window::{self, Look};
use crate::shortcuts::keys::{self, Keys};
use crate::shortcuts::{Answer, DEEDS, Shortcuts};

/// Of the names of what they do, and of their keys, at least.
const NAMES: f32 = 150.0;
const KEYS: f32 = 160.0;
const ROW: f32 = 20.0;

impl App {
    pub(super) fn update_shortcuts(&mut self, ctx: &egui::Context) {
        // The keys that are being chosen must reach the window.
        let choosing = self.preferences.as_ref().is_some_and(|p| p.is_choosing());
        if !self.config.shortcuts.on || choosing {
            self.shortcuts = None;
            return;
        }
        let settings = &self.config.shortcuts;
        let i18n = &self.i18n;
        let shortcuts = self.shortcuts.get_or_insert_with(|| {
            let wake = ctx.clone();
            let text = |deed: &crate::shortcuts::Deed| i18n.text(&text_of(deed.id));
            let wayland = self.config.system_places;
            Shortcuts::new(settings.clone(), wayland, text, move || {
                wake.request_repaint()
            })
        });
        shortcuts.update(settings);
        let orders: Vec<_> = std::iter::from_fn(|| shortcuts.next()).collect();
        for order in orders {
            self.obey(ctx, order);
        }
    }

    /// `choosing`: the one whose keys are being chosen.
    pub(super) fn shortcuts_page(
        &self,
        ui: &mut egui::Ui,
        look: &Look,
        choosing: &mut Option<&'static str>,
        commands: &mut Vec<Command>,
    ) {
        let text = |key: &str| self.i18n.text(key);
        let settings = &self.config.shortcuts;
        let mut on = settings.on;
        if ui.checkbox(&mut on, text("prefs-shortcuts-on")).changed() {
            commands.push(Command::ToggleShortcuts);
        }
        if !settings.on {
            *choosing = None;
        }
        let answer = self.shortcuts.as_ref().map(Shortcuts::answer);
        let answer = answer.unwrap_or_default();
        let wayland = self.config.system_places;
        if answer.refused {
            ui.label(text("prefs-shortcuts-refused"));
            return;
        }
        if let Some(id) = *choosing
            && let Some(keys) = ui.input_mut(pressed)
        {
            *choosing = None;
            match keys {
                Pressed::Keys(keys) => commands.push(Command::SetShortcut(id, Some(keys))),
                Pressed::None => commands.push(Command::SetShortcut(id, None)),
                Pressed::Cancel => {}
            }
        }
        ui.add_enabled_ui(settings.on, |ui| {
            ui.label(text(if wayland {
                "prefs-shortcuts-wayland"
            } else {
                "prefs-shortcuts-help"
            }));
            if wayland && look.button(ui, &text("prefs-shortcuts-configure")) {
                commands.push(Command::ConfigureShortcuts);
            }
        });
        let names = DEEDS.iter().map(|deed| text(&text_of(deed.id)));
        let names = window::widest(ui, names).max(NAMES);
        let states = ["prefs-shortcuts-press", "prefs-shortcuts-none"].map(text);
        let padding = 2.0 * ui.spacing().button_padding.x;
        let keys_width = (window::widest(ui, states) + padding).max(KEYS);
        ScrollArea::vertical().auto_shrink(false).show(ui, |ui| {
            // Inside, for the list to scroll even then.
            if !settings.on {
                ui.disable();
            }
            ui.spacing_mut().item_spacing.y = 3.0;
            for deed in &DEEDS {
                ui.horizontal(|ui| {
                    cell(ui, names, &text(&text_of(deed.id)));
                    if wayland {
                        let keys = answer.chosen.get(deed.id);
                        cell(ui, keys_width, keys.map_or("", String::as_str));
                        return;
                    }
                    let chosen = *choosing == Some(deed.id);
                    let keys = settings.keys(deed).map(|keys| keys.to_string());
                    let name = match keys {
                        _ if chosen => text("prefs-shortcuts-press"),
                        Some(keys) => keys,
                        None => text("prefs-shortcuts-none"),
                    };
                    let button = egui::Button::new(name).selected(chosen).truncate();
                    if ui.add_sized(Vec2::new(keys_width, ROW), button).clicked() {
                        *choosing = (!chosen).then_some(deed.id);
                    }
                    if is_taken(&answer, deed.id) {
                        ui.label(text("prefs-shortcuts-taken"));
                    }
                });
            }
        });
    }
}

fn is_taken(answer: &Answer, id: &str) -> bool {
    answer.taken.contains(&id)
}

fn text_of(id: &str) -> String {
    format!("prefs-shortcut-{id}")
}

fn cell(ui: &mut egui::Ui, width: f32, text: &str) {
    window::cell(ui, width, ROW, text);
}

#[derive(Debug, PartialEq)]
enum Pressed {
    Keys(Keys),
    None,
    Cancel,
}

/// The first keys that can be a shortcut. All of them are taken away from the window.
fn pressed(input: &mut egui::InputState) -> Option<Pressed> {
    let mut found = None;
    input.events.retain(|event| {
        let Event::Key {
            key,
            pressed: true,
            modifiers,
            ..
        } = event
        else {
            return true;
        };
        found = found.take().or_else(|| choice(*key, *modifiers));
        false
    });
    found
}

fn choice(key: Key, held: Modifiers) -> Option<Pressed> {
    match key {
        Key::Escape => return Some(Pressed::Cancel),
        Key::Backspace | Key::Delete if held.is_none() => return Some(Pressed::None),
        _ => {}
    }
    let modifiers = keys::Modifiers {
        ctrl: held.ctrl,
        alt: held.alt,
        shift: held.shift,
        logo: held.mac_cmd,
    };
    Keys::new(modifiers, key.name()).map(Pressed::Keys)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keys_are_chosen_by_pressing_them() {
        let both = Modifiers::CTRL | Modifiers::ALT;
        let keys = |text: &str| Some(Pressed::Keys(text.parse().unwrap()));
        assert_eq!(choice(Key::PageDown, both), keys("Ctrl+Alt+PageDown"));
        assert_eq!(choice(Key::ArrowUp, both), keys("Ctrl+Alt+Up"));
        assert_eq!(choice(Key::Num3, Modifiers::ALT), keys("Alt+3"));
        assert_eq!(choice(Key::F5, Modifiers::NONE), keys("F5"));
        assert_eq!(choice(Key::A, Modifiers::NONE), None);
        assert_eq!(choice(Key::Delete, Modifiers::NONE), Some(Pressed::None));
        assert_eq!(choice(Key::Escape, both), Some(Pressed::Cancel));
    }

    #[test]
    fn the_first_keys_are_those_of_the_interface() {
        for deed in &DEEDS {
            let text = crate::shortcuts::Settings::default().keys(deed);
            let Some(text) = text.map(|keys| keys.to_string()) else {
                continue;
            };
            let name = text.rsplit('+').next().unwrap();
            assert_eq!(Key::from_name(name).map(Key::name), Some(name));
        }
    }
}
