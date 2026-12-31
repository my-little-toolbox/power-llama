//! The window of a source: it finds things to play where a plugin looks for them.

use std::sync::Arc;
use std::time::{Duration, Instant};

use eframe::egui::{self, Align, Key, Label, Layout, Modifiers, Vec2};

use super::App;
use super::browser::moved;
use super::command::Command;
use super::dialogs::{Paste, only_field};
use super::window::{self, Look, Window};
use crate::playlist::formats::Item;
use crate::playlist::search::simplify;
use crate::plugins::package::Plugin;
use crate::sources::{self, Choices, Found, Question, Session, State, Texts};

const SIZE: Vec2 = Vec2::new(460.0, 380.0);
/// Without typing, before the search.
const PAUSE: Duration = Duration::from_millis(400);

pub struct Source {
    window: Window,
    /// Identifier of the plugin.
    plugin: String,
    layout: sources::Layout,
    texts: Texts,
    /// Of each filter of the layout, by their names.
    choices: Vec<Vec<Choice>>,
    session: Session,
    text: String,
    ready: bool,
    /// The last text that was searched.
    searched: String,
    /// When the text changed, until it is searched.
    typed: Option<Instant>,
    /// The search whose results are on the screen is over.
    settled: bool,
    selected: usize,
    reveal: bool,
    /// Those that are open, from the first one.
    folders: Vec<Folder>,
    /// The folder to select once the list is there: the one that was left.
    left: Option<String>,
}

struct Folder {
    id: String,
    name: String,
}

/// What is chosen, and its name.
type Choice = (Option<String>, String);

/// What the user asks for in the window.
#[derive(Default)]
struct Asked {
    /// Opens a folder, or plays.
    enter: bool,
    play: bool,
    add: bool,
    again: bool,
    back: bool,
    /// Something else was chosen in a filter.
    filtered: bool,
}

impl Source {
    fn search(&mut self, choices: &Choices) {
        self.typed = None;
        self.searched.clone_from(&self.text);
        self.session.ask(Question {
            search: self.text.trim().to_owned(),
            filters: choices.clone(),
            folder: self.folders.last().map(|folder| folder.id.clone()),
        });
        self.settled = false;
    }

    /// Searches once the text no longer changes.
    fn update(&mut self, ctx: &egui::Context, choices: &Choices) {
        let Some(typed) = self.typed else {
            return;
        };
        match PAUSE.checked_sub(typed.elapsed()) {
            Some(left) if !left.is_zero() => ctx.request_repaint_after(left),
            _ if self.text.trim() == self.searched.trim() => self.typed = None,
            _ => self.search(choices),
        }
    }

    /// Selects something in a new list.
    fn settle(&mut self, found: &[Found]) {
        self.settled = true;
        let left = self.left.take();
        let left = left.and_then(|id| found.iter().position(|item| item.id == id));
        self.selected = left.unwrap_or(0);
        self.reveal = true;
    }

    fn open(&mut self, folder: &Found) {
        self.text.clear();
        self.folders.push(Folder {
            id: folder.id.clone(),
            name: folder.name.clone(),
        });
    }

    fn keys(&mut self, ui: &mut egui::Ui, count: usize, asked: &mut Asked) {
        if egui::Popup::is_any_open(ui.ctx())
            && ui.input_mut(|input| input.consume_key(Modifiers::NONE, Key::Escape))
        {
            // And not the window.
            egui::Popup::close_all(ui.ctx());
        }
        let can_go_back = !self.folders.is_empty() && self.text.is_empty();
        ui.input_mut(|input| {
            asked.add |= input.consume_key(Modifiers::COMMAND, Key::Enter);
            asked.enter |= input.consume_key(Modifiers::NONE, Key::Enter);
            asked.back |= can_go_back && input.consume_key(Modifiers::NONE, Key::Backspace);
            for key in [Key::ArrowUp, Key::ArrowDown, Key::PageUp, Key::PageDown] {
                if input.consume_key(Modifiers::NONE, key)
                    && let Some(target) = moved(key, self.selected, count)
                {
                    self.selected = target;
                    self.reveal = true;
                }
            }
        });
    }
}

impl App {
    /// The plugins of sources in use, by name.
    pub(super) fn sources(&self) -> Vec<Arc<Plugin>> {
        let mut plugins = self.plugins_in_use();
        plugins.retain(|plugin| sources::is_source(&plugin.description));
        let code = self.i18n.code();
        plugins.sort_by_cached_key(|plugin| simplify(&plugin.description.texts(&code).name));
        plugins
    }

    pub(super) fn open_source(&mut self, ctx: &egui::Context, id: &str) {
        let mut plugins = self.sources().into_iter();
        let Some(plugin) = plugins.find(|plugin| plugin.description.id == id) else {
            return;
        };
        let layout = sources::Layout::read(&plugin);
        let texts = sources::texts(&plugin, &self.i18n.code());
        let choices = self.config.sources.remove(id).unwrap_or_default();
        let choices = layout.known(choices);
        let ctx = ctx.clone();
        let mut source = Source {
            window: Window::default(),
            plugin: id.to_owned(),
            choices: names(&layout, &texts),
            layout,
            texts,
            session: Session::new(plugin, move || ctx.request_repaint()),
            text: String::new(),
            ready: false,
            searched: String::new(),
            typed: None,
            settled: false,
            selected: 0,
            reveal: false,
            folders: Vec::new(),
            left: None,
        };
        // What there is without looking for anything.
        source.search(&choices);
        self.keep_choices(id, choices);
        if let Some(before) = self.source.replace(source) {
            self.leave(before);
        }
    }

    fn keep_choices(&mut self, id: &str, choices: Choices) {
        if choices.is_empty() {
            self.config.sources.remove(id);
        } else {
            self.config.sources.insert(id.to_owned(), choices);
        }
    }

    pub(super) fn filter_source(&mut self, choices: Choices) {
        if let Some(mut source) = self.source.take() {
            source.search(&choices);
            self.keep_choices(&source.plugin, choices);
            self.source = Some(source);
        }
    }

    /// Closes the window of a plugin that is no longer there.
    pub(super) fn check_source(&mut self) {
        let Some(source) = &self.source else {
            return;
        };
        let mut plugins = self.sources().into_iter();
        if !plugins.any(|plugin| plugin.description.id == source.plugin) {
            self.source = None;
        }
    }

    pub(super) fn show_source(&mut self, ctx: &egui::Context) {
        self.take_gathered();
        let Some(mut source) = self.source.take() else {
            return;
        };
        let choices = self.config.sources.get(&source.plugin);
        let mut choices = choices.cloned().unwrap_or_default();
        source.update(ctx, &choices);
        let (state, found) = source.session.found();
        if state == State::Found && !source.settled {
            source.settle(&found);
        }
        let look = self.look(ctx);
        let title = source.texts.get("title").unwrap_or(&source.plugin);
        let title = title.to_owned();
        let frame = ("source", title.as_str(), SIZE);
        let mut window = std::mem::take(&mut source.window);
        let mut asked = Asked::default();
        let mut paste = Paste::new(ctx);
        let open = window::show(ctx, &look, &mut window, frame, |ui| {
            paste.give(ui);
            // Before the field, which has another use for some of these keys.
            source.keys(ui, found.len(), &mut asked);
            self.source_content(ui, &look, &mut source, &mut choices, &mut asked);
        });
        source.window = window;
        // Those on the screen may still be the ones of the text before.
        let is_late = source.typed.is_some() || state == State::Searching;
        let item = found.get(source.selected).filter(|_| !is_late).cloned();
        if asked.back
            && let Some(folder) = source.folders.pop()
        {
            source.text.clear();
            source.left = Some(folder.id);
            source.search(&choices);
        } else if asked.again {
            source.search(&choices);
        } else if asked.enter
            && let Some(folder) = item.as_ref().filter(|item| item.folder)
        {
            source.open(folder);
            source.search(&choices);
        } else {
            asked.play |= asked.enter;
        }
        if open {
            self.source = Some(source);
        } else {
            self.leave(source);
        }
        if asked.filtered {
            self.execute(ctx, Command::FilterSource(choices));
        }
        match item {
            Some(item) if asked.play => self.execute(ctx, Command::PlayFound(item)),
            Some(item) if asked.add => self.execute(ctx, Command::AddFound(item)),
            _ => {}
        }
    }

    /// Closes a window. The folders that it reads still come.
    fn leave(&mut self, source: Source) {
        if source.session.is_gathering() {
            self.gathering.push(source.session);
        }
    }

    /// Puts what was in the folders in the playlist.
    fn take_gathered(&mut self) {
        let sessions = self.source.iter().map(|source| &source.session);
        let gathered: Vec<_> = sessions
            .chain(&self.gathering)
            .filter_map(Session::take_gathered)
            .collect();
        self.gathering.retain(Session::is_gathering);
        for gathered in gathered {
            let items = gathered.files.into_iter().map(Item::from).collect();
            self.open_items(items, gathered.plays);
            if !gathered.complete {
                self.show(self.i18n.text("display-folders-unread"));
            }
        }
    }

    fn source_content(
        &self,
        ui: &mut egui::Ui,
        look: &Look,
        source: &mut Source,
        choices: &mut Choices,
        asked: &mut Asked,
    ) {
        if let Some(label) = source.texts.get("search") {
            ui.label(label);
            let before = source.text.clone();
            only_field(ui, &mut source.text, f32::INFINITY, &mut source.ready);
            if source.text != before {
                source.typed = Some(Instant::now());
                ui.ctx().request_repaint_after(PAUSE);
            }
            ui.add_space(2.0);
        }
        let filters = &source.layout.filters;
        if !filters.is_empty() {
            ui.horizontal(|ui| {
                let count = filters.len() as f32;
                let gaps = ui.spacing().item_spacing.x * (count - 1.0);
                let width = (ui.available_width() - gaps) / count;
                for (filter, names) in filters.iter().zip(&source.choices) {
                    let mut chosen = choices.get(&filter.id).cloned();
                    if look.choose(ui, &filter.id, width, names, &mut chosen) {
                        asked.filtered = true;
                        choices.remove(&filter.id);
                        choices.extend(chosen.map(|choice| (filter.id.clone(), choice)));
                    }
                }
            });
        }
        if !source.folders.is_empty() {
            ui.horizontal(|ui| {
                asked.back |= look.button(ui, &self.i18n.text("sources-back"));
                let names = source.folders.iter().map(|folder| folder.name.as_str());
                let path = names.collect::<Vec<_>>().join(" / ");
                ui.add(Label::new(&path).truncate()).on_hover_text(&path);
            });
        }
        ui.add_space(6.0);
        let (state, found) = source.session.found();
        let mut list = ui.available_rect_before_wrap();
        list.max.y -= look.button_height(ui) + 12.0;
        let text = |row: usize| {
            let item = &found[row];
            let mark = if item.folder { "/" } else { "" };
            (format!("{}{mark}", item.name), item.details.clone())
        };
        let (selected, reveal) = (source.selected, &mut source.reveal);
        let clicked = look.detailed_list(ui, list, found.len(), selected, reveal, text);
        if let Some((row, double)) = clicked {
            source.selected = row;
            asked.enter |= double;
        }
        ui.add_space(8.0);
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 6.0;
            asked.play |= look.button(ui, &self.i18n.text("sources-play"));
            asked.add |= look.button(ui, &self.i18n.text("sources-add"));
            match state {
                _ if source.session.is_gathering() => {
                    ui.label(self.i18n.text("sources-reading"));
                }
                State::Searching => _ = ui.label(self.i18n.text("sources-searching")),
                State::Found => {
                    let count = [("count", &*found.len().to_string())];
                    ui.label(self.i18n.format("sources-found", &count));
                }
                State::Failed => {
                    asked.again = look.button(ui, &self.i18n.text("sources-again"));
                    ui.label(self.i18n.text("sources-failed"))
                        .on_hover_text(source.session.trouble());
                }
            }
            if let Some(link) = &source.layout.link {
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    ui.hyperlink_to(&link.name, &link.address);
                });
            }
        });
    }

    /// `plays`: replaces the playlist and plays, or else is added to it. A folder comes with those below.
    pub(super) fn open_found(&mut self, found: Found, plays: bool) {
        if let Some(source) = &self.source {
            if found.folder {
                return source.session.gather(&found, plays);
            }
            if plays {
                source.session.played(&found);
            }
        }
        self.open_item(Item::from(found), plays);
    }

    /// The same, with something that has a name.
    pub(super) fn open_item(&mut self, item: Item, plays: bool) {
        self.open_items(vec![item], plays);
    }

    fn open_items(&mut self, items: Vec<Item>, plays: bool) {
        if items.is_empty() {
            return;
        }
        let first = self.playlist.edit(|list| {
            if plays {
                list.clear();
            }
            let ids = items.into_iter().map(|item| list.add_item(item));
            ids.collect::<Vec<_>>()[0]
        });
        self.playlist_changed = true;
        if plays {
            self.scroll = 0;
            self.play(first);
        }
    }
}

impl From<Found> for Item {
    fn from(found: Found) -> Self {
        Self {
            path: found.address,
            title: Some(found.name),
            seconds: None,
        }
    }
}

/// Of the choices of each filter, after the one that keeps everything.
fn names(layout: &sources::Layout, texts: &Texts) -> Vec<Vec<Choice>> {
    let name = |key: &str| texts.get(key).unwrap_or(key).to_owned();
    let filters = layout.filters.iter().map(|filter| {
        let choices = filter.choices.iter();
        let choices = choices.map(|id| (Some(id.clone()), name(&format!("{}-{id}", filter.id))));
        let mut choices: Vec<_> = choices.collect();
        if filter.sorted {
            choices.sort_by_cached_key(|(_, name)| simplify(name));
        }
        choices.insert(0, (None, name(&filter.id)));
        choices
    });
    filters.collect()
}
