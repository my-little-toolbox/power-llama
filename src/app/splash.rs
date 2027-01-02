//! The splash screen: shows the picture of the program, and updates it before the player starts.

use std::time::{Duration, Instant};

use eframe::egui::{
    self, Align2, Color32, ColorImage, FontId, Pos2, Rect, TextureHandle, TextureOptions, Vec2,
    ViewportCommand, text::LayoutJob, text::TextWrapping,
};
use image::RgbaImage;

use super::choice::Choice;
use super::surface;
use super::{App, ICON, NAME, modern, screens};
use crate::config::{Config, Folders};
use crate::i18n::I18n;
use crate::instance::{Instance, Request};
use crate::pictures::{self, Moment};
use crate::plugins::Plugins;
use crate::plugins::package::Description;
use crate::translations::Translations;
use crate::update::{State, Updater, install};

/// How long the last message stays.
const DURATION: Duration = Duration::from_secs(2);
/// Without news of the update for so long, the player starts and the update goes on behind it.
const PATIENCE: Duration = Duration::from_secs(10);
/// The same for the language and the plugins, since the start. The player takes them when they come.
const OTHERS_PATIENCE: Duration = Duration::from_secs(5);

/// In points. The pictures have twice as many pixels, for dense screens.
const PICTURE_SIZE: Vec2 = Vec2::new(640.0, 360.0);
const BAND_HEIGHT: f32 = 28.0;
pub const SIZE: Vec2 = Vec2::new(PICTURE_SIZE.x, PICTURE_SIZE.y + BAND_HEIGHT);

pub const PICTURE: &[u8] = include_bytes!("../../assets/splash.jpg");

/// What the llama says, in English in all languages.
const MOTTO: &str = "Don't even try to whip my ass!";

pub const DARK_GRAY: Color32 = Color32::from_rgb(0x26, 0x26, 0x28);
/// That of the logo.
pub const ORANGE: Color32 = Color32::from_rgb(0xff, 0xb4, 0x32);

pub const WHOLE: Rect = Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0));

/// Loads one of the pictures of the program.
pub fn load(ctx: &egui::Context, name: &str, bytes: &[u8]) -> TextureHandle {
    let picture = image::load_from_memory(bytes).expect("a picture of the program");
    show(ctx, name, &picture.into_rgba8())
}

pub fn show(ctx: &egui::Context, name: &str, picture: &RgbaImage) -> TextureHandle {
    let size = [picture.width() as usize, picture.height() as usize];
    let picture = ColorImage::from_rgba_unmultiplied(size, picture);
    // The logo is drawn far smaller than it is.
    let options = TextureOptions::LINEAR.with_mipmap_mode(Some(egui::TextureFilter::Linear));
    ctx.load_texture(name, picture, options)
}

/// What the player needs to start.
type Start = (
    Folders,
    Config,
    (Request, Instance),
    Updater,
    Translations,
    Plugins,
);

/// What comes after the current message.
#[derive(Debug, PartialEq, Eq)]
enum Next {
    Wait(Duration),
    Restart,
    Play,
}

/// `others`: how long the language and the plugins can still be waited for.
fn next(state: &State, shown: Duration, others: Duration) -> Next {
    let limit = match state {
        State::Installed(_) => return Next::Restart,
        State::Checking | State::Downloading(..) => PATIENCE,
        _ => DURATION,
    };
    match limit.saturating_sub(shown).max(others) {
        Duration::ZERO => Next::Play,
        left => Next::Wait(left),
    }
}

struct Splash {
    picture: TextureHandle,
    logo: TextureHandle,
    i18n: I18n,
    started: Instant,
    /// The language or plugins are being downloaded.
    waits_for_others: bool,
    /// The one that is being updated.
    plugin: Option<Description>,
    /// State of the update on the screen, and since when. `None`: not drawn yet.
    state: State,
    shown: Option<Instant>,
    asks: Asks,
}

/// Which view the player starts with. Only the first launch asks.
enum Asks {
    Later,
    Now(Choice),
    /// Never, or no longer.
    Done,
}

impl Splash {
    fn next(&self, shown: Duration) -> Next {
        let others = if self.waits_for_others {
            OTHERS_PATIENCE.saturating_sub(self.started.elapsed())
        } else {
            Duration::ZERO
        };
        next(&self.state, shown, others)
    }

    fn paint(&mut self, ui: &egui::Ui) {
        let shown = self.shown.get_or_insert_with(Instant::now).elapsed();
        if let Next::Wait(left) = self.next(shown) {
            ui.ctx().request_repaint_after(left);
        }

        let painter = ui.painter();
        let window = Rect::from_min_size(Pos2::ZERO, PICTURE_SIZE);
        painter.image(self.picture.id(), window, WHOLE, Color32::WHITE);

        let plate = Rect::from_min_size(
            Pos2::new(12.0, PICTURE_SIZE.y - 72.0),
            Vec2::new(184.0, 60.0),
        );
        painter.rect_filled(plate, 8.0, Color32::from_black_alpha(170));
        let logo = Rect::from_min_size(plate.min + Vec2::splat(6.0), Vec2::splat(48.0));
        painter.image(self.logo.id(), logo, WHOLE, Color32::WHITE);
        let text = |y: f32, align, text: &str, size, color| {
            let at = Pos2::new(logo.right() + 10.0, logo.center().y + y);
            painter.text(at, align, text, FontId::proportional(size), color);
        };
        text(3.0, Align2::LEFT_BOTTOM, NAME, 18.0, Color32::WHITE);
        let version = env!("CARGO_PKG_VERSION");
        text(5.0, Align2::LEFT_TOP, version, 13.0, Color32::LIGHT_GRAY);

        let band = Rect::from_min_max(window.left_bottom(), SIZE.to_pos2());
        painter.rect_filled(band, 0.0, DARK_GRAY);
        if let State::Downloading(_, percent) = self.state {
            let width = band.width() * f32::from(percent) / 100.0;
            let bar = Rect::from_min_size(band.min, Vec2::new(width, 2.0));
            painter.rect_filled(bar, 0.0, ORANGE);
        }
        let font = FontId::proportional(13.0);
        let mut line = LayoutJob::simple_singleline(self.message(), font, ORANGE);
        line.wrap = TextWrapping::truncate_at_width(band.width() - 24.0);
        let line = painter.layout_job(line);
        let at = Pos2::new(12.0, band.center().y - line.size().y / 2.0);
        painter.galley(at, line, ORANGE);
    }

    fn message(&self) -> String {
        let version = |key, version: &str| self.i18n.format(key, &[("version", version)]);
        let is_quiet = matches!(
            self.state,
            State::Idle | State::UpToDate | State::Checking | State::NoRelease
        );
        if let Some(plugin) = self.plugin.as_ref().filter(|_| is_quiet) {
            let name = plugin.texts(&self.i18n.code()).name;
            return self.i18n.format("update-plugin", &[("name", &name)]);
        }
        match &self.state {
            // Nothing to tell: up to date, or nothing is looked for (built from the sources, just
            // updated, or updates are off).
            State::Idle | State::UpToDate => MOTTO.to_owned(),
            State::Checking => self.i18n.text("update-checking"),
            State::NoRelease => self.i18n.text("update-none"),
            State::Available(release) => version("update-available", &release.version),
            State::Downloading(new, percent) => {
                let values = [("version", new.as_str()), ("percent", &percent.to_string())];
                self.i18n.format("update-downloading", &values)
            }
            State::Installed(new) => version("update-installed", new),
            State::Failed(error) => {
                let error = self.i18n.explain(&error.message());
                self.i18n.format("update-failed", &[("error", &error)])
            }
        }
    }
}

/// The splash screen, then the player, in the same window: not all systems can open a second one
/// after the first, nor hide one.
pub struct Program {
    splash: Option<Splash>,
    start: Option<Start>,
    app: Option<App>,
}

impl Program {
    pub fn new(
        ctx: &egui::Context,
        folders: Folders,
        config: Config,
        asked: (Request, Instance),
    ) -> Self {
        // Everything has the size decided by the skin.
        ctx.options_mut(|options| options.zoom_with_keyboard = false);
        ctx.add_plugin(super::input::ClipboardKeys);
        super::fonts::prepare(ctx);
        let wake = ctx.clone();
        asked.1.on_request(move || wake.request_repaint());
        let wake = ctx.clone();
        crate::desktop::on_open(move || wake.request_repaint());
        let wake = ctx.clone();
        let updater = Updater::new(move || wake.request_repaint());
        // Not again after an update: a faulty release would restart for ever.
        if config.auto_update && updater.program.is_some() && !install::just_restarted() {
            updater.check(true, config.prereleases);
        }
        let wake = ctx.clone();
        let translations =
            Translations::new(folders.translations(), move || wake.request_repaint());
        translations.need(config.language.as_deref(), config.auto_update_translations);
        let wake = ctx.clone();
        let plugins = Plugins::new(folders.plugins(), move || wake.request_repaint());
        let i18n = I18n::new(config.language.as_deref(), &folders.texts());
        // Before the updates, which may replace the files.
        let mut others = plugins.installed();
        others.retain(|plugin| !config.plugins_off.contains(&plugin.description.id));
        let picture = match pictures::choose(&others, &Moment::now(i18n.code())) {
            Some(picture) => show(ctx, "splash", &picture),
            None => load(ctx, "splash", PICTURE),
        };
        if config.auto_update_plugins {
            plugins.update(false);
        }
        Self {
            splash: Some(Splash {
                picture,
                logo: load(ctx, "logo", ICON),
                i18n,
                started: Instant::now(),
                waits_for_others: translations.is_working() || plugins.is_updating(),
                plugin: None,
                state: updater.state(),
                shown: None,
                // The settings are written once one is chosen.
                asks: if folders.config_file().exists() {
                    Asks::Done
                } else {
                    Asks::Later
                },
            }),
            start: Some((folders, config, asked, updater, translations, plugins)),
            app: None,
        }
    }

    /// Follows the updates and the language, until the player starts or the new version replaces this one.
    fn advance(&mut self, ctx: &egui::Context, frame: &eframe::Frame) {
        let (Some(splash), Some(start)) = (&mut self.splash, &self.start) else {
            return;
        };
        let (folders, config, (request, _), updater, translations, plugins) = start;
        splash.waits_for_others = translations.is_working() || plugins.is_updating();
        splash.plugin = plugins.current_update();
        if translations.take_arrived() {
            splash.i18n = I18n::new(config.language.as_deref(), &folders.texts());
        }
        // An update that is ready meanwhile waits for the next start: nothing disturbs the choice.
        if matches!(splash.asks, Asks::Now(_)) {
            return;
        }
        let Some(shown) = &mut splash.shown else {
            return;
        };
        let state = updater.state();
        if splash.state != state {
            splash.state = state;
            *shown = Instant::now();
        }
        let shown = shown.elapsed();
        match splash.next(shown) {
            Next::Wait(_) => {}
            Next::Play if matches!(splash.asks, Asks::Later) => {
                splash.asks = Asks::Now(Choice::new(ctx));
                ctx.request_repaint();
            }
            Next::Play => self.play(ctx, frame),
            Next::Restart => {
                let program = updater.program.as_deref();
                if program.is_some_and(|program| install::restart(program, request).is_ok()) {
                    self.start = None;
                    ctx.send_viewport_cmd(ViewportCommand::Close);
                } else {
                    // The player tells that the new version waits for a restart.
                    self.play(ctx, frame);
                }
            }
        }
    }

    /// Shows the question, and starts the player with the answer.
    fn ask(&mut self, ui: &mut egui::Ui, frame: &eframe::Frame) {
        let (Some(splash), Some((folders, config, ..))) = (&mut self.splash, &mut self.start)
        else {
            return;
        };
        let Asks::Now(choice) = &splash.asks else {
            return;
        };
        let Some(modern) = choice.show(ui, &splash.i18n) else {
            return;
        };
        config.modern.on = modern;
        // At once, also when nothing differs from the default: the next launch does not ask again.
        // The player tells when its settings cannot be written.
        _ = config.save(&folders.config_file());
        splash.asks = Asks::Done;
        let ctx = ui.ctx().clone();
        self.play(&ctx, frame);
        ctx.request_repaint();
    }

    fn play(&mut self, ctx: &egui::Context, frame: &eframe::Frame) {
        let Some((folders, mut config, asked, updater, translations, plugins)) = self.start.take()
        else {
            return;
        };
        let screens = screens::screens(frame);
        if let Some(at) = surface::first_position(ctx, &mut config, &screens) {
            ctx.send_viewport_cmd(ViewportCommand::OuterPosition(at));
        }
        modern::prepare(ctx, &config);
        // Again: eframe creates the window hidden, and X11 forgets the level of a hidden window.
        ctx.send_viewport_cmd(ViewportCommand::WindowLevel(surface::level(&config)));
        let app = App::new(ctx, folders, config, asked, updater, translations, plugins);
        self.app = Some(app);
        self.splash = None;
    }
}

impl eframe::App for Program {
    /// Also called while the window is minimized: the music goes on to the next file.
    fn logic(&mut self, ctx: &egui::Context, frame: &mut eframe::Frame) {
        self.advance(ctx, frame);
        if let Some(app) = &mut self.app {
            app.logic(ctx);
        }
    }

    fn ui(&mut self, ui: &mut egui::Ui, frame: &mut eframe::Frame) {
        if let Some(app) = &mut self.app {
            app.ui(ui, frame);
        } else if let Some(splash) = &mut self.splash {
            if matches!(splash.asks, Asks::Now(_)) {
                self.ask(ui, frame);
            } else {
                splash.paint(ui);
            }
        }
    }

    fn clear_color(&self, _visuals: &egui::Visuals) -> [f32; 4] {
        // The parts that skins cut show what is behind.
        [0.0; 4]
    }

    fn on_exit(&mut self, _gl: Option<&eframe::glow::Context>) {
        if let Some(app) = &mut self.app {
            app.save();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn picture_has_two_pixels_for_a_point() {
        let picture = image::load_from_memory(PICTURE).unwrap();
        let pixels = Vec2::new(picture.width() as f32, picture.height() as f32);
        assert_eq!(pixels, PICTURE_SIZE * 2.0);
    }

    #[test]
    fn waits_for_the_update_but_not_for_ever() {
        let next = |state: &State, shown| next(state, shown, Duration::ZERO);
        let downloading = State::Downloading("1.0.0".to_owned(), 50);
        for state in [State::Checking, downloading] {
            assert!(matches!(next(&state, DURATION), Next::Wait(_)));
            assert_eq!(next(&state, PATIENCE), Next::Play);
        }
        assert_eq!(next(&State::UpToDate, Duration::ZERO), Next::Wait(DURATION));
        assert_eq!(next(&State::UpToDate, DURATION), Next::Play);
        let installed = State::Installed("1.0.0".to_owned());
        assert_eq!(next(&installed, Duration::ZERO), Next::Restart);
    }

    #[test]
    fn waits_for_the_language_and_the_plugins() {
        let second = Duration::from_secs(1);
        let next = |state: &State, others| next(state, DURATION, others);
        assert_eq!(next(&State::UpToDate, second), Next::Wait(second));
        assert_eq!(next(&State::UpToDate, Duration::ZERO), Next::Play);
        // Not the new version: it downloads what it needs.
        let installed = State::Installed("1.0.0".to_owned());
        assert_eq!(next(&installed, second), Next::Restart);
    }
}
