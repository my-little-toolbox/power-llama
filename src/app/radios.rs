//! The window that finds radios in a directory.

use std::time::{Duration, Instant};

use eframe::egui::{self, Align, Key, Layout, Modifiers, Vec2};

use super::App;
use super::browser::moved;
use super::command::Command;
use super::dialogs::{Paste, only_field};
use super::window::{self, Window};
use crate::playlist::formats::Item;
use crate::playlist::search::simplify;
use crate::radios::{COUNTRIES, Directory, Filter, GENRES, PAGE, Radio, State};

const SIZE: Vec2 = Vec2::new(460.0, 380.0);
/// Without typing, before the directory is asked.
const PAUSE: Duration = Duration::from_millis(400);

pub struct Radios {
    window: Window,
    directory: Directory,
    text: String,
    ready: bool,
    /// The last text that was searched.
    searched: String,
    /// When the text changed, until it is searched.
    typed: Option<Instant>,
    /// The search whose radios are on the screen is over.
    settled: bool,
    selected: usize,
    reveal: bool,
    genres: Vec<Choice>,
    countries: Vec<Choice>,
}

/// What is chosen, and its name.
type Choice = (Option<String>, String);

impl Radios {
    fn search(&mut self, filter: &Filter) {
        self.typed = None;
        self.searched.clone_from(&self.text);
        self.directory.search(&self.text, filter);
        self.settled = false;
    }

    /// Searches once the text no longer changes.
    fn update(&mut self, ctx: &egui::Context, filter: &Filter) {
        let Some(typed) = self.typed else {
            return;
        };
        match PAUSE.checked_sub(typed.elapsed()) {
            Some(left) if !left.is_zero() => ctx.request_repaint_after(left),
            _ if self.text.trim() == self.searched.trim() => self.typed = None,
            _ => self.search(filter),
        }
    }
}

impl App {
    pub(super) fn open_radios(&mut self, ctx: &egui::Context) {
        let ctx = ctx.clone();
        let mut radios = Radios {
            window: Window::default(),
            directory: Directory::new(move || ctx.request_repaint()),
            text: String::new(),
            ready: false,
            searched: String::new(),
            typed: None,
            settled: false,
            selected: 0,
            reveal: false,
            genres: self.genres(),
            countries: self.countries(),
        };
        // The most popular ones.
        self.config.radios = std::mem::take(&mut self.config.radios).known();
        radios.search(&self.config.radios);
        self.radios = Some(radios);
    }

    fn genres(&self) -> Vec<Choice> {
        let all = (None, self.i18n.text("radios-all-genres"));
        let name = |genre: &str| self.i18n.text(&format!("genre-{genre}"));
        let genres = GENRES.map(|(genre, _)| (Some(genre.to_owned()), name(genre)));
        std::iter::once(all).chain(genres).collect()
    }

    /// In the order of their names.
    fn countries(&self) -> Vec<Choice> {
        let all = (None, self.i18n.text("radios-all-countries"));
        let name = |code: &str| self.i18n.text(&format!("country-{code}"));
        let countries = COUNTRIES.split(' ');
        let countries = countries.map(|code| (Some(code.to_owned()), name(code)));
        let mut countries: Vec<_> = countries.collect();
        countries.sort_by_cached_key(|(_, name)| simplify(name));
        std::iter::once(all).chain(countries).collect()
    }

    pub(super) fn filter_radios(&mut self, filter: Filter) {
        self.config.radios = filter;
        if let Some(radios) = &mut self.radios {
            radios.search(&self.config.radios);
        }
    }

    pub(super) fn show_radios(&mut self, ctx: &egui::Context) {
        let Some(mut radios) = self.radios.take() else {
            return;
        };
        radios.update(ctx, &self.config.radios);
        let (state, found) = radios.directory.found();
        if state == State::Found && !radios.settled {
            radios.settled = true;
            radios.selected = 0;
            radios.reveal = true;
        }
        let look = self.look(ctx);
        let title = self.i18n.text("radios-title");
        let frame = ("radios", title.as_str(), SIZE);
        let mut paste = Paste::new(ctx);
        let (mut play, mut add, mut again) = (false, false, false);
        let mut filter = self.config.radios.clone();
        let mut filtered = false;
        let mut window = std::mem::take(&mut radios.window);
        let open = window::show(ctx, &look, &mut window, frame, |ui| {
            paste.give(ui);
            // Before the field, which has another use for some of these keys.
            let count = found.len();
            if egui::Popup::is_any_open(ui.ctx())
                && ui.input_mut(|input| input.consume_key(Modifiers::NONE, Key::Escape))
            {
                // And not the window.
                egui::Popup::close_all(ui.ctx());
            }
            ui.input_mut(|input| {
                add |= input.consume_key(Modifiers::COMMAND, Key::Enter);
                play |= input.consume_key(Modifiers::NONE, Key::Enter);
                for key in [Key::ArrowUp, Key::ArrowDown, Key::PageUp, Key::PageDown] {
                    if input.consume_key(Modifiers::NONE, key)
                        && let Some(target) = moved(key, radios.selected, count)
                    {
                        radios.selected = target;
                        radios.reveal = true;
                    }
                }
            });
            ui.label(self.i18n.text("radios-name"));
            let before = radios.text.clone();
            only_field(ui, &mut radios.text, f32::INFINITY, &mut radios.ready);
            if radios.text != before {
                radios.typed = Some(Instant::now());
                ui.ctx().request_repaint_after(PAUSE);
            }
            ui.add_space(2.0);
            ui.horizontal(|ui| {
                let width = (ui.available_width() - ui.spacing().item_spacing.x) / 2.0;
                let (genre, country) = (&mut filter.genre, &mut filter.country);
                filtered |= look.choose(ui, "genre", width, &radios.genres, genre);
                filtered |= look.choose(ui, "country", width, &radios.countries, country);
            });
            ui.add_space(6.0);
            let mut list = ui.available_rect_before_wrap();
            list.max.y -= look.button_height(ui) + 12.0;
            let text = |row: usize| (found[row].name.clone(), found[row].details());
            let selected = radios.selected;
            let clicked = look.detailed_list(ui, list, count, selected, &mut radios.reveal, text);
            if let Some((row, double)) = clicked {
                radios.selected = row;
                play |= double;
            }
            ui.add_space(8.0);
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 6.0;
                play |= look.button(ui, &self.i18n.text("radios-play"));
                add |= look.button(ui, &self.i18n.text("radios-add"));
                match state {
                    State::Searching => _ = ui.label(self.i18n.text("radios-searching")),
                    State::Found => {
                        let count = [("count", &*count.to_string())];
                        ui.label(self.i18n.format("radios-found", &count));
                    }
                    State::Failed => {
                        again = look.button(ui, &self.i18n.text("radios-again"));
                        ui.label(self.i18n.text("radios-failed"));
                    }
                }
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    ui.hyperlink_to("Radio Browser", PAGE);
                });
            });
        });
        radios.window = window;
        if again {
            radios.search(&self.config.radios);
        }
        // Those on the screen may still be the ones of the text before.
        let is_late = radios.typed.is_some() || state == State::Searching;
        let radio = found.get(radios.selected).filter(|_| !is_late).cloned();
        if open {
            self.radios = Some(radios);
        }
        if filtered {
            self.execute(ctx, Command::FilterRadios(filter));
        }
        match radio {
            Some(radio) if play => self.execute(ctx, Command::PlayRadio(radio)),
            Some(radio) if add => self.execute(ctx, Command::AddRadio(radio)),
            _ => {}
        }
    }

    /// `plays`: replaces the playlist and plays, or else is added to it.
    pub(super) fn open_radio(&mut self, radio: Radio, plays: bool) {
        if plays && let Some(radios) = &self.radios {
            radios.directory.count(&radio);
        }
        let item = Item {
            path: radio.address,
            title: Some(radio.name),
            seconds: None,
        };
        self.open_item(item, plays);
    }

    /// The same, with something that has a name.
    pub(super) fn open_item(&mut self, item: Item, plays: bool) {
        let id = self.playlist.edit(|list| {
            if plays {
                list.clear();
            }
            list.add_item(item)
        });
        self.playlist_changed = true;
        if plays {
            self.scroll = 0;
            self.play(id);
        }
    }
}
