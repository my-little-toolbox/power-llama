//! The windows about the program, its updates, and the current file.

use eframe::egui::{self, RichText, Vec2};

use super::command::Command;
use super::window::{self, Look};
use super::{App, NAME, splash};
use crate::render::duration_text;
use crate::update::State;
use crate::update::release::REPOSITORY;

impl App {
    pub(super) fn show_dialogs(&mut self, ctx: &egui::Context) {
        self.show_about(ctx);
        self.show_info(ctx);
        self.show_browser(ctx);
    }

    fn show_about(&mut self, ctx: &egui::Context) {
        let Some(mut window) = self.about.take() else {
            return;
        };
        let look = self.look(ctx);
        let picture = self
            .about_picture
            .get_or_insert_with(|| splash::load(ctx, "about", splash::ABOUT_PICTURE))
            .id();
        let mut command = None;
        let title = self.i18n.text("about-title");
        let frame = ("about", title.as_str(), Vec2::new(380.0, 390.0));
        let open = window::show(ctx, &self.skin, &look, &mut window, frame, |ui| {
            ui.vertical_centered(|ui| {
                ui.image((picture, splash::ABOUT_SIZE));
                ui.add_space(8.0);
                let version = env!("CARGO_PKG_VERSION");
                ui.label(
                    RichText::new(format!("{NAME} {version}"))
                        .size(20.0)
                        .strong(),
                );
                ui.label(self.i18n.text("about-description"));
                ui.hyperlink(REPOSITORY);
                ui.add_space(4.0);
                ui.label(RichText::new(self.i18n.text("about-disclaimer")).weak());
                ui.add_space(8.0);
                ui.separator();
                ui.add_space(8.0);
                command = self.show_update(ui, &look);
            });
        });
        self.about = open.then_some(window);
        if let Some(command) = command {
            self.execute(ctx, command);
        }
    }

    fn show_update(&self, ui: &mut egui::Ui, look: &Look) -> Option<Command> {
        let text = |key: &str| self.i18n.text(key);
        let check = |ui: &mut egui::Ui| {
            look.button(ui, &text("update-check"))
                .then_some(Command::CheckUpdates)
        };
        match self.updater.state() {
            State::Idle => return check(ui),
            State::Checking => _ = ui.label(text("update-checking")),
            State::UpToDate => {
                ui.label(text("update-up-to-date"));
                return check(ui);
            }
            State::NoRelease => {
                ui.label(text("update-none"));
                return check(ui);
            }
            State::Available(release) => {
                let version = [("version", release.version.as_str())];
                ui.label(self.i18n.format("update-available", &version));
                if release.package.is_some() {
                    if look.button(ui, &text("update-install")) {
                        return Some(Command::InstallUpdate(release));
                    }
                } else if look.button(ui, &text("update-page")) {
                    return Some(Command::OpenPage(release.page()));
                }
            }
            State::Downloading(version, percent) => {
                let values = [
                    ("version", version.as_str()),
                    ("percent", &percent.to_string()),
                ];
                ui.label(self.i18n.format("update-downloading", &values));
                ui.add(egui::ProgressBar::new(f32::from(percent) / 100.0));
            }
            State::Installed(version) => {
                ui.label(
                    self.i18n
                        .format("update-installed", &[("version", &version)]),
                );
                if look.button(ui, &text("update-restart")) {
                    return Some(Command::Restart);
                }
            }
            State::Failed(error) => {
                let (key, detail) = error.message();
                let error = self.i18n.format(key, &[("detail", &detail)]);
                ui.label(self.i18n.format("update-failed", &[("error", &error)]));
                return check(ui);
            }
        }
        None
    }

    fn show_info(&mut self, ctx: &egui::Context) {
        let Some(mut window) = self.info.take() else {
            return;
        };
        let look = self.look(ctx);
        let title = self.i18n.text("info-title");
        let names = !self.metadata.samples.is_empty() || !self.metadata.instruments.is_empty();
        let height = if names { 380.0 } else { 190.0 };
        let frame = ("info", title.as_str(), Vec2::new(440.0, height));
        let open = window::show(ctx, &self.skin, &look, &mut window, frame, |ui| match self
            .playlist
            .current()
        {
            None => _ = ui.label(self.i18n.text("info-none")),
            Some(entry) => {
                let metadata = &self.metadata;
                let number = |n: Option<u32>| n.map_or("?".to_owned(), |n| n.to_string());
                let format = [
                    ("kbps", number(metadata.kbps)),
                    ("hertz", number(metadata.hertz)),
                    ("channels", number(metadata.channels.map(u32::from))),
                ];
                let format = format.each_ref().map(|(key, value)| (*key, value.as_str()));
                let mut lines = vec![
                    ("info-file", entry.path.display().to_string()),
                    ("info-artist", metadata.artist.clone().unwrap_or_default()),
                    ("info-song", metadata.title.clone().unwrap_or_default()),
                    ("info-album", metadata.album.clone().unwrap_or_default()),
                    (
                        "info-duration",
                        self.duration().map(duration_text).unwrap_or_default(),
                    ),
                    (
                        "info-format",
                        self.i18n.format("info-format-value", &format),
                    ),
                ];
                for (key, names) in [
                    ("info-samples", &metadata.samples),
                    ("info-instruments", &metadata.instruments),
                ] {
                    if !names.is_empty() {
                        lines.push((key, names.join("\n")));
                    }
                }
                egui::ScrollArea::vertical().show(ui, |ui| {
                    egui::Grid::new("info").num_columns(2).show(ui, |ui| {
                        for (key, value) in lines {
                            let key = RichText::new(self.i18n.text(key)).strong();
                            let top = egui::Layout::top_down(egui::Align::Min);
                            ui.with_layout(top, |ui| ui.add(egui::Label::new(key).extend()));
                            ui.with_layout(top, |ui| ui.add(egui::Label::new(value).wrap()));
                            ui.end_row();
                        }
                    });
                });
            }
        });
        self.info = open.then_some(window);
    }
}
