//! The window of the full screen visualizations.
//!
//! It is drawn by itself, more often than the others: it only shares a `Stage` with the application.

use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

use eframe::egui::{
    self, Color32, CornerRadius, CursorIcon, Key, Modifiers, PointerButton, Pos2, Rect, Sense,
    Vec2, ViewportBuilder, ViewportCommand, ViewportId,
};
use eframe::egui_glow;
use eframe::glow::{self, HasContext};

use super::command::Command;
use super::menu::Page;
use super::window::{self, Window};
use super::{APP_ID, App, NAME, Panel, surface};
use crate::render::main_window::Playback;
use crate::skin::GenericColors;
use crate::visuals::effects::{self, Scene};
use crate::visuals::renderer::{Error, Frame, Renderer, Target};
use crate::visuals::sound::{SIZE as SAMPLES, Sound};
use crate::visuals::{self, Director};

const SIZE: Vec2 = Vec2::new(640.0, 400.0);
const SMALLEST: Vec2 = Vec2::new(160.0, 100.0);
/// Between two pictures.
const FRAME: Duration = Duration::from_micros(16_600);
/// The picture goes on for a while after the sound, in seconds, then stays still.
const CALM: f32 = 5.0;
/// Before the pointer hides, in full screen.
const POINTER: Duration = Duration::from_secs(2);

/// What happened in the window, for the application.
enum Event {
    Key(Key, Modifiers),
    /// A right click, at this place on the screen.
    Menu(Option<Pos2>),
    FullScreen,
    Close,
    /// This scene cannot be drawn, but others can.
    Broken(Scene),
    Failed(String),
}

type Listener = Box<dyn Fn(&mut [[f32; 2]]) + Send>;

/// What the window and the application share.
struct Stage {
    listen: Listener,
    director: Director,
    /// The scenes change by themselves.
    auto: bool,
    playing: bool,
    rate: u32,
    sound: Sound,
    started: Instant,
    drawn: Instant,
    /// In seconds, since the sound stopped.
    quiet: f32,
    pointer: (Option<Pos2>, Instant),
    /// `None`: until it is first drawn.
    renderer: Option<Renderer>,
    events: Vec<Event>,
    full_screen: bool,
    /// Of the frame.
    colors: GenericColors,
    title: String,
    window: Window,
    /// In points, when it is a plain window.
    size: Option<Vec2>,
}

/// The open window.
pub struct Visuals {
    stage: Arc<Mutex<Stage>>,
    /// When it opened. Another one would resize it.
    size: Vec2,
}

fn viewport() -> ViewportId {
    ViewportId::from_hash_of("visuals")
}

fn lock(stage: &Mutex<Stage>) -> MutexGuard<'_, Stage> {
    stage.lock().unwrap_or_else(PoisonError::into_inner)
}

impl Stage {
    /// The next picture. `None`: the same one.
    fn advance(&mut self) -> Option<Frame> {
        let dt = self.drawn.elapsed().as_secs_f32().min(0.1);
        self.quiet = if self.playing { 0.0 } else { self.quiet + dt };
        self.drawn = Instant::now();
        if self.quiet > CALM {
            return None;
        }
        let mut samples = [[0.0; 2]; SAMPLES];
        if self.playing {
            (self.listen)(&mut samples);
        }
        self.sound.update(&samples, self.rate, dt);
        let auto = self.auto && self.playing;
        self.director.advance(dt, auto, self.sound.beat);
        Some(Frame {
            layers: self.director.layers().collect(),
            sound: self.sound.clone(),
            time: self.started.elapsed().as_secs_f32(),
            dt,
        })
    }

    /// `content`: where the picture is.
    fn read_input(&mut self, ui: &mut egui::Ui, content: Rect) {
        let before = self.events.len();
        let area = ui.max_rect();
        let response = ui.interact(content, ui.scope_id().with("picture"), Sense::click());
        if response.double_clicked_by(PointerButton::Primary) {
            self.events.push(Event::FullScreen);
        }
        // Not in `input`: it locks the same thing.
        let menu = response.secondary_clicked();
        ui.input(|input| {
            let viewport = input.viewport();
            if menu {
                let at = viewport.inner_rect.zip(input.pointer.latest_pos());
                let at = at.map(|(window, at)| window.min + at.to_vec2());
                self.events.push(Event::Menu(at));
            }
            for event in &input.events {
                if let egui::Event::Key {
                    key,
                    pressed: true,
                    modifiers,
                    ..
                } = event
                {
                    self.events.push(Event::Key(*key, *modifiers));
                }
            }
            if viewport.close_requested() {
                self.events.push(Event::Close);
            }
            self.full_screen = viewport.fullscreen == Some(true);
            let whole = viewport.monitor_size.is_some_and(|m| area.width() >= m.x);
            if !self.full_screen && !whole && viewport.maximized != Some(true) {
                self.size = Some(area.size());
            }
            let at = input.pointer.latest_pos();
            if at != self.pointer.0 {
                self.pointer = (at, Instant::now());
            }
        });
        if self.full_screen && self.pointer.1.elapsed() > POINTER {
            ui.ctx().set_cursor_icon(CursorIcon::None);
        }
        if self.events.len() > before {
            ui.ctx().request_repaint_of(ViewportId::ROOT);
        }
    }

    /// None in full screen. Returns the room inside.
    fn show_frame(&mut self, ui: &egui::Ui) -> Rect {
        if ui.input(|input| input.viewport().fullscreen == Some(true)) {
            return ui.max_rect();
        }
        let frame = window::show_frame(ui, &self.colors, &mut self.window, &self.title, true);
        if frame.closed {
            self.events.push(Event::Close);
            ui.ctx().request_repaint_of(ViewportId::ROOT);
        }
        frame.content
    }

    fn draw(&mut self, gl: &glow::Context, frame: Option<&Frame>, to: Target) {
        let mut draw = || -> Result<(), Error> {
            let renderer = match &mut self.renderer {
                Some(renderer) => renderer,
                None => self.renderer.insert(Renderer::new(gl)?),
            };
            renderer.draw(gl, frame, to)
        };
        if let Err(error) = draw() {
            // SAFETY: that of egui, which draws the rest there.
            unsafe { gl.bind_framebuffer(glow::FRAMEBUFFER, to.framebuffer) };
            let event = match error {
                Error::Scene(scene, _) if self.director.leave_out(&scene) => Event::Broken(scene),
                Error::Scene(_, error) | Error::All(error) => Event::Failed(error),
            };
            self.events.push(event);
        }
    }
}

/// Called for each picture of the window.
fn show(ui: &mut egui::Ui, stage: &Arc<Mutex<Stage>>) {
    let (area, frame) = {
        let mut stage = lock(stage);
        let area = stage.show_frame(ui);
        stage.read_input(ui, area);
        (area, stage.advance())
    };
    ui.painter()
        .rect_filled(area, CornerRadius::ZERO, Color32::BLACK);
    if frame.is_some() {
        ui.ctx().request_repaint_after(FRAME);
    }
    let (stage, ctx) = (stage.clone(), ui.ctx().clone());
    let paint = move |info: egui::PaintCallbackInfo, painter: &egui_glow::Painter| {
        let place = info.viewport_in_pixels();
        let to = Target {
            framebuffer: painter.intermediate_fbo(),
            x: place.left_px,
            y: place.from_bottom_px,
            width: place.width_px,
            height: place.height_px,
        };
        let mut stage = lock(&stage);
        stage.draw(painter.gl(), frame.as_ref(), to);
        if !stage.events.is_empty() {
            ctx.request_repaint_of(ViewportId::ROOT);
        }
    };
    ui.painter().add(egui::PaintCallback {
        rect: area,
        callback: Arc::new(egui_glow::CallbackFn::new(paint)),
    });
}

impl App {
    fn open_visuals(&mut self, ctx: &egui::Context) {
        let now = Instant::now();
        let first = self.scene();
        let Some(director) = first.and_then(|first| Director::new(self.scenes.clone(), &first))
        else {
            return;
        };
        let stage = Stage {
            listen: Box::new(self.engine.listener()),
            director,
            auto: self.config.visuals.auto,
            playing: false,
            rate: 44100,
            sound: Sound::default(),
            started: now,
            drawn: now,
            quiet: 0.0,
            pointer: (None, now),
            renderer: None,
            events: Vec::new(),
            full_screen: false,
            colors: self.skin.window_colors(),
            title: String::new(),
            window: Window::default(),
            size: None,
        };
        self.visuals = Some(Visuals {
            stage: Arc::new(Mutex::new(stage)),
            size: match self.config.visuals.size {
                Some(size) => size.into(),
                None => window::outer_size(ctx, SIZE),
            },
        });
    }

    /// The effect and the size of the window that is open, for the next time.
    pub(super) fn keep_visuals(&mut self) {
        let Some(visuals) = &self.visuals else {
            return;
        };
        let stage = lock(&visuals.stage);
        self.config.visuals.scene = stage.director.scene().id.clone();
        if let Some(size) = stage.size {
            self.config.visuals.size = Some(size.into());
        }
    }

    fn close_visuals(&mut self) {
        self.keep_visuals();
        if let Some(visuals) = self.visuals.take() {
            let renderer = lock(&visuals.stage).renderer.take();
            self.old_renderers.extend(renderer);
        }
    }

    pub(super) fn toggle_visuals(&mut self, ctx: &egui::Context) {
        if self.visuals.is_some() {
            self.close_visuals();
        } else {
            self.open_visuals(ctx);
        }
    }

    /// The one on the screen, or that comes when the window opens.
    /// `None`: no plugin has any.
    pub(super) fn scene(&self) -> Option<Scene> {
        if let Some(visuals) = &self.visuals {
            return Some(lock(&visuals.stage).director.scene().clone());
        }
        let kept = &self.config.visuals.scene;
        let kept = self.scenes.iter().find(|scene| scene.id == *kept);
        kept.or(self.scenes.first()).cloned()
    }

    pub(super) fn step_scene(&mut self, ctx: &egui::Context, by: isize) {
        let next = self.scene();
        if let Some(next) = next.and_then(|scene| visuals::step(&self.scenes, &scene, by)) {
            self.show_scene(ctx, next);
        }
    }

    /// Takes the effects of the plugins that are installed.
    pub(super) fn read_scenes(&mut self) {
        self.scenes = effects::read(&self.plugins_in_use());
        let window = self.visuals.as_ref();
        if window.is_some_and(|w| !lock(&w.stage).director.replace(self.scenes.clone())) {
            self.close_visuals();
        }
    }

    /// Opens the window too.
    pub(super) fn show_scene(&mut self, ctx: &egui::Context, scene: Scene) {
        self.config.visuals.scene = scene.id.clone();
        match &self.visuals {
            Some(visuals) => {
                let mut stage = lock(&visuals.stage);
                stage.director.show(scene);
                // Seen even without music.
                stage.quiet = 0.0;
            }
            None => self.open_visuals(ctx),
        }
    }

    pub(super) fn is_full_screen(&self) -> bool {
        let visuals = self.visuals.as_ref();
        visuals.is_some_and(|visuals| lock(&visuals.stage).full_screen)
    }

    /// The window opens in full screen when it was closed.
    pub(super) fn toggle_full_screen(&mut self, ctx: &egui::Context) {
        let full_screen = !self.is_full_screen();
        if self.visuals.is_none() {
            self.open_visuals(ctx);
        }
        ctx.send_viewport_cmd_to(viewport(), ViewportCommand::Fullscreen(full_screen));
        ctx.request_repaint_of(viewport());
    }

    /// What was done in the window.
    pub(super) fn poll_visuals(&mut self, ctx: &egui::Context) {
        let Some(visuals) = &self.visuals else {
            return;
        };
        let events = std::mem::take(&mut lock(&visuals.stage).events);
        for event in events {
            let command = match event {
                Event::Key(key, modifiers) => self.visuals_shortcut(key, modifiers),
                Event::Menu(at) => {
                    self.open_menu_at(ctx, Page::Scenes, at);
                    None
                }
                Event::FullScreen => Some(Command::ToggleFullScreen),
                Event::Close => {
                    self.close_visuals();
                    None
                }
                Event::Broken(broken) => {
                    self.scenes.retain(|scene| *scene != broken);
                    None
                }
                Event::Failed(error) => {
                    self.close_visuals();
                    let values = [("error", error.as_str())];
                    self.show(self.i18n.format("display-no-visuals", &values));
                    None
                }
            };
            if let Some(command) = command {
                self.execute(ctx, command);
            }
        }
    }

    /// Its own keys, then those of the main window.
    fn visuals_shortcut(&mut self, key: Key, modifiers: Modifiers) -> Option<Command> {
        match key {
            Key::Escape if self.is_full_screen() => return Some(Command::ToggleFullScreen),
            Key::Escape => return Some(Command::ToggleVisuals),
            Key::Enter if modifiers.alt => return Some(Command::ToggleFullScreen),
            Key::F if modifiers.is_none() => return Some(Command::ToggleFullScreen),
            Key::Space => return Some(Command::StepScene(1)),
            Key::Backspace => return Some(Command::StepScene(-1)),
            _ => {}
        }
        // Not those of the playlist, which could remove entries.
        self.active = Panel::Main;
        self.shortcut(key, modifiers)
    }

    pub(super) fn show_visuals(&mut self, ctx: &egui::Context, frame: &eframe::Frame) {
        if let Some(gl) = frame.gl() {
            for renderer in self.old_renderers.drain(..) {
                renderer.destroy(gl);
            }
        }
        let Some(scene) = self.scene() else {
            return;
        };
        let name = scene.name(&self.i18n.code()).to_owned();
        let title = format!("{name} - {NAME}");
        let Some(visuals) = &self.visuals else {
            return;
        };
        let wakes = {
            let mut stage = lock(&visuals.stage);
            stage.auto = self.config.visuals.auto;
            stage.title = name;
            stage.colors = self.skin.window_colors();
            stage.rate = self.metadata.hertz.unwrap_or(44100);
            let playing = self.playback == Playback::Playing;
            let started = playing && !stage.playing;
            stage.playing = playing;
            started
        };
        let builder = ViewportBuilder::default()
            .with_title(title)
            .with_app_id(APP_ID)
            .with_window_level(surface::level(&self.config))
            .with_decorations(false)
            .with_min_inner_size(window::outer_size(ctx, SMALLEST))
            .with_inner_size(visuals.size);
        let stage = visuals.stage.clone();
        ctx.show_viewport_deferred(viewport(), builder, move |ui, _| show(ui, &stage));
        if wakes {
            ctx.request_repaint_of(viewport());
        }
    }
}
