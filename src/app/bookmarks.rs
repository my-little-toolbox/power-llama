//! The bookmarks: what the menu does with them, and their window.

use std::path::{Path, PathBuf};

use eframe::egui::{self, Key, Modifiers, Vec2};

use super::browser::moved;
use super::command::Command;
use super::dialogs::Paste;
use super::window::{self, Window};
use super::{App, Panel};
use crate::playlist::formats::Item;

const SIZE: Vec2 = Vec2::new(420.0, 300.0);

#[derive(Default)]
pub struct List {
    window: Window,
    /// `None`: the first one.
    selected: Option<PathBuf>,
    /// Its name, while one types.
    name: String,
    /// The bookmark that `name` is for.
    named: Option<PathBuf>,
    reveal: bool,
}

impl App {
    /// The selected lines when the playlist has the keyboard, or else what plays.
    pub(super) fn add_bookmarks(&mut self) {
        let selected = self.playlist.entries().iter();
        let selected = selected.filter(|entry| self.playlist.is_selected(entry.id));
        let mut items: Vec<Item> = Vec::new();
        if self.active == Panel::Playlist {
            items.extend(selected.map(Item::from));
        }
        if items.is_empty() {
            items.extend(self.playlist.current().map(Item::from));
        }
        let Some(first) = items.first().and_then(|item| item.title.clone()) else {
            return self.show(self.i18n.text("display-no-bookmark"));
        };
        let count = items.len();
        let mut added = 0;
        for item in items {
            added += usize::from(self.bookmarks.add(item));
        }
        if added > 0 && !self.save_bookmarks() {
            return;
        }
        let message = match (added, count) {
            (0, _) => self.i18n.text("display-bookmarked-before"),
            (1, 1) => self
                .i18n
                .format("display-bookmarked", &[("name", first.as_str())]),
            _ => {
                let count = added.to_string();
                self.i18n
                    .format("display-bookmarks-added", &[("count", &count)])
            }
        };
        self.show(message);
    }

    fn save_bookmarks(&mut self) -> bool {
        let result = self.bookmarks.save(&self.folders.bookmarks_file());
        let saved = result.is_ok();
        self.report(result);
        saved
    }

    /// `plays`: replaces the playlist and plays, or else is added to it.
    pub(super) fn open_bookmark(&mut self, path: &Path, plays: bool) {
        if let Some(index) = self.bookmarks.position(path) {
            let item = Item::from(&self.bookmarks.entries()[index]);
            self.open_item(item, plays);
        }
    }

    pub(super) fn remove_bookmark(&mut self, path: &Path) {
        self.bookmarks.remove(path);
        self.save_bookmarks();
    }

    pub(super) fn rename_bookmark(&mut self, path: &Path, name: &str) {
        self.bookmarks.rename(path, name);
        self.save_bookmarks();
    }

    pub(super) fn move_bookmark(&mut self, path: &Path, by: isize) {
        self.bookmarks.shift(path, by);
        self.save_bookmarks();
    }

    pub(super) fn open_bookmarks(&mut self) {
        self.bookmark_window = Some(List::default());
    }

    pub(super) fn show_bookmarks(&mut self, ctx: &egui::Context) {
        let Some(mut list) = self.bookmark_window.take() else {
            return;
        };
        let look = self.look(ctx);
        let text = |key: &str| self.i18n.text(key);
        let title = text("bookmarks-title");
        let frame = ("bookmarks", title.as_str(), SIZE);
        let entries = self.bookmarks.entries();
        let mut paste = Paste::new(ctx);
        let mut window = std::mem::take(&mut list.window);
        let mut commands = Vec::new();
        let open = window::show(ctx, &look, &mut window, frame, |ui| {
            paste.give(ui);
            let chosen = list.selected.as_ref();
            let row = chosen.and_then(|path| self.bookmarks.position(path));
            let mut row = row.unwrap_or(0);
            let path = |row: usize| entries.get(row).map(|entry| entry.path.clone());
            let typing = ui.ctx().memory(|memory| memory.focused().is_some());
            let mut play = false;
            ui.input_mut(|input| {
                for (key, by) in [(Key::ArrowUp, -1), (Key::ArrowDown, 1)] {
                    if input.consume_key(Modifiers::ALT, key)
                        && let Some(path) = path(row)
                    {
                        commands.push(Command::MoveBookmark(path, by));
                        list.reveal = true;
                    }
                }
                for key in [Key::ArrowUp, Key::ArrowDown, Key::PageUp, Key::PageDown] {
                    if input.consume_key(Modifiers::NONE, key)
                        && let Some(target) = moved(key, row, entries.len())
                    {
                        row = target;
                        list.reveal = true;
                    }
                }
                // In the field, this key ends the name.
                play = !typing && input.consume_key(Modifiers::NONE, Key::Enter);
            });
            let mut place = ui.available_rect_before_wrap();
            place.max.y -= look.button_height(ui) + ui.spacing().interact_size.y + 20.0;
            let name = |row: usize| entries[row].title.clone();
            let clicked = look.list(ui, place, entries.len(), row, &mut list.reveal, name);
            if let Some((clicked, double)) = clicked {
                row = clicked;
                play |= double;
            }
            list.selected = path(row);
            ui.add_space(6.0);
            let Some(entry) = entries.get(row) else {
                ui.label(text("bookmarks-none"));
                return;
            };
            ui.horizontal(|ui| {
                ui.label(text("bookmarks-name"));
                let field = egui::TextEdit::singleline(&mut list.name);
                let field = ui.add(field.desired_width(f32::INFINITY));
                // Also when another line was just chosen: the name is that of the line before.
                if field.lost_focus()
                    && let Some(named) = &list.named
                    && let Some(index) = self.bookmarks.position(named)
                    && entries[index].title != list.name
                {
                    commands.push(Command::RenameBookmark(named.clone(), list.name.clone()));
                } else if !field.has_focus() {
                    list.name.clone_from(&entry.title);
                    list.named = Some(entry.path.clone());
                }
            });
            ui.add_space(6.0);
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 6.0;
                let path = || entry.path.clone();
                play |= look.button(ui, &text("bookmarks-play"));
                if play {
                    commands.push(Command::OpenBookmark(path()));
                }
                if look.button(ui, &text("bookmarks-add")) {
                    commands.push(Command::AddBookmarkToPlaylist(path()));
                }
                if look.button(ui, &text("bookmarks-remove")) {
                    commands.push(Command::RemoveBookmark(path()));
                    // The next one takes its line.
                    let next = entries.get(row + 1).or(entries.get(row.wrapping_sub(1)));
                    list.selected = next.map(|entry| entry.path.clone());
                }
            });
        });
        list.window = window;
        if open {
            self.bookmark_window = Some(list);
        }
        if !commands.is_empty() {
            ctx.request_repaint();
        }
        for command in commands {
            self.execute(ctx, command);
        }
    }
}
