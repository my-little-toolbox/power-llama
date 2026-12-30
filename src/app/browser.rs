//! The skin browser: a list of the skins, applied as the selection moves.

use std::path::{Path, PathBuf};

use eframe::egui::{self, Key, Vec2};

use super::App;
use super::command::Command;
use super::files::Request;
use super::window::{self, Window};
use crate::playlist::shuffle;

const SIZE: Vec2 = Vec2::new(320.0, 300.0);
/// Rows for the keys Page Up and Page Down.
const PAGE: usize = 10;

pub struct Browser {
    window: Window,
    /// `None`: the skin of Power Llama.
    skins: Vec<(String, Option<PathBuf>)>,
    selected: usize,
    /// The skin when the selection was last set: something else may change it.
    applied: Option<PathBuf>,
    /// The skin to remove, until this is confirmed.
    removing: Option<PathBuf>,
    /// Shows the selection again after it moved.
    reveal: bool,
}

impl Browser {
    fn select(&mut self, path: Option<&Path>) {
        let index = self.skins.iter().position(|(_, p)| p.as_deref() == path);
        self.selected = index.unwrap_or(self.selected).min(self.skins.len() - 1);
        self.applied = path.map(Path::to_owned);
        self.reveal = true;
    }
}

/// Where a key leads in a list of `count` rows.
pub(super) fn moved(key: Key, selected: usize, count: usize) -> Option<usize> {
    let target = match key {
        Key::ArrowUp => selected.saturating_sub(1),
        Key::ArrowDown => selected + 1,
        Key::PageUp => selected.saturating_sub(PAGE),
        Key::PageDown => selected + PAGE,
        Key::Home => 0,
        Key::End => count,
        _ => return None,
    };
    Some(target.min(count.checked_sub(1)?)).filter(|target| *target != selected)
}

impl App {
    fn skins(&self) -> Vec<(String, Option<PathBuf>)> {
        let default = (self.i18n.text("menu-skin-default"), None);
        let installed = self.folders.installed_skins().into_iter();
        std::iter::once(default)
            .chain(installed.map(|(name, path)| (name, Some(path))))
            .collect()
    }

    pub(super) fn open_browser(&mut self) {
        let mut browser = Browser {
            window: Window::default(),
            skins: self.skins(),
            selected: 0,
            applied: None,
            removing: None,
            reveal: true,
        };
        browser.select(self.config.skin.as_deref());
        self.browser = Some(browser);
    }

    /// Another skin than the current one.
    pub(super) fn load_random_skin(&mut self) {
        let mut skins = self.folders.installed_skins();
        skins.retain(|(_, path)| self.config.skin.as_ref() != Some(path));
        shuffle(&mut skins);
        if let Some((_, path)) = skins.first() {
            self.load_skin(path);
        }
    }

    pub(super) fn show_browser(&mut self, ctx: &egui::Context) {
        let Some(mut browser) = self.browser.take() else {
            return;
        };
        if browser.applied != self.config.skin {
            // One that was just installed is not in the list yet.
            browser.skins = self.skins();
            browser.select(self.config.skin.as_deref());
        }
        let look = self.look(ctx);
        let title = self.i18n.text("skins-title");
        let mut window = std::mem::take(&mut browser.window);
        let mut commands = Vec::new();
        let frame = ("skins", title.as_str(), SIZE);
        let open = window::show(ctx, &self.skin, &look, &mut window, frame, |ui| {
            // The buttons, the check box, and the spaces between them.
            let below = look.button_height(ui) + ui.spacing().interact_size.y + 24.0;
            let mut list = ui.available_rect_before_wrap();
            list.max.y -= below;
            let (count, selected) = (browser.skins.len(), browser.selected);
            let name = |row: usize| browser.skins[row].0.clone();
            let clicked = look.list(ui, list, count, selected, &mut browser.reveal, name);
            let clicked = clicked.map(|(row, _)| row);
            let pressed = ui.input(|input| {
                let keys = input.events.iter().filter_map(|event| match event {
                    egui::Event::Key {
                        key, pressed: true, ..
                    } => Some(*key),
                    _ => None,
                });
                keys.fold(None, |target, key| {
                    moved(key, target.unwrap_or(browser.selected), count).or(target)
                })
            });
            if let Some(target) = clicked.or(pressed)
                && target != browser.selected
            {
                browser.selected = target;
                browser.reveal = pressed.is_some();
                browser.removing = None;
                commands.push(Command::SetSkin(browser.skins[target].1.clone()));
            }

            ui.add_space(8.0);
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 6.0;
                if look.button(ui, &self.i18n.text("menu-skin-load")) {
                    commands.push(Command::Ask(Request::LoadSkin));
                }
                if look.button(ui, &self.i18n.text("menu-skin-random")) {
                    commands.push(Command::RandomSkin);
                }
                // A folder is not removed: it may be the work of someone who makes a skin.
                let current = browser.skins[browser.selected].1.clone();
                let removable = current.filter(|path| {
                    path.is_file() && path.parent() == Some(self.folders.skins().as_path())
                });
                if let Some(path) = removable {
                    let sure = browser.removing.as_ref() == Some(&path);
                    let key = if sure {
                        "skins-remove-sure"
                    } else {
                        "skins-remove"
                    };
                    if look.button(ui, &self.i18n.text(key)) {
                        if sure {
                            commands.push(Command::RemoveSkin(path));
                            browser.removing = None;
                        } else {
                            browser.removing = Some(path);
                        }
                    }
                }
            });
            ui.add_space(4.0);
            let mut random = self.config.random_skin;
            let label = self.i18n.text("skins-random-on-play");
            if ui.checkbox(&mut random, label).changed() {
                commands.push(Command::ToggleRandomSkin);
            }
        });
        browser.window = window;
        if open {
            self.browser = Some(browser);
        }
        for command in commands {
            let moves = matches!(command, Command::SetSkin(_));
            self.execute(ctx, command);
            if moves && let Some(browser) = &mut self.browser {
                // Even when the skin cannot be read: the selection stays there to go on.
                browser.applied = self.config.skin.clone();
            }
            ctx.request_repaint();
        }
    }

    pub(super) fn remove_skin(&mut self, ctx: &egui::Context, path: &Path) {
        let skins = self.skins();
        let index = skins.iter().position(|(_, p)| p.as_deref() == Some(path));
        if let Err(e) = std::fs::remove_file(path) {
            self.report(Err(e));
            return;
        }
        // The next one takes its place, or else the one before.
        let next = index.and_then(|i| skins.get(i + 1).or(skins.get(i.checked_sub(1)?)));
        if self.config.skin.as_deref() == Some(path) {
            let next = next.and_then(|(_, path)| path.clone());
            self.execute(ctx, Command::SetSkin(next));
        }
        let skins = self.skins();
        if let Some(browser) = &mut self.browser {
            browser.skins = skins;
            browser.select(self.config.skin.as_deref());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keys_move_the_selection() {
        assert_eq!(moved(Key::ArrowDown, 0, 3), Some(1));
        assert_eq!(moved(Key::ArrowDown, 2, 3), None);
        assert_eq!(moved(Key::ArrowUp, 0, 3), None);
        assert_eq!(moved(Key::PageDown, 1, 30), Some(11));
        assert_eq!(moved(Key::End, 0, 30), Some(29));
        assert_eq!(moved(Key::A, 0, 30), None);
    }
}
