//! The equalizer of the modern view, in the place of the playlist.

use eframe::egui::{self, Align2, Pos2, Rect, Role, Sense, Vec2, WidgetInfo};

use super::dress::Dress;
use super::{color, focus, radius, slide};
use crate::app::App;
use crate::app::command::Command;
use crate::app::menu::Page;
use crate::audio::equalizer::MAX_GAIN;

const HEADER: f32 = 58.0;
/// Below and above the slides, for the frequencies and the gains.
const LABELS: f32 = 30.0;

/// A button with a text, lit when it is on. Returns whether it was clicked, and its left edge.
fn chip(ui: &egui::Ui, theme: &Dress, right: Pos2, label: &str, on: bool) -> (bool, f32) {
    let font = theme.font(ui, 14.0);
    let (background, ink) = if on {
        ("accent", "on_accent")
    } else {
        ("field", "text")
    };
    let (background, ink) = (theme.colors[background], theme.colors[ink]);
    let text = ui
        .painter()
        .layout_no_wrap(label.to_owned(), font, color(ink));
    let size = Vec2::new(text.size().x + 28.0, 32.0);
    let place = Align2::RIGHT_CENTER.anchor_size(right, size);
    let response = ui.interact(place, ui.scope_id().with(label), Sense::click());
    response.widget_info(|| WidgetInfo::selected(Role::Button, true, on, label));
    ui.painter()
        .rect_filled(place, radius(16.0), color(background));
    let at = place.center() - text.size() / 2.0;
    ui.painter().galley(at, text, color(ink));
    let edge = if on { ink } else { theme.button.on };
    focus(ui, &response, 16.0, edge);
    (response.clicked(), place.left())
}

fn short(hertz: f32) -> String {
    if hertz >= 1000.0 {
        format!("{}k", hertz / 1000.0)
    } else {
        format!("{hertz}")
    }
}

impl App {
    pub(super) fn show_equalizer(
        &mut self,
        ui: &egui::Ui,
        theme: &Dress,
        panel: Rect,
        commands: &mut Vec<Command>,
    ) {
        let middle = panel.top() + 30.0;
        let look = &theme.playlist;
        let now = &self.config.equalizer;
        let mut right = panel.right() - 16.0;
        let chips = [
            ("modern-presets", false, Command::OpenMenu(Page::Presets)),
            ("modern-auto", now.auto, Command::ToggleEqualizerAuto),
            ("modern-on", now.on, Command::ToggleEqualizerOn),
        ];
        for (key, on, command) in chips {
            let at = Pos2::new(right, middle);
            let (clicked, left) = chip(ui, theme, at, &self.i18n.text(key), on);
            if clicked {
                commands.push(command);
            }
            right = left - 8.0;
        }

        let title = self.i18n.text("menu-equalizer");
        let (font, ink) = (theme.title_font(ui, 18.0), color(look.title));
        let title = ui.painter().layout_no_wrap(title, font, ink);
        let at = Pos2::new(panel.left() + 24.0, middle - title.size().y / 2.0);
        // The buttons need all the room of a small window.
        if at.x + title.size().x < right {
            ui.painter().galley(at, title, ink);
        }

        let hertz = now.frequencies.hertz();
        let mut labels = vec![self.i18n.text("display-preamp")];
        labels.extend(hertz.map(short));
        let room = Rect::from_min_max(
            Pos2::new(panel.left() + 16.0, panel.top() + HEADER + LABELS),
            Pos2::new(panel.right() - 16.0, panel.bottom() - 12.0 - LABELS),
        );
        // The first one takes two places: it is not a band.
        let step = room.width() / (labels.len() + 1) as f32;
        for (slider, label) in labels.iter().enumerate() {
            let x = if slider == 0 {
                room.left() + step * 0.8
            } else {
                room.left() + step * (slider as f32 + 1.5)
            };
            let gain = match slider {
                0 => self.config.equalizer.preamp,
                band => self.config.equalizer.bands[band - 1],
            };
            let font = theme.font(ui, 13.0);
            let painter = ui.painter();
            let ink = color(look.details);
            let above = Pos2::new(x, room.top() - 16.0);
            let text = format!("{gain:+.1}");
            painter.text(above, Align2::CENTER_CENTER, text, font.clone(), ink);
            let below = Pos2::new(x, room.bottom() + 18.0);
            painter.text(below, Align2::CENTER_CENTER, label, font, color(look.text));

            let place = Rect::from_center_size(
                Pos2::new(x, room.center().y),
                Vec2::new(step.min(36.0), room.height()),
            );
            let at = (gain + MAX_GAIN) / (2.0 * MAX_GAIN);
            let (moved, response) =
                slide(ui, theme, place, &theme.equalizer, Some(at), label, true);
            let gain = if response.double_clicked() {
                Some(0.0)
            } else {
                moved.map(|at| {
                    let gain = (at * 2.0 - 1.0) * MAX_GAIN;
                    // The middle is easy to find again.
                    if gain.abs() < 0.5 { 0.0 } else { gain }
                })
            };
            if let Some(gain) = gain {
                match slider {
                    0 => self.config.equalizer.preamp = gain,
                    band => self.config.equalizer.bands[band - 1] = gain,
                }
                self.apply_sound();
                self.show_gain(slider);
            }
        }
    }
}
