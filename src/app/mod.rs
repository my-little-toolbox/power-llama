//! The application: its state, and what each command does.

mod bookmarks;
mod browser;
mod choice;
mod command;
mod cursors;
mod dialogs;
mod dock;
mod entries;
mod files;
mod fonts;
mod info;
mod input;
mod install;
mod menu;
mod messages;
mod modern;
mod offer;
mod playing;
mod plugin_page;
mod pointer;
mod preferences;
mod presets;
mod remote;
mod saving;
mod screens;
mod search;
mod shape;
mod shortcuts;
mod snap;
mod sound_effects;
mod source;
mod splash;
mod surface;
mod themes;
mod title;
mod tray;
mod view;
mod visuals;
mod window;

use std::collections::{BTreeSet, VecDeque};
use std::time::{Duration, Instant};

use eframe::egui;

use crate::audio::presets::{Library, Preset};
use crate::audio::{Engine, bank, lengths};
use crate::config::{Config, Folders};
use crate::i18n::I18n;
use crate::instance::{Instance, Request};
use crate::media::Controls;
use crate::playlist::Playlist;
use crate::playlist::bookmarks::Bookmarks;
use crate::playlist::metadata::{Metadata, Reader};
use crate::plugins::{self, Plugins};
use crate::render::layout::Widget;
use crate::render::main_window::Playback;
use crate::shortcuts::Shortcuts;
use crate::skin::Skin;
use crate::sources::Session;
use crate::translations::Translations;
use crate::tray::Tray;
use crate::update::{self, Updater};
use crate::visualizer::Visualizer;
use crate::visuals::effects::Scene;
use crate::visuals::renderer::Renderer;
use files::Dialogs;
use menu::Menu;

const NAME: &str = "Power Llama";
/// Also the name of the launcher, for the icon of the window.
const APP_ID: &str = "power-llama";
const ICON: &[u8] = include_bytes!("../../assets/power-llama.png");

/// `request`: what the command line asked.
pub fn run(request: Request, instance: Instance) -> eframe::Result {
    let folders = Folders::new();
    let mut config = Config::load(&folders.config_file());
    let icon = eframe::icon_data::from_png_bytes(ICON);
    let viewport = egui::ViewportBuilder::default()
        .with_title(NAME)
        .with_app_id(APP_ID)
        .with_icon(icon.unwrap_or_default())
        .with_decorations(false)
        .with_transparent(true)
        // See `modern::fix`: some window managers do not let it change later.
        .with_resizable(true)
        .with_min_inner_size(splash::SIZE)
        .with_max_inner_size(splash::SIZE)
        .with_window_level(surface::level(&config))
        .with_inner_size(splash::SIZE);
    let options = eframe::NativeOptions {
        // Ctrl+V is a shortcut here. See `input::ClipboardKeys` for the others.
        clipboard_shortcuts: false,
        viewport,
        centered: true,
        ..Default::default()
    };
    let create = move |context: &eframe::CreationContext<'_>| {
        config.system_places = shape::system_places(context);
        let app = splash::Program::new(&context.egui_ctx, folders, config, (request, instance));
        Ok(Box::new(app) as Box<dyn eframe::App>)
    };
    crate::desktop::listen();
    eframe::run_native(APP_ID, options, Box::new(create))
}

/// The three parts of the player, from top to bottom.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
enum Panel {
    Main,
    Equalizer,
    Playlist,
}

impl Panel {
    const ALL: [Self; 3] = [Self::Main, Self::Equalizer, Self::Playlist];

    /// That of its window.
    fn viewport(self) -> egui::ViewportId {
        match self {
            Self::Main => egui::ViewportId::ROOT,
            _ => egui::ViewportId::from_hash_of(self),
        }
    }
}

struct App {
    ctx: egui::Context,
    config: Config,
    /// What the file has.
    saved: Config,
    changed: Option<Instant>,
    playlist_changed: bool,
    /// Titles or durations were read. Saved once no more are.
    titles_changed: bool,
    folders: Folders,
    /// Those of the user.
    presets: Library,
    /// Those of the equalizer when the current file started.
    first_gains: Preset,
    i18n: I18n,
    skin: Skin,

    engine: Engine,
    reader: Reader,
    playlist: Playlist,
    playback: Playback,
    /// About the current entry.
    metadata: Metadata,
    /// Nothing plays after the current file.
    stop_after: bool,
    /// The current file fades out, before it stops.
    fading: bool,
    /// Files that failed in a row.
    failures: usize,
    /// Playlists in a row that led to one another, or that failed, before something played.
    lists: usize,
    visualizer: Visualizer,
    visuals: Option<visuals::Visuals>,
    /// The effects of that window. None: nothing tells that it exists.
    scenes: Vec<Scene>,
    /// About a link.
    question: Option<install::Question>,
    downloads: Vec<install::Download>,
    /// In the order in which they were asked.
    coming: VecDeque<entries::Coming>,
    /// Those of the plugins, for the sound.
    sound_effects: Vec<sound_effects::Known>,
    /// Of the closed windows, until OpenGL can free them.
    old_renderers: Vec<Renderer>,

    /// Part that receives the keyboard.
    active: Panel,
    pressed: Option<(Panel, Widget)>,
    /// Shown pressed only while the pointer is on it.
    hovered: bool,
    /// The selected lines of the playlist, while the button is down on one of them.
    held: Option<input::Held>,
    /// Position chosen on the slide, until it is released.
    seeking: Option<f32>,
    /// What `Engine::follow` was last told, if anything.
    following: Option<Option<(u64, Duration)>>,
    /// First line of the playlist on the screen.
    scroll: usize,
    /// Open menu at the bottom of the playlist.
    playlist_menu: Option<usize>,
    message: Option<(String, Instant)>,
    modern: modern::Modern,
    themes: themes::Themes,
    /// What the mouse is on in the three parts.
    hover: messages::Hover,
    started: Instant,
    textures: view::Textures,
    cursors: cursors::Cursors,
    fonts: fonts::Fonts,
    /// By part. When they are attached, only the main one has a window.
    windows: [Option<surface::State>; 3],
    /// From the mouse to the corner of the playlist that it drags.
    corner: (i32, i32),
    /// On the desktop, in the units of `pointer.rs`.
    screens: Vec<egui::Rect>,
    watch: screens::Watch,
    /// The window being moved.
    drag: Option<snap::Drag>,
    /// Of the main window.
    handles: Option<shape::Handles>,
    /// What the system was told.
    main_level: egui::WindowLevel,
    window_title: title::WindowTitle,

    menu: Option<Menu>,
    menus_opened: u32,
    /// Pictures of the controls of the skin.
    controls: Option<egui::TextureHandle>,
    about: Option<window::Window>,
    about_picture: Option<egui::TextureHandle>,
    info: Option<info::Info>,
    jump: Option<dialogs::Jump>,
    editor: Option<dialogs::Editor>,
    address: Option<dialogs::Address>,
    search: Option<search::Search>,
    source: Option<source::Source>,
    /// Of windows that were closed while folders were being read, until they are.
    gathering: Vec<Session>,
    browser: Option<browser::Browser>,
    bookmarks: Bookmarks,
    bookmark_window: Option<bookmarks::List>,
    preset_window: Option<presets::Presets>,
    dialogs: Dialogs,
    instance: Instance,
    /// `None` until the main window is known.
    preferences: Option<preferences::Preferences>,
    /// The page of the preferences to open again.
    last_page: preferences::Page,
    shortcuts: Option<Shortcuts>,
    tray: Option<Tray>,
    /// The user just chose to have it: a failure is told.
    tray_asked: bool,
    out_of_taskbar: bool,
    /// Rather than minimized: see `App::minimize`.
    hidden: bool,
    media: Option<Controls>,
    updater: Updater,
    seen_update: update::State,
    translations: Translations,
    plugins: Plugins,
    /// What the plugins in use play. `None`: not yet known.
    files: Option<plugins::Files>,
    /// The plugin that would play a file.
    offer: Option<offer::Offer>,
    /// Plugins that the user did not want since the program started.
    declined: BTreeSet<String>,
    /// The user was told about the plugins that no longer fit.
    unfit_told: bool,
}

impl App {
    fn new(
        ctx: &egui::Context,
        folders: Folders,
        config: Config,
        (request, instance): (Request, Instance),
        updater: Updater,
        translations: Translations,
        plugins: Plugins,
    ) -> Self {
        let wake = || {
            let ctx = ctx.clone();
            move || ctx.request_repaint()
        };
        bank::choose(config.sound_bank.clone());
        lengths::choose(config.song_lengths());
        let mut app = Self {
            ctx: ctx.clone(),
            saved: config.clone(),
            changed: None,
            playlist_changed: false,
            titles_changed: false,
            presets: Library::default(),
            first_gains: Preset::default(),
            i18n: I18n::new(config.language.as_deref(), &folders.texts()),
            folders,
            skin: Skin::builtin(),
            engine: Engine::new(wake()),
            reader: Reader::new(wake()),
            playlist: Playlist::default(),
            playback: Playback::Stopped,
            metadata: Metadata::default(),
            stop_after: false,
            fading: false,
            failures: 0,
            lists: 0,
            visualizer: Visualizer::default(),
            visuals: None,
            scenes: Vec::new(),
            question: None,
            downloads: Vec::new(),
            coming: VecDeque::new(),
            sound_effects: Vec::new(),
            old_renderers: Vec::new(),
            active: Panel::Main,
            pressed: None,
            hovered: false,
            held: None,
            seeking: None,
            following: None,
            scroll: 0,
            playlist_menu: None,
            message: None,
            modern: modern::Modern::default(),
            themes: themes::Themes::new(ctx),
            hover: messages::Hover::default(),
            started: Instant::now(),
            textures: view::Textures::default(),
            cursors: cursors::Cursors::default(),
            fonts: fonts::Fonts::new(wake()),
            windows: Default::default(),
            corner: (0, 0),
            screens: Vec::new(),
            watch: screens::Watch::default(),
            drag: None,
            handles: None,
            main_level: surface::level(&config),
            window_title: title::WindowTitle::new(),
            menu: None,
            menus_opened: 0,
            controls: None,
            about: None,
            about_picture: None,
            info: None,
            jump: None,
            editor: None,
            address: None,
            files: None,
            offer: None,
            declined: BTreeSet::new(),
            search: None,
            source: None,
            gathering: Vec::new(),
            browser: None,
            bookmarks: Bookmarks::default(),
            bookmark_window: None,
            preset_window: None,
            dialogs: Dialogs::new(wake()),
            instance,
            preferences: None,
            last_page: preferences::Page::default(),
            shortcuts: None,
            tray: None,
            tray_asked: false,
            out_of_taskbar: false,
            hidden: false,
            media: None,
            updater,
            seen_update: update::State::Idle,
            translations,
            plugins,
            unfit_told: false,
            config,
        };
        app.active = App::first_active(&app.config);
        app.visualizer.mode = app.config.visualizer;
        app.visualizer.shade_mode = app.config.shade_visualizer;
        app.visualizer.options = app.config.visualizer_options;
        app.fonts.request(None);
        app.load_presets();
        match Bookmarks::load(&app.folders.bookmarks_file()) {
            Ok(bookmarks) => app.bookmarks = bookmarks,
            Err(_) => app.show(app.i18n.text("display-cannot-read")),
        }
        app.take_plugins();
        app.apply_sound();
        let output = app.config.output.as_ref();
        app.engine
            .set_output(output.map(|output| output.id.clone()));
        if let Some(path) = app.config.skin.clone()
            && let Err(e) = Skin::load(&path).map(|skin| app.set_skin(skin))
        {
            app.show_skin_error(&e);
        }
        if app.config.modern.theme.is_some() {
            app.wear_chosen();
        }
        app.add(&[app.folders.playlist_file()]);
        // The playlist of the last time is where changes start, also when files take its place.
        app.playlist.forget_changes();
        app.playlist_changed = false;
        app.receive(ctx, &request);
        app
    }

    /// Takes the language that was chosen, or what can be read of it until it is downloaded.
    fn read_texts(&mut self) {
        let code = self.config.language.as_deref();
        self.i18n = I18n::new(code, &self.folders.texts());
        self.read_sound_effects();
    }
}

impl App {
    fn poll(&mut self, ctx: &egui::Context) {
        self.poll_coming(ctx);
        self.take_gathered();
        self.poll_engine();
        self.follow();
        self.poll_reader();
        while let Some(choice) = self.dialogs.next() {
            self.chosen(choice);
        }
        let update = self.updater.state();
        if update != self.seen_update {
            if let update::State::Installed(version) = &update {
                self.show(self.i18n.format("display-updated", &[("version", version)]));
            }
            self.seen_update = update;
        }
        if self.translations.take_arrived() {
            self.read_texts();
        }
        for opened in self.plugins.take_opened() {
            self.plugin_added(opened);
        }
        if self.plugins.take_changed() {
            self.take_plugins();
        }
        self.poll_theme();
        self.follow_offer();
        self.tell_unfit();
    }

    fn logic(&mut self, ctx: &egui::Context) {
        self.poll(ctx);
        self.poll_requests(ctx);
        self.update_media(ctx);
        self.update_tray(ctx);
        self.update_shortcuts(ctx);
        self.poll_visuals(ctx);
        self.update_window_title(ctx);
        self.save_later(ctx);
    }

    fn ui(&mut self, ui: &mut egui::Ui, frame: &eframe::Frame) {
        let ctx = ui.ctx().clone();
        self.fonts.update(&ctx);
        self.update_visualizer(&ctx);
        self.show_windows(ui, frame);
        self.show_visuals(&ctx, frame);
        self.show_menu(&ctx);
        self.show_dialogs(&ctx);
    }
}
