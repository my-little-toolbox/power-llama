//! The settings and the playlist, written a little after they change.

use std::time::Instant;

use eframe::egui;

use super::App;
use crate::config;
use crate::playlist::formats;

impl App {
    pub(super) fn save_later(&mut self, ctx: &egui::Context) {
        let titles = self.titles_changed && self.reader.is_idle();
        if self.config == self.saved && !self.playlist_changed && !titles {
            self.changed = None;
            return;
        }
        let since = *self.changed.get_or_insert_with(Instant::now);
        if since.elapsed() >= config::SAVE_DELAY && self.pressed.is_none() {
            self.save();
        } else {
            ctx.request_repaint_after(config::SAVE_DELAY);
        }
    }

    pub(super) fn save(&mut self) {
        self.changed = None;
        if self.config != self.saved {
            let result = self.config.save(&self.folders.config_file());
            self.report(result);
            // Even after a failure: not again until the next change.
            self.saved = self.config.clone();
        }
        let titles = std::mem::take(&mut self.titles_changed);
        if std::mem::take(&mut self.playlist_changed) || titles {
            let path = self.folders.playlist_file();
            let folder = path.parent().map_or(Ok(()), std::fs::create_dir_all);
            let result = folder.and_then(|()| formats::write(&path, self.playlist.entries()));
            self.report(result);
        }
    }
}
