//! The playlist of the modern view.

use eframe::egui::{self, Align2, Key, Modifiers, PointerButton, Pos2, Rect, TextEdit, Vec2};

use super::dress::Dress;
use super::icons::Icon;
use super::{Look, MOUSE, Search, button, color, field_id, radius, write_line};
use crate::app::command::Command;
use crate::app::menu::Page;
use crate::app::{App, Panel};
use crate::playlist::search::Index;
use crate::render::duration_text;
use crate::theme::{Fill, NONE, State};

const HEADER: f32 = 58.0;
const ROW: f32 = 44.0;
/// Lines for a notch of the wheel.
const WHEEL_ROWS: f32 = 3.0;
/// Of the handle of the scroll bar, at least.
const HANDLE: f32 = 32.0;

/// Where the lines are in the panel.
fn lines_of(panel: Rect) -> Rect {
    Rect::from_min_max(
        Pos2::new(panel.left() + 12.0, panel.top() + HEADER),
        Pos2::new(panel.right() - 8.0, panel.bottom() - 8.0),
    )
}

impl App {
    fn is_filtered(&self) -> bool {
        self.config.modern.on && !self.modern.search.text.trim().is_empty()
    }

    /// How many lines the playlist shows, once scrolled from its start to its end.
    pub(in crate::app) fn line_count(&self) -> usize {
        if self.is_filtered() {
            self.modern.search.found.len()
        } else {
            self.playlist.entries().len()
        }
    }

    /// The entry of a line, in the playlist.
    pub(in crate::app) fn line(&self, line: usize) -> Option<usize> {
        if self.is_filtered() {
            self.modern.search.found.get(line).copied()
        } else {
            (line < self.playlist.entries().len()).then_some(line)
        }
    }

    /// The line of an entry, unless the search hides it.
    pub(in crate::app) fn line_of(&self, index: usize) -> Option<usize> {
        if self.is_filtered() {
            self.modern.search.found.binary_search(&index).ok()
        } else {
            Some(index)
        }
    }

    /// Lines on the screen.
    pub(in crate::app) fn row_count(&self) -> usize {
        if self.config.modern.on {
            self.modern.rows
        } else {
            self.playlist_size().rows()
        }
    }

    /// The entry at a point of the panel.
    pub(super) fn line_at(&self, panel: Rect, at: Pos2) -> Option<usize> {
        let row = ((at.y - lines_of(panel).top()) / ROW).floor();
        let row = (0.0..self.modern.rows as f32).contains(&row);
        let under = ((at.y - lines_of(panel).top()) / ROW) as usize;
        self.line(self.scroll + under).filter(|_| row)
    }

    fn update_found(&mut self) {
        if !self.is_filtered() {
            return;
        }
        let version = self.playlist.version();
        let Search {
            text,
            index,
            from,
            found,
            ..
        } = &mut self.modern.search;
        let same_list = from.as_ref().is_some_and(|(from, _)| *from == version);
        let same_text = from.as_ref().is_some_and(|(_, from)| from == text);
        if same_list && same_text {
            return;
        }
        if !same_list {
            *index = Index::new(&self.playlist);
        }
        *found = index.find(text);
        *from = Some((version, text.clone()));
        if !same_text {
            self.scroll = 0;
        }
    }

    pub(super) fn show_list(
        &mut self,
        ui: &mut egui::Ui,
        theme: &Dress,
        panel: Rect,
        commands: &mut Vec<Command>,
    ) {
        self.update_found();
        self.show_header(ui, theme, panel, commands);
        self.update_found();
        let lines = lines_of(panel);
        self.modern.rows = (lines.height() / ROW).floor().max(1.0) as usize;
        self.scroll = self.scroll.min(self.scroll_max());
        self.read_shown();
        self.show_scroll_bar(ui, theme, lines);
        let room = lines.with_max_x(lines.right() - theme.scroll_bar.width - 6.0);
        self.hold_lines(ui, room, commands);
        self.paint_lines(ui, theme, room);
        if self.playlist.entries().is_empty() {
            let font = theme.font(ui, 16.0);
            let ink = color(theme.playlist.details);
            let text = self.i18n.text("modern-empty");
            ui.painter()
                .text(room.center(), Align2::CENTER_CENTER, text, font, ink);
        }
    }

    fn show_header(
        &mut self,
        ui: &mut egui::Ui,
        theme: &Dress,
        panel: Rect,
        commands: &mut Vec<Command>,
    ) {
        let look = &theme.playlist;
        let middle = panel.top() + 30.0;
        let add =
            Rect::from_center_size(Pos2::new(panel.right() - 30.0, middle), Vec2::splat(36.0));
        let sign = Look {
            icon: Icon::Add,
            size: 20.0,
            color: theme.button.color,
        };
        if button(ui, theme, add, sign, &self.i18n.text("display-hint-add")) {
            commands.push(Command::OpenMenu(Page::Add));
        }
        let font = theme.title_font(ui, 18.0);
        let at = Pos2::new(panel.left() + 24.0, middle);
        let title = self.i18n.text("menu-playlist");
        let painter = ui.painter();
        let title = painter.text(at, Align2::LEFT_CENTER, title, font, color(look.title));
        // Narrower in a small window, rather than over the title.
        let field = Rect::from_min_max(
            Pos2::new(
                (add.left() - 202.0).max(title.right() + 12.0),
                middle - 18.0,
            ),
            Pos2::new(add.left() - 12.0, middle + 18.0),
        );
        self.show_search_field(ui, theme, field, commands);
        let entries = self.playlist.entries();
        let lines = (0..).map_while(|line| self.line(line));
        let total = lines.filter_map(|index| entries[index].seconds).sum();
        let count = self.line_count().to_string();
        let total = duration_text(total);
        let values = [("count", count.as_str()), ("duration", total.as_str())];
        let details = self.i18n.format("modern-count", &values);
        let room = Rect::from_min_max(
            Pos2::new(title.right() + 12.0, panel.top()),
            Pos2::new(field.left() - 12.0, panel.top() + HEADER),
        );
        let room = room.with_max_y(middle + 19.0).with_min_y(middle - 17.0);
        if room.width() > 40.0 {
            write_line(ui, room, &details, theme.font(ui, 14.0), look.details);
        }
    }

    fn show_search_field(
        &mut self,
        ui: &mut egui::Ui,
        theme: &Dress,
        place: Rect,
        commands: &mut Vec<Command>,
    ) {
        let look = &theme.search;
        theme.frame(ui.painter(), place, &look.frame);
        let ink = color(look.text);
        let sign = Pos2::new(place.left() + 21.0, place.center().y);
        let sign = Rect::from_center_size(sign, Vec2::splat(18.0));
        theme.icon(ui.painter(), sign, Icon::Search, ink);

        let clear = Rect::from_center_size(
            Pos2::new(place.right() - 18.0, place.center().y),
            Vec2::splat(26.0),
        );
        let filtered = !self.modern.search.text.is_empty();
        if filtered {
            let sign = Look {
                icon: Icon::Close,
                size: 14.0,
                color: look.text,
            };
            if button(
                ui,
                theme,
                clear,
                sign,
                &self.i18n.text("modern-search-clear"),
            ) {
                self.modern.search.text.clear();
            }
        }
        let hint = self.i18n.text("modern-search");
        let hint = egui::RichText::new(hint)
            .font(theme.font(ui, 14.0))
            .color(color(theme.playlist.details));
        let (enter, escape) = if self.modern.search.active {
            ui.input_mut(|input| {
                let enter = input.consume_key(Modifiers::NONE, Key::Enter);
                (enter, input.consume_key(Modifiers::NONE, Key::Escape))
            })
        } else {
            (false, false)
        };
        let room = Rect::from_min_max(
            Pos2::new(sign.right() + 8.0, place.center().y - 9.0),
            Pos2::new(clear.left() - 2.0, place.center().y + 9.0),
        );
        let font = theme.font(ui, 14.0);
        let search = &mut self.modern.search;
        let field = TextEdit::singleline(&mut search.text)
            .id(field_id())
            .font(font)
            .text_color(ink)
            .hint_text(hint)
            .frame(egui::Frame::NONE)
            .margin(0.0)
            .desired_width(room.width());
        let response = ui.put(room, field);
        if std::mem::take(&mut search.wanted) {
            response.request_focus();
        }
        if escape {
            search.text.clear();
            response.surrender_focus();
        }
        search.active = response.has_focus();
        if enter && filtered {
            self.update_found();
            if let Some(first) = self.line(0) {
                commands.push(Command::PlayIndex(first));
            }
            response.surrender_focus();
            self.modern.search.active = false;
        }
    }

    fn show_scroll_bar(&mut self, ui: &egui::Ui, theme: &Dress, lines: Rect) {
        let max = self.scroll_max();
        if max == 0 {
            return;
        }
        let look = &theme.scroll_bar;
        let bar = lines.with_min_x(lines.right() - look.width);
        let all = self.line_count() as f32;
        let height = (bar.height() * self.modern.rows as f32 / all).max(HANDLE);
        let travel = (bar.height() - height).max(1.0);
        let id = ui.scope_id().with("scroll bar");
        let response = ui.interact(bar.expand2(Vec2::new(3.0, 0.0)), id, MOUSE);
        if let Some(pos) = response.interact_pointer_pos()
            && response.is_pointer_button_down_on()
        {
            let at = ((pos.y - bar.top() - height / 2.0) / travel).clamp(0.0, 1.0);
            self.scroll = (at * max as f32).round() as usize;
        }
        let top = bar.top() + travel * self.scroll as f32 / max as f32;
        let handle = Rect::from_min_size(Pos2::new(bar.left(), top), Vec2::new(look.width, height));
        let lit = response.hovered() || response.dragged();
        let fill = if lit { &look.hovered } else { &look.handle };
        let painter = ui.painter();
        let corner = radius(look.rounding);
        theme.fill(painter, bar, corner, &look.background);
        theme.border(painter, bar, corner, look.border);
        theme.fill(painter, handle, corner, fill);
    }

    /// The mouse on the lines: it selects, moves and plays them.
    fn hold_lines(&mut self, ui: &egui::Ui, room: Rect, commands: &mut Vec<Command>) {
        let id = ui.scope_id().with("lines");
        let response = ui.interact(room, id, MOUSE);
        let (pos, pressed, released, modifiers, wheel) = ui.input(|input| {
            (
                input.pointer.interact_pos(),
                input.pointer.primary_pressed(),
                input.pointer.primary_released(),
                input.modifiers,
                input.smooth_scroll_delta().y,
            )
        });
        if response.hovered() && wheel != 0.0 {
            let moved = self.modern.wheel - wheel / 40.0 * WHEEL_ROWS;
            self.modern.wheel = moved.fract();
            self.scroll_by(moved.trunc() as isize);
        }
        let Some(pos) = pos else {
            return;
        };
        let row = ((pos.y - room.top()) / ROW).floor() as i32;
        let in_rows = (0..self.modern.rows as i32).contains(&row);
        let under = self
            .line(self.scroll + row.max(0) as usize)
            .filter(|_| in_rows);
        if response.contains_pointer() && ui.input(|input| input.pointer.any_pressed()) {
            self.active = Panel::Playlist;
            self.menu = None;
        }
        if pressed && response.is_pointer_button_down_on() {
            match under {
                Some(index) => self.hold(index, modifiers),
                None => self.playlist.select_none(),
            }
        }
        // Among the lines that are found, a place would mean nothing.
        if response.dragged_by(PointerButton::Primary) && !self.is_filtered() {
            self.drag_lines(ui.ctx(), row, self.modern.rows.saturating_sub(1));
        }
        if released {
            self.let_go();
        }
        if response.double_clicked()
            && let Some(index) = under
        {
            commands.push(Command::PlayIndex(index));
        }
        if response.secondary_clicked() {
            if let Some(index) = under {
                let id = self.playlist.entries()[index].id;
                if !self.playlist.is_selected(id) {
                    self.playlist.click(index, false, false);
                }
            }
            commands.push(Command::OpenMenu(Page::Lines));
        }
    }

    fn paint_lines(&self, ui: &egui::Ui, theme: &Dress, room: Rect) {
        let look = &theme.playlist;
        let entries = self.playlist.entries();
        let current = self.playlist.current_index();
        let pointer = ui.input(|input| input.pointer.hover_pos());
        let pointer = pointer.filter(|_| ui.rect_contains_pointer(room));
        for row in 0..self.modern.rows {
            let line = self.scroll + row;
            let Some(index) = self.line(line) else {
                break;
            };
            let entry = &entries[index];
            let top = room.top() + row as f32 * ROW;
            let place = Rect::from_x_y_ranges(room.x_range(), top..=top + ROW - 2.0);
            let usual = State {
                background: if line % 2 == 1 {
                    look.odd.clone()
                } else {
                    Fill::Plain(NONE)
                },
                color: look.text,
            };
            let is_current = current == Some(index);
            let state = if is_current {
                &look.playing
            } else if self.playlist.is_selected(entry.id) {
                &look.selected
            } else if pointer.is_some_and(|pos| place.contains(pos)) {
                &look.hovered
            } else {
                &usual
            };
            let painter = ui.painter();
            let corner = radius(look.line_rounding);
            theme.fill(painter, place, corner, &state.background);
            if is_current && self.playlist.is_selected(entry.id) {
                let stroke = egui::Stroke::new(1.0, color(look.details));
                painter.rect_stroke(place, corner, stroke, egui::StrokeKind::Inside);
            }
            let details = if is_current {
                state.color
            } else {
                look.details
            };
            let middle = place.center().y;
            let font = theme.font(ui, 14.0);
            let number = Pos2::new(place.left() + 28.0, middle);
            if is_current {
                let sign = Rect::from_center_size(number, Vec2::splat(18.0));
                theme.icon(painter, sign, Icon::Volume, color(details));
            } else {
                let text = (index + 1).to_string();
                let align = Align2::CENTER_CENTER;
                painter.text(number, align, text, font.clone(), color(details));
            }
            let mut right = place.right() - 16.0;
            if let Some(seconds) = entry.seconds {
                let at = Pos2::new(right, middle);
                let text = duration_text(seconds);
                let align = Align2::RIGHT_CENTER;
                let time = painter.text(at, align, text, font.clone(), color(details));
                right = time.left() - 12.0;
            }
            if let Some(queued) = self.playlist.queued(entry.id) {
                let at = Pos2::new(right, middle);
                let text = format!("[{}]", queued + 1);
                let align = Align2::RIGHT_CENTER;
                let queued = painter.text(at, align, text, font, color(theme.button.on));
                right = queued.left() - 12.0;
            }
            let text = Rect::from_min_max(
                Pos2::new(place.left() + 52.0, place.top()),
                Pos2::new(right, place.bottom()),
            );
            let title = self.playlist.title(entry);
            write_line(ui, text, &title, theme.font(ui, 15.0), state.color);
        }
    }
}
