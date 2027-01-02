//! The small player of the modern view: what plays, and the buttons that one needs the most.

use eframe::egui::{self, Align2, FontId, PointerButton, Pos2, Rect, Sense, Vec2, ViewportCommand};

use super::icons::Icon;
use super::{Look, MOUSE, button, color, paint_box, write_line};
use crate::app::App;
use crate::app::command::Command;
use crate::app::menu::Page;
use crate::theme::Theme;

pub const SIZE: Vec2 = Vec2::new(412.0, 174.0);

const MARGIN: f32 = 12.0;
/// Between the cover and the rest.
const GAP: f32 = 16.0;

impl App {
    pub(super) fn show_small(&mut self, ui: &egui::Ui) -> Vec<Command> {
        let theme = Theme::dark_small();
        let mut commands = Vec::new();
        let whole = ui.max_rect();
        paint_box(ui, whole, &theme.window);
        // Below the rest: it moves the window from anywhere else.
        let held = ui.interact(whole, ui.scope_id().with("small player"), MOUSE);
        if held.double_clicked() {
            commands.push(Command::ToggleSmall);
        } else if held.drag_started_by(PointerButton::Primary) {
            ui.ctx().send_viewport_cmd(ViewportCommand::StartDrag);
        }
        if held.secondary_clicked() {
            commands.push(Command::OpenMenu(Page::Main));
        }
        let wheel = ui.input(|input| input.smooth_scroll_delta().y);
        if ui.rect_contains_pointer(whole) && wheel != 0.0 {
            commands.push(Command::ChangeVolume(wheel / 40.0 * 0.04));
        }

        let inside = whole.shrink(MARGIN);
        let cover = Rect::from_min_size(inside.min, Vec2::splat(inside.height()));
        self.show_cover(ui, theme, cover);
        let room = inside.with_min_x(cover.right() + GAP);

        let (top, rest) = room.split_top_bottom_at_y(room.top() + 28.0);
        let mut right = top.right();
        for (icon, key, command) in [
            (Icon::Close, "menu-exit", Command::Exit),
            (Icon::Large, "modern-large", Command::ToggleSmall),
        ] {
            let place =
                Rect::from_center_size(Pos2::new(right - 14.0, top.center().y), Vec2::splat(28.0));
            let look = Look {
                icon,
                size: 16.0,
                color: theme.title_bar.buttons,
            };
            if button(ui, theme, place, look, &self.i18n.text(key)) {
                commands.push(command);
            }
            right -= 28.0;
        }
        let (title, _) = self.song();
        let message = self.message.as_ref().map(|(text, _)| text.as_str());
        let text = message.unwrap_or(&title);
        write_line(
            ui,
            top.with_max_x(right - 4.0),
            text,
            18.0,
            theme.song.title,
        );

        let (line, _) = rest.split_top_bottom_at_y(rest.top() + 18.0);
        let (now, end) = self.times();
        let time = end.map_or(now.clone(), |end| format!("{now} / {end}"));
        let font = FontId::proportional(14.0);
        let time = ui.painter().text(
            line.right_center(),
            Align2::RIGHT_CENTER,
            time,
            font,
            color(theme.song.title),
        );
        if ui
            .interact(time, ui.scope_id().with("time"), Sense::CLICK)
            .clicked()
        {
            commands.push(Command::ToggleTime);
        }
        if let Some(artist) = &self.metadata.artist {
            let room = line.with_max_x(time.left() - 8.0);
            write_line(ui, room, artist, 14.0, theme.song.artist);
        }

        let slide = room.with_min_y(room.bottom() - 16.0);
        self.show_slide(ui, theme, slide);
        let center = Pos2::new(room.center().x, slide.top() - 33.0);
        let at = |x: f32, size: f32| {
            Rect::from_center_size(center + Vec2::new(x, 0.0), Vec2::splat(size))
        };
        for (x, icon, key, command) in [
            (-63.0, Icon::Previous, "menu-previous", Command::Previous),
            (63.0, Icon::Next, "menu-next", Command::Next),
        ] {
            let look = Look {
                icon,
                size: 26.0,
                color: theme.button.color,
            };
            if button(ui, theme, at(x, 44.0), look, &self.i18n.text(key)) {
                commands.push(command);
            }
        }
        self.show_main_button(ui, theme, at(0.0, 50.0), 26.0, &mut commands);
        commands
    }
}
