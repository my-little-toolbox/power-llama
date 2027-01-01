//! What the display of the player says for a while, in the place of the title.

use std::time::{Duration, Instant};

use eframe::egui::{self, Pos2, ViewportId};

use super::surface::{Surface, is_visible};
use super::{App, Panel};
use crate::config::Config;
use crate::render::duration_text;
use crate::render::layout::Widget;
use crate::render::main_window::Playback;

/// How long a message replaces the title, when it fits there.
pub(super) const MESSAGE: Duration = Duration::from_secs(4);

/// What the mouse can be on.
#[derive(Debug, Clone, Copy, PartialEq)]
enum Target {
    Part(Panel, Widget),
    /// Of an open menu of the playlist: the menu, then the item from top to bottom.
    Item(usize, i32),
}

impl Target {
    fn panel(self) -> Panel {
        match self {
            Self::Part(panel, _) => panel,
            Self::Item(..) => Panel::Playlist,
        }
    }
}

/// What the mouse is on, and since when.
#[derive(Default)]
pub(super) struct Hover {
    on: Option<(Target, Instant)>,
    /// It was clicked: the title comes back, until the mouse goes elsewhere.
    used: bool,
}

impl Hover {
    /// Whether the mouse is on something else than before.
    fn follow(&mut self, target: Option<Target>, used: bool, now: Instant) -> bool {
        let moved = self.on.map(|(on, _)| on) != target;
        if moved {
            self.on = target.map(|target| (target, now));
            self.used = false;
        }
        self.used |= used;
        moved
    }

    /// What to explain, unless a message came after the mouse.
    fn explained(&self, message: Option<Instant>) -> Option<Target> {
        let (target, since) = self.on.filter(|_| !self.used)?;
        message.is_none_or(|at| at < since).then_some(target)
    }
}

/// What a click does. Slides say their value instead: see `App::hint`.
fn hint_key(target: Target, config: &Config) -> Option<&'static str> {
    let either = |on, yes, no| if on { yes } else { no };
    let equalizer = either(
        config.equalizer.visible,
        "display-hint-equalizer-hide",
        "display-hint-equalizer-show",
    );
    let playlist = either(
        config.playlist.visible,
        "display-hint-playlist-hide",
        "display-hint-playlist-show",
    );
    let (panel, widget) = match target {
        Target::Part(panel, widget) => (panel, widget),
        Target::Item(menu, item) => return Some(item_key(menu, item)),
    };
    Some(match widget {
        Widget::Options | Widget::ClutterO => "display-letter-options",
        Widget::Minimize => "display-hint-minimize",
        Widget::Shade => {
            let shade = match panel {
                Panel::Main => config.main_shade,
                Panel::Equalizer => config.equalizer.shade,
                Panel::Playlist => config.playlist.shade,
            };
            either(shade, "display-hint-unshade", "menu-shade")
        }
        Widget::Close => match panel {
            Panel::Main => "menu-exit",
            Panel::Equalizer => equalizer,
            Panel::Playlist => playlist,
        },
        Widget::ClutterA => either(
            config.always_on_top,
            "display-letter-not-on-top",
            "display-letter-on-top",
        ),
        Widget::ClutterI => "display-letter-info",
        Widget::ClutterD => either(
            config.double_size,
            "display-letter-normal-size",
            "display-letter-double-size",
        ),
        Widget::ClutterV => "display-letter-visualizer",
        Widget::Time => either(
            config.time_remaining,
            "display-hint-time-elapsed",
            "menu-time-remaining",
        ),
        Widget::Visualizer => "display-hint-visualizer",
        Widget::Position => "display-hint-position",
        Widget::EqualizerButton => equalizer,
        Widget::PlaylistButton => playlist,
        Widget::Previous => "menu-previous",
        Widget::Play => "menu-play",
        Widget::Pause => "menu-pause",
        Widget::Stop => "menu-stop",
        Widget::Next => "menu-next",
        Widget::Eject => "menu-open-files",
        Widget::Shuffle => either(
            config.shuffle,
            "display-hint-shuffle-off",
            "display-hint-shuffle-on",
        ),
        Widget::Repeat => either(
            config.repeat,
            "display-hint-repeat-off",
            "display-hint-repeat-on",
        ),
        Widget::About => "menu-about",
        Widget::EqOn => either(
            config.equalizer.on,
            "display-hint-equalizer-off",
            "display-hint-equalizer-on",
        ),
        Widget::EqAuto => either(
            config.equalizer.auto,
            "display-hint-auto-off",
            "display-hint-auto-on",
        ),
        Widget::EqPresets => "display-hint-presets",
        Widget::Scroll | Widget::ScrollUp | Widget::ScrollDown => "display-hint-scroll",
        Widget::Resize => "display-hint-resize",
        Widget::Menu(0) => "display-hint-add",
        Widget::Menu(1) => "display-hint-remove",
        Widget::Menu(2) => "display-hint-select",
        Widget::Menu(3) => "display-hint-misc",
        Widget::Menu(_) => "display-hint-list",
        Widget::Volume
        | Widget::Balance
        | Widget::EqSlider(_)
        | Widget::EqAll(_)
        | Widget::Row(_)
        | Widget::Title => return None,
    })
}

/// The items are those of `App::press_playlist_menu`.
fn item_key(menu: usize, item: i32) -> &'static str {
    match (menu, item) {
        (0, 0) => "display-hint-add-address",
        (0, 1) => "display-hint-add-folder",
        (0, _) => "display-hint-add-files",
        (1, 0) => "display-hint-remove-others",
        (1, 1) => "display-hint-remove-all",
        (1, 2) => "display-hint-crop",
        (1, _) => "display-hint-remove-selected",
        (2, 0) => "display-hint-select-invert",
        (2, 1) => "display-hint-select-none",
        (2, _) => "display-hint-select-all",
        (3, 0) => "display-hint-sort",
        (3, 1) => "display-letter-info",
        (3, _) => "display-hint-others",
        (_, 0) => "display-hint-list-new",
        (_, 1) => "display-hint-list-save",
        (_, _) => "display-hint-list-load",
    }
}

impl App {
    /// `pointer`: in this window, if it is there.
    pub(super) fn follow_hover(
        &mut self,
        ctx: &egui::Context,
        surface: &Surface,
        pointer: Option<Pos2>,
    ) {
        let under = pointer.and_then(|pos| surface.locate(pos));
        let target = under.and_then(|(panel, x, y)| match self.playlist_menu {
            // A click elsewhere only closes the menu.
            Some(menu) => (panel == Panel::Playlist)
                .then(|| self.playlist_menu_item(x, y))?
                .map(|item| Target::Item(menu, item)),
            None => Some(Target::Part(panel, self.widget(panel, x, y))),
        });
        // The mouse may be in another window, which knows better.
        let here = |target: Target| surface.place(target.panel()).is_some();
        if target.is_none() && !self.hover.on.is_some_and(|(on, _)| here(on)) {
            return;
        }
        let pressed = self.pressed.map(|(_, pressed)| pressed);
        let used = match target {
            // The click that opened the menu is not for its items.
            Some(Target::Item(..)) => false,
            // The mouse slides from one to another with its button down, and they still say what they do.
            Some(Target::Part(_, widget)) if widget.is_letter() => {
                pressed.is_some_and(|pressed| !pressed.is_letter())
            }
            // A quick click begins and ends between two pictures.
            _ => pressed.is_some() || ctx.input(|input| input.pointer.primary_pressed()),
        };
        if self.hover.follow(target, used, Instant::now()) {
            // The title is in the main window, already drawn when the mouse is in another one.
            ctx.request_repaint_of(ViewportId::ROOT);
        }
    }

    /// What the part under the mouse does.
    pub(super) fn hint(&self) -> Option<String> {
        let message = self.message.as_ref().map(|(_, since)| *since);
        let target = self.hover.explained(message)?;
        // Its window may have closed under the mouse.
        if !is_visible(&self.config, target.panel()) {
            return None;
        }
        match target {
            Target::Part(_, Widget::Volume) => Some(self.volume_text()),
            Target::Part(_, Widget::Balance) => Some(self.balance_text()),
            Target::Part(_, Widget::EqSlider(slider)) => Some(self.gain_text(slider)),
            Target::Part(_, Widget::EqAll(gain)) => {
                let gain = if gain == 0 {
                    "0".to_owned()
                } else {
                    format!("{gain:+}")
                };
                let values = [("gain", gain.as_str())];
                Some(self.i18n.format("display-hint-all-bands", &values))
            }
            // It is not there.
            Target::Part(_, Widget::Position)
                if self.playback == Playback::Stopped || self.duration().is_none() =>
            {
                None
            }
            target => hint_key(target, &self.config).map(|key| self.i18n.text(key)),
        }
    }

    /// Shows a message in the place of the title for a while.
    pub(super) fn show(&mut self, message: String) {
        self.message = Some((message, Instant::now()));
    }

    pub(super) fn report(&mut self, result: std::io::Result<()>) {
        if let Err(e) = result {
            self.show(
                self.i18n
                    .format("display-cannot-save", &[("error", &e.to_string())]),
            );
        }
    }

    fn volume_text(&self) -> String {
        let percent = format!("{:.0}", self.config.volume * 100.0);
        self.i18n.format("display-volume", &[("percent", &percent)])
    }

    pub(super) fn show_volume(&mut self) {
        self.show(self.volume_text());
    }

    fn balance_text(&self) -> String {
        let percent = format!("{:.0}", self.config.balance.abs() * 100.0);
        let key = if percent == "0" {
            "display-balance-center"
        } else if self.config.balance < 0.0 {
            "display-balance-left"
        } else {
            "display-balance-right"
        };
        self.i18n.format(key, &[("percent", &percent)])
    }

    pub(super) fn show_balance(&mut self) {
        self.show(self.balance_text());
    }

    pub(super) fn show_seek(&mut self, position: f32) {
        let duration = self.duration().unwrap_or(0);
        let values = [
            (
                "position",
                duration_text((position * duration as f32) as u64),
            ),
            ("duration", duration_text(duration)),
            ("percent", format!("{:.0}", position * 100.0)),
        ];
        let values = values.each_ref().map(|(key, value)| (*key, value.as_str()));
        self.show(self.i18n.format("display-seek", &values));
    }

    /// `slider`: 0 is the preamp, then the bands.
    fn gain_text(&self, slider: usize) -> String {
        let equalizer = &self.config.equalizer;
        let (band, gain) = if slider == 0 {
            (self.i18n.text("display-preamp"), equalizer.preamp)
        } else {
            let band = match equalizer.frequencies.hertz()[slider - 1] {
                f if f >= 1000.0 => format!("{}KHz", f / 1000.0),
                f => format!("{f}Hz"),
            };
            (band, equalizer.bands[slider - 1])
        };
        self.gains_text(&band, gain)
    }

    pub(super) fn show_gain(&mut self, slider: usize) {
        self.show(self.gain_text(slider));
    }

    fn gains_text(&self, band: &str, gain: f32) -> String {
        let values = [("band", band), ("gain", &format!("{gain:+.1}"))];
        self.i18n.format("display-equalizer", &values)
    }

    pub(super) fn show_gains(&mut self, band: &str, gain: f32) {
        self.show(self.gains_text(band, gain));
    }

    pub(super) fn show_state(&mut self, key: &str, on: bool) {
        let state = self
            .i18n
            .text(if on { "display-on" } else { "display-off" });
        self.show(self.i18n.format(key, &[("state", &state)]));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;

    use crate::i18n::I18n;
    use crate::render::layout::{self, PlaylistSize, eq_widget, main_widget};
    use crate::skin::sprites::playlist::MENUS;
    use crate::skin::text::{self, CHAR_WIDTH};

    #[test]
    fn a_hint_leaves_after_a_click_or_a_message() {
        let start = Instant::now();
        let at = |seconds| start + Duration::from_secs(seconds);
        let play = Some(Target::Part(Panel::Main, Widget::Play));
        let pause = Some(Target::Part(Panel::Main, Widget::Pause));
        let mut hover = Hover::default();
        assert_eq!(hover.explained(None), None);

        assert!(hover.follow(play, false, at(1)));
        assert_eq!(hover.explained(None), play);
        // The message was there before the mouse, then comes after it.
        assert_eq!(hover.explained(Some(at(0))), play);
        assert!(!hover.follow(play, false, at(3)));
        assert_eq!(hover.explained(Some(at(2))), None);

        hover.follow(play, true, at(4));
        hover.follow(play, false, at(5));
        assert_eq!(hover.explained(None), None);
        hover.follow(pause, false, at(6));
        assert_eq!(hover.explained(None), pause);
        hover.follow(None, false, at(7));
        assert_eq!(hover.explained(None), None);
    }

    #[test]
    fn everything_that_reacts_has_a_hint_that_fits() {
        let mut on = Config {
            always_on_top: true,
            double_size: true,
            time_remaining: true,
            shuffle: true,
            repeat: true,
            ..Config::default()
        };
        on.equalizer.visible = true;
        on.equalizer.on = true;
        on.equalizer.auto = true;
        on.equalizer.shade = true;
        on.playlist.visible = true;
        on.playlist.shade = true;
        let mut off = Config::default();
        off.equalizer.visible = false;
        off.equalizer.on = false;
        off.playlist.visible = false;

        let mut targets = Vec::new();
        for (menu, (.., count)) in MENUS.into_iter().enumerate() {
            targets.extend((0..count).map(|item| Target::Item(menu, item)));
        }
        let playlist = PlaylistSize::new(0, 0, false);
        for y in 0..layout::HEIGHT {
            for x in 0..layout::WIDTH {
                targets.extend([
                    Target::Part(Panel::Main, main_widget(x, y, false)),
                    Target::Part(Panel::Equalizer, eq_widget(x, y, false)),
                    Target::Part(Panel::Playlist, playlist.widget(x, y)),
                ]);
            }
        }
        targets.dedup();

        let i18n = I18n::new(Some("en"), &[PathBuf::new(), PathBuf::new()]);
        let room = (layout::TITLE_TEXT.w / CHAR_WIDTH) as usize;
        for target in targets {
            if let Target::Part(
                _,
                // Nothing to say, or their value.
                Widget::Title
                | Widget::Row(_)
                | Widget::Volume
                | Widget::Balance
                | Widget::EqSlider(_)
                | Widget::EqAll(_),
            ) = target
            {
                continue;
            }
            for config in [&on, &off] {
                let key = hint_key(target, config).unwrap_or_else(|| panic!("{target:?}"));
                assert!(text::width(&i18n.text(key)) <= room, "{key}");
            }
        }
    }
}
