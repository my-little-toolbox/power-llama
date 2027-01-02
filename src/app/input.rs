//! Mouse and keyboard.

use std::time::{Duration, Instant};

use eframe::egui::{self, Key, Modifiers, PointerButton, Pos2};

use super::command::Command;
use super::files::Request;
use super::menu::Page;
use super::pointer::{self, Pointer};
use super::surface::Surface;
use super::{App, Panel};
use crate::playlist::Entry;
use crate::render::equalizer::slider_to_gain;
use crate::render::layout::{self, PlaylistSize, Widget};
use crate::render::main_window::Playback;
use crate::skin::sprites::playlist::MENUS;

/// Lines of the playlist for a notch of the wheel.
const WHEEL_ROWS: f32 = 3.0;
/// Movement, in points, that turns a click into a drag of the window.
const DRAG: f32 = 3.0;

/// Between two lines while the mouse holds others out of the list.
const SCROLL_STEP: Duration = Duration::from_millis(60);

/// Selected lines of the playlist, held by the mouse.
pub(super) struct Held {
    /// The line under the mouse.
    index: usize,
    moved: bool,
    /// It was already selected: a simple click selects it alone, once released.
    was_selected: bool,
    scrolled: Instant,
}

/// Copies and cuts the text selected in a dialog. egui does it for all keys of the clipboard or for
/// none, and Ctrl+V is a shortcut here: fields for a text ask for it themselves.
pub(super) struct ClipboardKeys;

impl egui::Plugin for ClipboardKeys {
    fn debug_name(&self) -> &'static str {
        "clipboard keys"
    }

    /// Called for all windows, unlike `eframe::App::raw_input_hook`.
    fn input_hook(&mut self, _ctx: &egui::Context, input: &mut egui::RawInput) {
        let events = input.events.iter().filter_map(|event| match event {
            egui::Event::Key {
                key,
                pressed: true,
                modifiers,
                ..
            } if modifiers.command_only() => match key {
                Key::C => Some(egui::Event::Copy),
                Key::X => Some(egui::Event::Cut),
                _ => None,
            },
            _ => None,
        });
        let events: Vec<_> = events.collect();
        input.events.extend(events);
    }
}

impl App {
    pub(super) fn handle_input(&mut self, ctx: &egui::Context, surface: &Surface) {
        let dropped: Vec<_> = ctx.input(|input| {
            let files = input.raw.dropped_files.iter();
            files.map(|file| file.path().to_owned()).collect()
        });
        // The second one still knows where the button was released outside of the window.
        let pointer = ctx.input(|input| {
            let pointer = &input.pointer;
            pointer.latest_pos().or(pointer.interact_pos())
        });
        let dropped = self.install_plugins(dropped);
        if !dropped.is_empty() {
            let under = self
                .drop_position(ctx, surface.window)
                .or(pointer)
                .and_then(|pos| surface.locate(pos));
            let is_skin = |path: &std::path::PathBuf| crate::config::is_skin(path);
            if let Some(skin) = dropped.iter().find(|path| is_skin(path)) {
                self.load_skin(skin);
            } else if let Some((Panel::Playlist, x, y)) = under {
                let at = match self.widget(Panel::Playlist, x, y) {
                    Widget::Row(row) => Some(self.scroll + row as usize),
                    _ => None,
                };
                self.add_at(&dropped, at);
            } else {
                self.open(&dropped);
            }
        }
        if let Some(pos) = pointer {
            self.handle_pointer(ctx, surface, pos);
        }
        self.follow_mouse(ctx, surface);
        self.handle_keys(ctx);
    }

    /// Where files are dropped: the system does not say it, and egui only knows where the mouse was
    /// before it brought them.
    pub(super) fn drop_position(&self, ctx: &egui::Context, window: Panel) -> Option<Pos2> {
        let window = self.windows[window as usize].as_ref()?.place?;
        let (at, _) = Pointer::new(self.handles?.window)?.state()?;
        Some(((at - window.min) / pointer::unit(ctx)).to_pos2())
    }

    pub(super) fn widget(&self, panel: Panel, x: i32, y: i32) -> Widget {
        match panel {
            Panel::Main => layout::main_widget(x, y, self.config.main_shade),
            Panel::Equalizer => layout::eq_widget(x, y, self.config.equalizer.shade),
            Panel::Playlist => {
                let size = self.playlist_size();
                let visualizer = size.visualizer().filter(|_| self.has_small_visualizer());
                match visualizer {
                    Some(place) if place.contains(x, y) => Widget::Visualizer,
                    _ => size.widget(x, y),
                }
            }
        }
    }

    /// It has its own mode. The other one may be in the playlist.
    fn is_shade_visualizer(&self, panel: Panel) -> bool {
        panel == Panel::Main && self.config.main_shade
    }

    fn handle_pointer(&mut self, ctx: &egui::Context, surface: &Surface, pos: Pos2) {
        let under = surface.locate(pos);
        let (pressed, released, double, secondary, moved, wheel, modifiers) = ctx.input(|input| {
            let pointer = &input.pointer;
            let origin = pointer.press_origin().unwrap_or(pos);
            (
                pointer.primary_pressed(),
                pointer.primary_released(),
                pointer.button_double_clicked(PointerButton::Primary),
                pointer.secondary_pressed(),
                origin.distance(pos) > DRAG,
                input.smooth_scroll_delta().y,
                input.modifiers,
            )
        });

        if secondary && let Some((panel, x, y)) = under {
            self.active = panel;
            self.playlist_menu = None;
            self.pressed = None;
            self.held = None;
            self.seeking = None;
            let page = match self.widget(panel, x, y) {
                Widget::Visualizer if self.is_shade_visualizer(panel) => Page::ShadeVisualizer,
                Widget::Visualizer => Page::Visualizer,
                Widget::EqPresets => Page::Presets,
                _ => Page::Main,
            };
            self.open_menu(ctx, page);
        }

        if pressed {
            self.menu = None;
            if self.playlist_menu.is_some() {
                self.press_playlist_menu(ctx, under);
            } else if let Some((panel, x, y)) = under {
                self.active = panel;
                let widget = self.widget(panel, x, y);
                let size = self.playlist_size();
                self.corner = (size.width - x, size.height - y);
                self.pressed = Some((panel, widget));
                self.press(ctx, panel, widget, modifiers);
            }
        }

        self.slide_between_letters(surface, pos);
        if let Some((panel, widget)) = self.pressed {
            if let Some(rect) = surface.place(panel) {
                let (x, y) = surface.scale.pixel(pos);
                let (x, y) = (x - rect.x, y - rect.y);
                self.hovered =
                    rect.contains(x + rect.x, y + rect.y) && self.widget(panel, x, y) == widget;
                self.drag(panel, widget, x, y);
                if moved && matches!(widget, Widget::Row(_)) {
                    let size = self.playlist_size();
                    self.drag_lines(ctx, size.row_at(y), size.rows().saturating_sub(1));
                }
            }
            if widget == Widget::Title && moved && !released {
                self.pressed = None;
                let held = ctx.input(|input| input.pointer.press_origin());
                self.start_drag(ctx, surface, held.unwrap_or(pos));
            }
        }

        if released && let Some((panel, widget)) = self.pressed.take() {
            self.let_go();
            if widget == Widget::Position
                && let Some(position) = self.seeking.take()
                && let Some(duration) = self.duration()
            {
                self.seek(position * duration as f32);
            }
            if self.hovered {
                let top = surface.place(panel).map_or(0, |place| place.y);
                let y = surface.scale.pixel(pos).1 - top;
                self.release(ctx, panel, (widget, y), double);
            }
        }

        if wheel != 0.0 {
            match under {
                Some((Panel::Playlist, ..)) if !self.config.playlist.shade => {
                    let rows = (wheel.abs() / 40.0 * WHEEL_ROWS).ceil() as isize;
                    self.scroll_by(if wheel > 0.0 { -rows } else { rows });
                }
                Some(_) => self.execute(ctx, Command::ChangeVolume(wheel / 40.0 * 0.04)),
                None => {}
            }
        }
    }

    /// The letter under the mouse is the one that is pressed, wherever the button went down.
    fn slide_between_letters(&mut self, surface: &Surface, pos: Pos2) {
        if let Some((Panel::Main, widget)) = self.pressed
            && widget.is_letter()
            && let Some((Panel::Main, x, y)) = surface.locate(pos)
            && let under = self.widget(Panel::Main, x, y)
            && under.is_letter()
        {
            self.pressed = Some((Panel::Main, under));
        }
    }

    /// Item of the open menu of the playlist at a point of it.
    pub(super) fn playlist_menu_item(&self, x: i32, y: i32) -> Option<i32> {
        let menu = self.playlist_menu?;
        let count = MENUS[menu].2;
        let size = self.playlist_size();
        (0..count).find(|&item| size.menu_item(menu, item, count).contains(x, y))
    }

    fn press_playlist_menu(&mut self, ctx: &egui::Context, under: Option<(Panel, i32, i32)>) {
        let item = match under {
            Some((Panel::Playlist, x, y)) => self.playlist_menu_item(x, y),
            _ => None,
        };
        // Any click closes the menu.
        let Some((menu, item)) = self.playlist_menu.take().zip(item) else {
            return;
        };
        let command = match (menu, item) {
            (0, 0) => Command::AddAddress,
            (0, 1) => Command::Ask(Request::AddFolder),
            (0, _) => Command::Ask(Request::AddFiles),
            (1, 0) => Command::OpenMenu(Page::Remove),
            (1, 1) => Command::ClearPlaylist,
            (1, 2) => Command::CropToSelected,
            (1, _) => Command::RemoveSelected,
            (2, 0) => Command::InvertSelection,
            (2, 1) => Command::SelectNone,
            (2, _) => Command::SelectAll,
            (3, 0) => Command::OpenMenu(Page::Sort),
            (3, 1) => Command::ShowInfo,
            (3, _) => Command::OpenMenu(Page::Entries),
            (_, 0) => Command::ClearPlaylist,
            (_, 1) => Command::Ask(Request::SavePlaylist),
            (_, _) => Command::Ask(Request::LoadPlaylist),
        };
        self.execute(ctx, command);
    }

    /// What happens as soon as the button is down.
    fn press(&mut self, ctx: &egui::Context, panel: Panel, widget: Widget, modifiers: Modifiers) {
        match widget {
            Widget::Row(row) => {
                self.hold(self.scroll + row as usize, modifiers);
            }
            Widget::ScrollUp => self.scroll_by(-1),
            Widget::ScrollDown => self.scroll_by(1),
            Widget::Menu(menu) if panel == Panel::Playlist => {
                self.playlist_menu = Some(menu);
                self.pressed = None;
            }
            Widget::Options => self.open_menu(ctx, Page::Main),
            _ => {}
        }
    }

    /// Slides follow the pointer.
    fn drag(&mut self, panel: Panel, widget: Widget, x: i32, y: i32) {
        // Value of a slide whose thumb, `size` pixels long, is centered on the pointer.
        let value = |at: i32, start: i32, size: i32, travel: i32| {
            ((at - start) as f32 - size as f32 / 2.0).clamp(0.0, travel as f32) / travel as f32
        };
        match widget {
            Widget::Volume => {
                self.config.volume = if panel == Panel::Equalizer {
                    let place = layout::EQ_SHADE_VOLUME;
                    value(x, place.x, 3, place.w - 3)
                } else {
                    value(x, layout::VOLUME.x, 14, layout::VOLUME_TRAVEL)
                };
                self.apply_sound();
                self.show_volume();
            }
            Widget::Balance => {
                let value = if panel == Panel::Equalizer {
                    let place = layout::EQ_SHADE_BALANCE;
                    value(x, place.x, 3, place.w - 3)
                } else {
                    value(x, layout::BALANCE.x, 14, layout::BALANCE_TRAVEL)
                };
                let balance = value * 2.0 - 1.0;
                // The center is easy to find again.
                self.config.balance = if balance.abs() < 0.12 { 0.0 } else { balance };
                self.apply_sound();
                self.show_balance();
            }
            Widget::Position => {
                if self.playback != Playback::Stopped && self.duration().is_some() {
                    let position = if self.config.main_shade {
                        let place = layout::SHADE_POSITION;
                        value(x, place.x, 3, layout::SHADE_POSITION_TRAVEL)
                    } else {
                        value(x, layout::POSITION.x, 29, layout::POSITION_TRAVEL)
                    };
                    self.seeking = Some(position);
                    self.show_seek(position);
                }
            }
            Widget::EqSlider(slider) => {
                let up = 1.0 - value(y, layout::EQ_TOP, 11, layout::EQ_TRAVEL);
                let gain = slider_to_gain(up);
                let gain = if gain.abs() < 0.5 { 0.0 } else { gain };
                match slider {
                    0 => self.config.equalizer.preamp = gain,
                    band => self.config.equalizer.bands[band - 1] = gain,
                }
                self.apply_sound();
                self.show_gain(slider);
            }
            Widget::Scroll => {
                let size = self.playlist_size();
                let at = value(y, size.list().y, 18, size.scroll_travel());
                self.scroll = (at * self.scroll_max() as f32).round() as usize;
            }
            Widget::Resize => {
                let (right, bottom) = self.corner;
                let (steps_x, steps_y) = PlaylistSize::steps_at(x + right, y + bottom);
                let playlist = &mut self.config.playlist;
                playlist.steps_x = steps_x;
                // The height of the whole window is for when it comes back.
                if !playlist.shade {
                    playlist.steps_y = steps_y;
                }
            }
            _ => {}
        }
    }

    /// The mouse goes down on an entry of the playlist.
    pub(super) fn hold(&mut self, index: usize, modifiers: Modifiers) {
        let id = self.playlist.entries().get(index).map(|entry| entry.id);
        let is_selected = |app: &Self| id.is_some_and(|id| app.playlist.is_selected(id));
        let was_selected = is_selected(self) && !modifiers.command && !modifiers.shift;
        if !was_selected {
            self.playlist
                .click(index, modifiers.command, modifiers.shift);
        }
        self.held = is_selected(self).then(|| Held {
            index,
            moved: false,
            was_selected,
            scrolled: Instant::now(),
        });
    }

    pub(super) fn let_go(&mut self) {
        if let Some(held) = self.held.take()
            && held.was_selected
            && !held.moved
        {
            self.playlist.click(held.index, false, false);
        }
    }

    /// The selected lines follow the mouse, on this row of the screen.
    pub(super) fn drag_lines(&mut self, ctx: &egui::Context, row: i32, last_row: usize) {
        let outside = row < 0 || row > last_row as i32;
        if outside && let Some(held) = &mut self.held {
            // The list goes on as long as the mouse stays there.
            ctx.request_repaint_after(SCROLL_STEP);
            if held.scrolled.elapsed() >= SCROLL_STEP {
                held.scrolled = Instant::now();
                self.scroll_by(if row < 0 { -1 } else { 1 });
            }
        }
        let Some(held) = &mut self.held else {
            return;
        };
        let target = self.scroll + (row.max(0) as usize).min(last_row);
        let by = target as isize - held.index as isize;
        // All the moves until the release are undone together.
        let by = if held.moved {
            self.playlist.move_selected(by)
        } else {
            self.playlist.edit(|list| list.move_selected(by))
        };
        if by != 0 {
            held.moved = true;
            held.index = held.index.saturating_add_signed(by);
            self.playlist_changed = true;
        }
    }

    /// A button is released where it was pressed, at a height in its part.
    fn release(
        &mut self,
        ctx: &egui::Context,
        panel: Panel,
        (widget, y): (Widget, i32),
        double: bool,
    ) {
        let shade = match panel {
            Panel::Main => Command::ToggleMainShade,
            Panel::Equalizer => Command::ToggleEqualizerShade,
            Panel::Playlist => Command::TogglePlaylistShade,
        };
        let command = match widget {
            // Only on the title bar.
            Widget::Title if double && y < layout::SHADE_HEIGHT => shade,
            Widget::Shade => shade,
            Widget::Minimize => Command::Minimize,
            Widget::Close => match panel {
                Panel::Main => Command::Exit,
                Panel::Equalizer => Command::ToggleEqualizer,
                Panel::Playlist => Command::TogglePlaylist,
            },
            Widget::ClutterO => Command::OpenMenu(Page::Main),
            Widget::ClutterA => Command::ToggleOnTop,
            Widget::ClutterI => Command::ShowInfo,
            Widget::ClutterD => Command::ToggleDoubleSize,
            Widget::ClutterV => Command::OpenMenu(Page::Visualizer),
            Widget::Time => Command::ToggleTime,
            Widget::Visualizer if self.is_shade_visualizer(panel) => {
                Command::SetShadeVisualizer(self.config.shade_visualizer.next_shade())
            }
            Widget::Visualizer => Command::SetVisualizer(self.config.visualizer.next()),
            Widget::EqualizerButton => Command::ToggleEqualizer,
            Widget::PlaylistButton => Command::TogglePlaylist,
            Widget::Previous => Command::Previous,
            Widget::Play => Command::Play,
            Widget::Pause => Command::Pause,
            Widget::Stop => Command::Stop,
            Widget::Next => Command::Next,
            Widget::Eject => Command::Ask(Request::OpenFiles),
            Widget::Shuffle => Command::ToggleShuffle,
            Widget::Repeat => Command::ToggleRepeat,
            Widget::About => Command::ShowAbout,
            Widget::EqOn => Command::ToggleEqualizerOn,
            Widget::EqAuto => Command::ToggleEqualizerAuto,
            Widget::EqPresets => Command::OpenMenu(Page::Presets),
            Widget::EqAll(gain) => Command::SetBands(gain.into()),
            Widget::Row(row) if double => Command::PlayIndex(self.scroll + row as usize),
            _ => return,
        };
        self.execute(ctx, command);
    }

    /// The keyboard shortcuts.
    pub(super) fn handle_keys(&mut self, ctx: &egui::Context) {
        let keys: Vec<(Key, Modifiers)> = ctx.input(|input| {
            let events = input.events.iter();
            events
                .filter_map(|event| match event {
                    egui::Event::Key {
                        key,
                        pressed: true,
                        modifiers,
                        ..
                    } => Some((*key, *modifiers)),
                    // Not keys.
                    _ => None,
                })
                .collect()
        });
        for (key, modifiers) in keys {
            if key == Key::Escape {
                self.menu = None;
                self.playlist_menu = None;
            }
            if let Some(command) = self.shortcut(key, modifiers) {
                self.execute(ctx, command);
            }
        }
    }

    pub(super) fn shortcut(&mut self, key: Key, modifiers: Modifiers) -> Option<Command> {
        if modifiers.command {
            return Some(match key {
                Key::D => Command::ToggleDoubleSize,
                Key::T => Command::ToggleTime,
                Key::W => Command::ToggleMainShade,
                Key::Q => Command::Exit,
                Key::P => Command::ShowPreferences,
                Key::J => Command::ShowJump,
                Key::K if modifiers.shift => Command::ToggleVisuals,
                Key::V => Command::ToggleStopAfter,
                Key::Z if self.active == Panel::Playlist => Command::Undo,
                Key::Z => Command::First,
                Key::B => Command::Last,
                Key::A if self.active == Panel::Playlist => Command::SelectAll,
                Key::A => Command::ToggleOnTop,
                Key::E if self.active == Panel::Playlist => Command::EditEntry,
                Key::I if modifiers.alt => Command::ShowBookmarks,
                Key::I if self.active == Panel::Playlist => Command::InvertSelection,
                Key::L if self.active == Panel::Playlist => Command::AddAddress,
                Key::L => Command::OpenAddress,
                Key::R => {
                    let first = self.sources().into_iter().next()?;
                    Command::ShowSource(first.description.id.clone())
                }
                Key::N if self.active == Panel::Playlist => Command::ClearPlaylist,
                Key::O if self.active == Panel::Playlist => Command::Ask(Request::LoadPlaylist),
                Key::S if self.active == Panel::Playlist => Command::Ask(Request::SavePlaylist),
                _ => return None,
            });
        }
        if modifiers.alt {
            return Some(match key {
                Key::ArrowUp if self.active == Panel::Playlist => Command::MoveSelected(-1),
                Key::ArrowDown if self.active == Panel::Playlist => Command::MoveSelected(1),
                Key::W => Command::ToggleMain,
                Key::E => Command::TogglePlaylist,
                Key::G => Command::ToggleEqualizer,
                Key::S => Command::ShowSkins,
                Key::I => Command::AddBookmarks,
                Key::F => Command::OpenMenu(Page::Main),
                Key::Num3 => Command::ShowInfo,
                _ => return None,
            });
        }
        if self.active == Panel::Playlist {
            match key {
                Key::Delete => return Some(Command::RemoveSelected),
                Key::Q => return Some(Command::ToggleSelectedQueued),
                Key::ArrowUp | Key::ArrowDown | Key::PageUp | Key::PageDown => {
                    self.move_selection(key, modifiers.shift);
                    return None;
                }
                Key::Enter => {
                    let entries = self.playlist.entries();
                    let index = entries.iter().position(|e| self.playlist.is_selected(e.id));
                    return index.map(Command::PlayIndex);
                }
                _ => {}
            }
        }
        Some(match key {
            Key::Z => Command::Previous,
            Key::X => Command::Play,
            Key::C => Command::Pause,
            Key::V if modifiers.shift => Command::FadeOut,
            Key::V => Command::Stop,
            Key::B => Command::Next,
            Key::L if modifiers.shift => Command::Ask(Request::OpenFolder),
            Key::L => Command::Ask(Request::OpenFiles),
            Key::J => Command::ShowSearch,
            Key::R => Command::ToggleRepeat,
            Key::S => Command::ToggleShuffle,
            Key::ArrowLeft => Command::SeekBy(-5.0),
            Key::ArrowRight => Command::SeekBy(5.0),
            Key::ArrowUp => Command::ChangeVolume(0.02),
            Key::ArrowDown => Command::ChangeVolume(-0.02),
            _ => return None,
        })
    }

    fn move_selection(&mut self, key: Key, extend: bool) {
        let entries = self.playlist.entries();
        let Some(last) = self.line_count().checked_sub(1) else {
            return;
        };
        let page = self.row_count();
        let is_selected = |line: &usize| {
            let index = self.line(*line);
            index.is_some_and(|index| self.playlist.is_selected(entries[index].id))
        };
        let up = matches!(key, Key::ArrowUp | Key::PageUp);
        let from = if up {
            (0..=last).find(is_selected)
        } else {
            (0..=last).rfind(is_selected)
        };
        let index = match (from, key) {
            (None, _) => {
                let current = self.playlist.current_index();
                current.and_then(|index| self.line_of(index)).unwrap_or(0)
            }
            (Some(from), Key::ArrowUp) => from.saturating_sub(1),
            (Some(from), Key::PageUp) => from.saturating_sub(page),
            (Some(from), Key::ArrowDown) => from + 1,
            (Some(from), _) => from + page,
        };
        let Some(index) = self.line(index.min(last)) else {
            return;
        };
        self.playlist.click(index, false, extend);
        self.reveal(index);
    }

    // Lines of the playlist on the screen

    pub(super) fn scroll_max(&self) -> usize {
        self.line_count().saturating_sub(self.row_count())
    }

    pub(super) fn scroll_by(&mut self, rows: isize) {
        self.scroll = self
            .scroll
            .saturating_add_signed(rows)
            .min(self.scroll_max());
    }

    pub(super) fn reveal(&mut self, index: usize) {
        let rows = self.row_count().max(1);
        if let Some(line) = self.line_of(index) {
            self.scroll = self.scroll.clamp((line + 1).saturating_sub(rows), line);
        }
    }

    /// Its first line, or its last one.
    pub(super) fn reveal_selection(&mut self, first: bool) {
        let mut entries = self.playlist.entries().iter();
        let is_selected = |entry: &Entry| self.playlist.is_selected(entry.id);
        let index = if first {
            entries.position(is_selected)
        } else {
            entries.rposition(is_selected)
        };
        if let Some(index) = index {
            self.reveal(index);
        }
    }

    pub(super) fn reveal_current(&mut self) {
        if let Some(index) = self.playlist.current_index() {
            self.reveal(index);
        }
    }
}
