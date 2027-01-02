//! The themes of the modern view: the one that is shown, and what makes others.

use std::path::{Path, PathBuf};
use std::rc::Rc;

use eframe::egui::color_picker::{Alpha, color_picker_color32};
use eframe::egui::{self, Key, Sense, Stroke, StrokeKind, TextEdit, Vec2};

use super::App;
use super::command::{Command, open};
use super::dialogs::Paste;
use super::files::Request;
use super::modern::dress::{Dress, color, dresses};
use super::window::{self, Window};
use crate::config::{clean_name, is_skin, write_atomically};
use crate::theme::package::{Drawing, Error, Problem, is_picture, is_theme};
use crate::theme::{Color, Package, Watch};

const FIELD: f32 = 190.0;
const PICKER: f32 = 200.0;

pub(super) struct Themes {
    pub large: Rc<Dress>,
    pub small: Rc<Dress>,
    shown: Package,
    /// Of a theme that someone is making.
    watch: Option<Watch>,
    draft: Option<Draft>,
}

/// The window that makes a theme. The player shows it at once, and nothing is written until the end.
struct Draft {
    window: Window,
    name: String,
    background: Choice,
    accent: Choice,
    /// Whether the picker changes the accent, rather than the background.
    picks_accent: bool,
    picture: Option<Drawing>,
}

/// A color, and the text of its field: what is typed there may not be a color yet.
struct Choice {
    color: Color,
    text: String,
}

impl Choice {
    fn new(color: Color) -> Self {
        let Color([r, g, b, _]) = color;
        let color = Color([r, g, b, 255]);
        Self {
            color,
            text: color.text(),
        }
    }

    /// Its field, and a sample that opens the picker. Returns whether it was clicked, and whether it changed.
    fn show(&mut self, ui: &mut egui::Ui, is_picked: bool) -> (bool, bool) {
        let height = ui.spacing().interact_size.y;
        let (place, sample) = ui.allocate_exact_size(Vec2::new(40.0, height), Sense::click());
        ui.painter().rect_filled(place, 2.0, color(self.color));
        let visuals = ui.visuals();
        let (width, ink) = if is_picked || sample.has_focus() {
            (2.0, visuals.text_color())
        } else {
            (1.0, visuals.weak_text_color())
        };
        ui.painter()
            .rect_stroke(place, 2.0, Stroke::new(width, ink), StrokeKind::Inside);
        let field = ui.add(TextEdit::singleline(&mut self.text).desired_width(80.0));
        let typed = field.changed().then(|| Color::parse(self.text.trim()));
        let typed = typed.flatten().map(|color| Choice::new(color).color);
        if let Some(color) = typed {
            self.color = color;
        }
        let is_clicked = sample.clicked() || field.gained_focus();
        (is_clicked, typed.is_some())
    }

    fn pick(&mut self, ui: &mut egui::Ui) -> bool {
        let mut now = color(self.color);
        ui.spacing_mut().slider_width = PICKER;
        let changed = color_picker_color32(ui, &mut now, Alpha::Opaque);
        if changed {
            *self = Self::new(Color(now.to_array()));
        }
        changed
    }
}

impl Themes {
    pub fn new(ctx: &egui::Context) -> Self {
        let shown = Package::dark();
        let (large, small) = dresses(ctx, &shown, None);
        Self {
            large,
            small,
            shown,
            watch: None,
            draft: None,
        }
    }

    /// What is wrong in the file of the one that is shown.
    pub fn problems(&self) -> &[Problem] {
        &self.shown.problems
    }

    pub fn name(&self) -> &str {
        &self.shown.name
    }
}

impl Draft {
    fn package(&self) -> Package {
        let (background, accent) = (self.background.color, self.accent.color);
        Package::sketch(self.name.trim(), background, accent, self.picture.as_ref())
    }

    fn take_picture(&mut self, picture: Drawing) {
        self.background = Choice::new(picture.sample.background);
        self.accent = Choice::new(picture.sample.accent);
        self.picture = Some(picture);
    }
}

impl App {
    fn wear(&mut self, package: Package) {
        let themes = &mut self.themes;
        (themes.large, themes.small) = dresses(&self.ctx, &package, Some(&themes.large));
        let (text, title) = (package.text_font.clone(), package.title_font.clone());
        self.fonts.request_theme(text, title);
        themes.shown = package;
        self.ctx.request_repaint();
    }

    /// Shows a theme, and follows its changes when it is a folder.
    fn wear_from(&mut self, path: Option<&Path>) -> Result<(), Error> {
        let package = path.map_or_else(|| Ok(Package::dark()), Package::read)?;
        self.wear(package);
        self.themes.watch = path.filter(|path| path.is_dir()).map(|path| {
            let ctx = self.ctx.clone();
            Watch::new(path.to_owned(), move || ctx.request_repaint())
        });
        Ok(())
    }

    /// The one of the settings.
    pub(super) fn wear_chosen(&mut self) {
        let path = self.config.modern.theme.clone();
        if let Err(error) = self.wear_from(path.as_deref()) {
            self.show_theme_error(&error);
            let _ = self.wear_from(None);
        }
    }

    fn show_theme_error(&mut self, error: &Error) {
        let error = [("error", &*error.to_string())];
        self.show(self.i18n.format("display-cannot-load-theme", &error));
    }

    /// `None`: that of the program. It is seen at once, also from the classic windows.
    pub(super) fn set_theme(&mut self, ctx: &egui::Context, path: Option<&Path>) {
        if let Err(error) = self.wear_from(path) {
            return self.show_theme_error(&error);
        }
        self.themes.draft = None;
        let installed = path.map(|path| {
            let installed = self.folders.install_theme(path);
            installed.unwrap_or_else(|_| path.to_owned())
        });
        self.config.modern.theme = installed;
        if !self.config.modern.on {
            self.toggle_modern(ctx);
        }
        self.tell_theme();
    }

    fn tell_theme(&mut self) {
        let text = match self.themes.problems().first() {
            Some(problem) => {
                let line = problem.line.to_string();
                let values = [("line", line.as_str()), ("problem", &problem.text)];
                self.i18n.format("themes-line", &values)
            }
            None => {
                let name = match &self.config.modern.theme {
                    Some(_) => self.themes.name().to_owned(),
                    None => self.i18n.text("themes-dark"),
                };
                self.i18n.format("display-theme", &[("name", &name)])
            }
        };
        self.show(text);
    }

    /// Shows what changed in the files of the theme.
    pub(super) fn poll_theme(&mut self) {
        let changed = self.themes.watch.as_ref().and_then(Watch::next);
        match changed {
            Some(_) if self.themes.draft.is_some() => {}
            Some(Ok(package)) => {
                self.wear(package);
                self.tell_theme();
            }
            // What was shown stays.
            Some(Err(error)) => self.show_theme_error(&error),
            None => {}
        }
    }

    /// Takes a skin or a theme among files that were dropped. Returns whether there was one.
    pub(super) fn take_look(&mut self, ctx: &egui::Context, files: &[PathBuf]) -> bool {
        if let Some(theme) = files.iter().find(|path| is_theme(path)) {
            self.set_theme(ctx, Some(theme));
        } else if let Some(skin) = files.iter().find(|path| is_skin(path)) {
            self.load_skin(skin);
        } else if self.config.modern.on
            && let [picture] = files
            && is_picture(picture)
        {
            self.draft_from(ctx, picture);
        } else {
            return false;
        }
        true
    }

    pub(super) fn new_theme(&mut self, ctx: &egui::Context) {
        if !self.config.modern.on {
            self.toggle_modern(ctx);
        }
        let colors = &self.themes.large.colors;
        self.themes.draft = Some(Draft {
            window: Window::default(),
            name: self.i18n.text("themes-my-theme"),
            background: Choice::new(colors["background"]),
            accent: Choice::new(colors["accent"]),
            picks_accent: false,
            picture: None,
        });
        self.show_draft();
    }

    pub(super) fn draft_from(&mut self, ctx: &egui::Context, picture: &Path) {
        let drawing = match Drawing::read(picture) {
            Ok(drawing) => drawing,
            Err(error) => return self.show_theme_error(&error),
        };
        if self.themes.draft.is_none() {
            self.new_theme(ctx);
        }
        if let Some(draft) = &mut self.themes.draft {
            draft.take_picture(drawing);
        }
        self.show_draft();
    }

    fn show_draft(&mut self) {
        if let Some(draft) = &self.themes.draft {
            self.wear(draft.package());
        }
    }

    /// Writes a theme in a folder of its own, and shows it from there.
    fn add_theme(&mut self, ctx: &egui::Context, theme: &Package) -> bool {
        let folder = self.folders.new_theme(&theme.name);
        let result = theme.write(&folder);
        let written = result.is_ok();
        self.report(result);
        if written {
            self.set_theme(ctx, Some(&folder));
        }
        written
    }

    pub(super) fn copy_theme(&mut self, ctx: &egui::Context) {
        let name = match &self.config.modern.theme {
            Some(_) => self.themes.name().to_owned(),
            None => self.i18n.text("themes-dark"),
        };
        let name = self.i18n.format("themes-copy-name", &[("name", &name)]);
        let copy = self.themes.shown.with_everything(&name);
        if self.add_theme(ctx, &copy)
            && let Some(folder) = &self.config.modern.theme
        {
            open(folder);
        }
    }

    pub(super) fn export_theme(&mut self, path: &Path) {
        let result = self.themes.shown.pack().map_err(std::io::Error::other);
        let result = result.and_then(|bytes| write_atomically(path, bytes));
        self.report(result);
    }

    /// Of the file to export.
    pub(super) fn theme_file(&self) -> String {
        clean_name(self.themes.name(), "theme") + ".poncho"
    }

    pub(super) fn show_new_theme(&mut self, ctx: &egui::Context) {
        let Some(mut draft) = self.themes.draft.take() else {
            return;
        };
        let look = self.look(ctx);
        let title = self.i18n.text("themes-title");
        let frame = ("new theme", title.as_str(), Vec2::new(290.0, 380.0));
        let mut window = std::mem::take(&mut draft.window);
        let mut paste = Paste::new(ctx);
        let (mut changed, mut create, mut cancel, mut ask) = (false, false, false, false);
        let open = window::show_whole(ctx, &look, &mut window, frame, |ui| {
            paste.give(ui);
            let text = |key: &str| self.i18n.text(key);
            let labels = [
                text("themes-name"),
                text("themes-picture"),
                text("themes-background"),
                text("themes-accent"),
            ];
            let width = window::widest(ui, &labels) + 12.0;
            let height = ui.spacing().interact_size.y;
            let [name, picture, background, accent] = &labels;
            ui.spacing_mut().item_spacing.y = 8.0;
            ui.horizontal(|ui| {
                window::cell(ui, width, height, name);
                ui.add(TextEdit::singleline(&mut draft.name).desired_width(FIELD));
            });
            ui.horizontal(|ui| {
                window::cell(ui, width, height, picture);
                ask = look.button(ui, &text("themes-choose"));
                if draft.picture.is_some() && look.button(ui, &text("themes-no-picture")) {
                    draft.picture = None;
                    changed = true;
                }
            });
            for (label, choice, is_accent) in [
                (background, &mut draft.background, false),
                (accent, &mut draft.accent, true),
            ] {
                ui.horizontal(|ui| {
                    window::cell(ui, width, height, label);
                    let is_picked = draft.picks_accent == is_accent;
                    let (clicked, typed) = choice.show(ui, is_picked);
                    if clicked {
                        draft.picks_accent = is_accent;
                    }
                    changed |= typed;
                });
            }
            let picked = if draft.picks_accent {
                &mut draft.accent
            } else {
                &mut draft.background
            };
            changed |= picked.pick(ui);
            ui.add_space(6.0);
            ui.horizontal(|ui| {
                let enter = ui.input(|input| input.key_pressed(Key::Enter));
                create = look.button(ui, &text("themes-create")) || enter;
                cancel = look.button(ui, &text("themes-cancel"));
            });
        });
        draft.window = window;
        if cancel || !open {
            return self.wear_chosen();
        }
        if create {
            if draft.name.trim().is_empty() {
                draft.name = self.i18n.text("themes-my-theme");
            }
            let theme = draft.package();
            if self.add_theme(ctx, &theme) {
                return;
            }
        }
        self.themes.draft = Some(draft);
        if changed {
            self.show_draft();
        }
        if ask {
            self.execute(ctx, Command::Ask(Request::ThemePicture));
        }
    }
}
