//! The window that finds a file of the playlist as one types.

use eframe::egui::{self, Key, Modifiers, Vec2};

use super::App;
use super::browser::moved;
use super::command::Command;
use super::dialogs::{Paste, only_field};
use super::window::{self, Window};
use crate::playlist::search::Index;

const SIZE: Vec2 = Vec2::new(420.0, 320.0);

#[derive(Default)]
pub struct Search {
    window: Window,
    text: String,
    ready: bool,
    index: Index,
    /// Of what `found` was made: the version of the playlist, and the text.
    from: Option<(u64, String)>,
    /// Lines of the playlist.
    found: Vec<usize>,
    /// In `found`.
    selected: usize,
    reveal: bool,
}

impl App {
    pub(super) fn open_search(&mut self) {
        self.search = Some(Search::default());
    }

    fn update_search(&self, search: &mut Search) {
        let version = self.playlist.version();
        let from = search.from.as_ref();
        let same_list = from.is_some_and(|(from, _)| *from == version);
        let same_text = from.is_some_and(|(_, text)| *text == search.text);
        if same_list && same_text {
            return;
        }
        if !same_list {
            search.index = Index::new(&self.playlist);
        }
        search.found = search.index.find(&search.text);
        if !same_text {
            search.selected = 0;
            search.reveal = true;
        }
        search.selected = search.selected.min(search.found.len().saturating_sub(1));
        search.from = Some((version, search.text.clone()));
    }

    pub(super) fn show_search(&mut self, ctx: &egui::Context) {
        let Some(mut search) = self.search.take() else {
            return;
        };
        self.update_search(&mut search);
        let look = self.look(ctx);
        let title = self.i18n.text("search-title");
        let frame = ("search", title.as_str(), SIZE);
        let mut paste = Paste::new(ctx);
        let (mut play, mut queue) = (false, false);
        let mut window = std::mem::take(&mut search.window);
        let open = window::show(ctx, &self.skin, &look, &mut window, frame, |ui| {
            paste.give(ui);
            // Before the field, which has another use for some of these keys.
            let count = search.found.len();
            ui.input_mut(|input| {
                queue |= input.consume_key(Modifiers::COMMAND, Key::Enter);
                play |= input.consume_key(Modifiers::NONE, Key::Enter);
                for key in [Key::ArrowUp, Key::ArrowDown, Key::PageUp, Key::PageDown] {
                    if input.consume_key(Modifiers::NONE, key)
                        && let Some(target) = moved(key, search.selected, count)
                    {
                        search.selected = target;
                        search.reveal = true;
                    }
                }
            });
            only_field(ui, &mut search.text, f32::INFINITY, &mut search.ready);
            ui.add_space(6.0);
            let mut list = ui.available_rect_before_wrap();
            list.max.y -= look.button_height(ui) + 12.0;
            let entries = self.playlist.entries();
            let text = |row: usize| {
                let line = search.found[row];
                self.line_text(line, &entries[line])
            };
            let clicked = look.list(ui, list, count, search.selected, &mut search.reveal, text);
            if let Some((row, double)) = clicked {
                search.selected = row;
                play |= double;
            }
            ui.add_space(8.0);
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 6.0;
                play |= look.button(ui, &self.i18n.text("search-play"));
                queue |= look.button(ui, &self.i18n.text("search-queue"));
                let count = [("count", &*count.to_string())];
                ui.label(self.i18n.format("search-found", &count));
            });
        });
        search.window = window;
        let line = search.found.get(search.selected).copied();
        if let Some(line) = line.filter(|_| play) {
            self.execute(ctx, Command::PlayIndex(line));
            return;
        }
        if let Some(line) = line.filter(|_| queue) {
            self.execute(ctx, Command::ToggleQueued(line));
        }
        if open {
            self.search = Some(search);
        }
    }
}
