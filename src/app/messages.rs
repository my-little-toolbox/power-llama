//! What the display of the player says for a while, in the place of the title.

use std::time::{Duration, Instant};

use super::App;
use crate::render::duration_text;

/// How long a message replaces the title, when it fits there.
pub(super) const MESSAGE: Duration = Duration::from_secs(4);

impl App {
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

    pub(super) fn show_volume(&mut self) {
        let percent = format!("{:.0}", self.config.volume * 100.0);
        self.show(self.i18n.format("display-volume", &[("percent", &percent)]));
    }

    pub(super) fn show_balance(&mut self) {
        let percent = format!("{:.0}", self.config.balance.abs() * 100.0);
        let key = if percent == "0" {
            "display-balance-center"
        } else if self.config.balance < 0.0 {
            "display-balance-left"
        } else {
            "display-balance-right"
        };
        self.show(self.i18n.format(key, &[("percent", &percent)]));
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
    pub(super) fn show_gain(&mut self, slider: usize) {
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
        self.show_gains(&band, gain);
    }

    pub(super) fn show_gains(&mut self, band: &str, gain: f32) {
        let values = [("band", band), ("gain", &format!("{gain:+.1}"))];
        self.show(self.i18n.format("display-equalizer", &values));
    }

    pub(super) fn show_state(&mut self, key: &str, on: bool) {
        let state = self
            .i18n
            .text(if on { "display-on" } else { "display-off" });
        self.show(self.i18n.format(key, &[("state", &state)]));
    }
}
