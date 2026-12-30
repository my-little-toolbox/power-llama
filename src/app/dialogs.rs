//! The windows about the program, its updates, and the current file.

use eframe::egui::{self, RichText, Vec2, ViewportBuilder, ViewportId};

use super::command::Command;
use super::{App, NAME, splash};
use crate::render::duration_text;
use crate::update::State;
use crate::update::release::REPOSITORY;

fn window(title: String, size: Vec2) -> ViewportBuilder {
    ViewportBuilder::default()
        .with_title(title)
        .with_inner_size(size)
        .with_resizable(false)
        .with_maximize_button(false)
}

/// The content of a window. Returns whether it stays open.
fn content(ui: &mut egui::Ui, add: impl FnOnce(&mut egui::Ui)) -> bool {
    let frame = egui::Frame::central_panel(ui.style()).inner_margin(16);
    egui::CentralPanel::default().frame(frame).show(ui, add);
    ui.input(|input| !input.key_pressed(egui::Key::Escape) && !input.viewport().close_requested())
}

impl App {
    pub(super) fn show_dialogs(&mut self, ctx: &egui::Context) {
        if self.about {
            self.show_about(ctx);
        }
        if self.info {
            self.show_info(ctx);
        }
    }

    fn show_about(&mut self, ctx: &egui::Context) {
        let builder = window(self.i18n.text("about-title"), Vec2::new(400.0, 420.0));
        let picture = self
            .about_picture
            .get_or_insert_with(|| splash::load(ctx, "about", splash::ABOUT_PICTURE))
            .id();
        let mut command = None;
        let id = ViewportId::from_hash_of("about");
        self.about = ctx.show_viewport_immediate(id, builder, |ui, _| {
            content(ui, |ui| {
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
                    command = self.show_update(ui);
                });
            })
        });
        if let Some(command) = command {
            self.execute(ctx, command);
        }
    }

    fn show_update(&self, ui: &mut egui::Ui) -> Option<Command> {
        let text = |key: &str| self.i18n.text(key);
        let check = |ui: &mut egui::Ui| {
            ui.button(text("update-check"))
                .clicked()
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
                    if ui.button(text("update-install")).clicked() {
                        return Some(Command::InstallUpdate(release));
                    }
                } else if ui.button(text("update-page")).clicked() {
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
                if ui.button(text("update-restart")).clicked() {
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
        let builder = window(self.i18n.text("info-title"), Vec2::new(460.0, 230.0));
        let id = ViewportId::from_hash_of("info");
        self.info = ctx.show_viewport_immediate(id, builder, |ui, _| {
            content(ui, |ui| match self.playlist.current() {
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
                    let lines = [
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
                    egui::Grid::new("info").num_columns(2).show(ui, |ui| {
                        for (key, value) in lines {
                            ui.label(RichText::new(self.i18n.text(key)).strong());
                            ui.add(egui::Label::new(value).wrap());
                            ui.end_row();
                        }
                    });
                }
            })
        });
    }
}
