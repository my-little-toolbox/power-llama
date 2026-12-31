//! The application: its state, and what each command does.

mod bookmarks;
mod browser;
mod command;
mod cursors;
mod dialogs;
mod dock;
mod files;
mod fonts;
mod info;
mod input;
mod install;
mod menu;
mod offer;
mod plugin_page;
mod pointer;
mod preferences;
mod presets;
mod remote;
mod screens;
mod search;
mod shape;
mod shortcuts;
mod snap;
mod sound_effects;
mod source;
mod splash;
mod surface;
mod title;
mod tray;
mod view;
mod visuals;
mod window;

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use eframe::egui;

use crate::audio::presets::{Library, Preset};
use crate::audio::stream::{self, is_address};
use crate::audio::{Engine, Event, Next, bank, decoders, lengths, song};
use crate::config::{self, Config, Folders};
use crate::i18n::I18n;
use crate::instance::{Instance, Request};
use crate::link::is_link;
use crate::media::Controls;
use crate::playlist::bookmarks::Bookmarks;
use crate::playlist::metadata::{Metadata, Reader};
use crate::playlist::{Entry, Playlist, Step};
use crate::playlist::{formats, html};
use crate::plugins::package::{Description, is_plugin};
use crate::plugins::{self, Plugins};
use crate::render::duration_text;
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
use files::{Choice, Dialogs};
use menu::Menu;

const NAME: &str = "Power Llama";
/// Also the name of the launcher, for the icon of the window.
const APP_ID: &str = "power-llama";
const ICON: &[u8] = include_bytes!("../../assets/power-llama.png");
/// How long a message replaces the title, when it fits there.
const MESSAGE: Duration = Duration::from_secs(4);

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
        .with_resizable(false)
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

/// See `App::lists`.
const MOST_LISTS: usize = 5;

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
    /// Playlists in a row that led to each other.
    lists: usize,
    visualizer: Visualizer,
    visuals: Option<visuals::Visuals>,
    /// The effects of that window. None: nothing tells that it exists.
    scenes: Vec<Scene>,
    /// About a link.
    question: Option<install::Question>,
    downloads: Vec<install::Download>,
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
            app.show(
                app.i18n
                    .format("display-cannot-load-skin", &[("error", &e.to_string())]),
            );
        }
        let is_music = |path: &PathBuf| {
            !config::is_skin(path) && !is_plugin(path) && !is_link(path.as_os_str())
        };
        let replaces = |path: &PathBuf| !request.add && is_music(path);
        if !request.paths().iter().any(replaces) {
            app.add(&[app.folders.playlist_file()]);
            // That of the last time is where changes start.
            app.playlist.forget_changes();
            app.playlist_changed = false;
        }
        app.receive(ctx, &request);
        app
    }

    /// Shows a message in the place of the title for a while.
    fn show(&mut self, message: String) {
        self.message = Some((message, Instant::now()));
    }

    fn apply_sound(&self) {
        self.engine
            .set_volume(self.config.volume, self.config.balance);
        self.engine.set_equalizer(self.config.equalizer.settings());
        self.engine.set_replay_gain(self.config.replay_gain);
    }

    // Playing

    /// Replaces the playlist and plays it.
    fn open(&mut self, paths: &[PathBuf]) {
        self.scroll = 0;
        let count = self.add_with(paths, |list| list.clear(), None);
        if count > 0 {
            let first = self.playlist.entries()[0].id;
            self.play(first);
        }
    }

    fn add(&mut self, paths: &[PathBuf]) -> usize {
        self.add_with(paths, |_| {}, None)
    }

    /// `prepare` changes the list first: both are undone together. `at`: line of the first new entry,
    /// or else they go to the end.
    fn add_with(
        &mut self,
        paths: &[PathBuf],
        prepare: impl FnOnce(&mut Playlist),
        at: Option<usize>,
    ) -> usize {
        let paths = paths
            .iter()
            .filter(|path| is_address(path) || song::file(path).exists());
        let count = self.playlist.edit(|list| {
            prepare(list);
            let end = list.entries().len();
            let count = paths.map(|path| list.add(path)).sum();
            let first = at.map_or(end, |at| at.min(end));
            list.move_last(count, first);
            count
        });
        self.reader.read_later(self.playlist.unknown());
        self.playlist_changed = true;
        count
    }

    fn play(&mut self, id: u64) {
        let Some(entry) = self.playlist.entry(id) else {
            return;
        };
        self.engine.play(id, &entry.path);
        self.playback = Playback::Playing;
        self.fading = false;
        self.plays(id);
    }

    /// The engine plays another entry.
    fn plays(&mut self, id: u64) {
        let Some(entry) = self.playlist.entry(id) else {
            return;
        };
        if !is_address(&entry.path) {
            self.reader.request(id, &entry.path);
        }
        self.metadata = Metadata {
            seconds: entry.seconds,
            ..Metadata::default()
        };
        self.playlist.set_current(id);
        self.apply_auto_preset();
        self.following = None;
        self.seeking = None;
        self.started = Instant::now();
        self.reveal_current();
        if self.config.random_skin {
            self.load_random_skin();
        }
    }

    /// Tells the engine what plays after the current entry, when it changes.
    fn follow(&mut self) {
        if self.playback == Playback::Stopped {
            return;
        }
        let (random, repeat) = (self.config.shuffle, self.config.repeat);
        let next = if self.stop_after || self.fading {
            None
        } else {
            self.playlist.neighbor(Step::Next, random, repeat)
        };
        let entry = next.and_then(|id| self.playlist.entry(id));
        let next = entry.map(|entry| (entry.id, self.crossfade(entry)));
        if self.following != Some(next) {
            self.following = Some(next);
            // Its album decides how it follows.
            if let Some(entry) = entry.filter(|entry| !entry.read) {
                self.reader.request(entry.id, &entry.path);
            }
            self.engine
                .follow(entry.zip(next).map(|(entry, (id, fade))| Next {
                    id,
                    path: entry.path.clone(),
                    fade,
                }));
        }
    }

    /// Between the current entry and `next`.
    fn crossfade(&self, next: &Entry) -> Duration {
        let album = self
            .playlist
            .current()
            .is_some_and(|current| current.same_album(next));
        if album && !self.config.crossfade_albums {
            return Duration::ZERO;
        }
        Duration::from_secs(self.config.crossfade.into())
    }

    fn stop(&mut self) {
        self.engine.stop();
        self.playlist.set_playing(None);
        self.playback = Playback::Stopped;
        self.stop_after = false;
        self.fading = false;
        self.seeking = None;
        self.visualizer.clear();
    }

    fn fade_out(&mut self) {
        match self.playback {
            Playback::Playing => {
                self.fading = true;
                self.engine.fade_out();
            }
            // Nothing is heard.
            Playback::Paused => self.stop(),
            Playback::Stopped => {}
        }
    }

    /// The current file does not play anymore.
    fn ended(&mut self) {
        if self.stop_after || self.fading {
            self.stop();
        } else {
            self.go(Step::Next);
        }
    }

    fn pause(&mut self, paused: bool) {
        self.engine.pause(paused);
        self.playback = if paused {
            Playback::Paused
        } else {
            Playback::Playing
        };
    }

    fn go(&mut self, step: Step) {
        let (random, repeat) = (self.config.shuffle, self.config.repeat);
        if let Some(id) = self.playlist.neighbor(step, random, repeat) {
            self.go_to(id);
        } else if step == Step::Next && self.playback != Playback::Stopped {
            self.stop();
        }
    }

    /// Plays an entry, or only chooses it when nothing plays.
    fn go_to(&mut self, id: u64) {
        if self.playback == Playback::Stopped {
            self.playlist.set_current(id);
            self.metadata = Metadata::default();
            self.reveal_current();
        } else {
            self.play(id);
        }
    }

    /// Duration of the current file in seconds.
    fn duration(&self) -> Option<u64> {
        // Nothing seeks in a stream.
        let current = self.playlist.current()?;
        if is_address(&current.path) {
            return None;
        }
        self.metadata
            .seconds
            .or(current.seconds)
            .filter(|seconds| *seconds > 0)
    }

    fn seek(&mut self, seconds: f32) {
        if self.playback == Playback::Stopped {
            return;
        }
        let end = self.duration().map_or(f32::MAX, |d| d as f32);
        let position = Duration::from_secs_f32(seconds.clamp(0.0, end.min(1e6)));
        self.engine.seek(position);
    }

    fn poll(&mut self) {
        while let Some(event) = self.engine.next_event() {
            let current = self.playlist.current().map(|entry| entry.id);
            match event {
                Event::Stream(id, about) if Some(id) == current => {
                    self.metadata.kbps = about.kbps;
                    self.metadata.hertz = Some(about.hertz);
                    self.metadata.channels = Some(about.channels);
                    if let Some(name) = about.name {
                        self.titles_changed |= self.playlist.name_stream(id, &name);
                    }
                }
                Event::Playlist(id, items) if Some(id) == current => self.expand(id, items),
                Event::Title(id, title) if Some(id) == current => {
                    self.playlist.set_playing(Some(title));
                    // It moves from its start.
                    self.started = Instant::now();
                }
                Event::Started(id, duration) if Some(id) == current => {
                    self.failures = 0;
                    self.lists = 0;
                    if let Some(duration) = duration {
                        self.metadata.seconds = Some(duration.as_secs());
                    }
                }
                Event::Followed(id, duration) if self.playlist.entry(id).is_some() => {
                    self.failures = 0;
                    self.plays(id);
                    if let Some(duration) = duration {
                        self.metadata.seconds = Some(duration.as_secs());
                    }
                }
                // Removed from the list just before it played.
                Event::Followed(..) => self.ended(),
                Event::Finished(id) if Some(id) == current => self.ended(),
                // The current entry was removed from the list while it played.
                Event::Finished(_) if current.is_none() => self.ended(),
                Event::Failed(id, error) if Some(id) == current => self.failed(&error),
                Event::EffectStopped(stopped) => self.effect_stopped(&stopped),
                _ => {}
            }
        }
        self.follow();
        while let Some(((id, path), metadata)) = self.reader.next_result() {
            // Another file may have taken its place.
            if self
                .playlist
                .entry(id)
                .is_none_or(|entry| entry.path != path)
            {
                continue;
            }
            self.titles_changed |= self.playlist.set_metadata(id, &metadata);
            if let Some((number, count)) = metadata.song
                && song::split(&path).1.is_none()
            {
                let others = self.playlist.split_songs(id, number, count);
                self.reader.read_also(others);
                self.playlist_changed = true;
            }
            if self.playlist.current().is_some_and(|entry| entry.id == id) {
                let seconds = metadata.seconds.or(self.metadata.seconds);
                self.metadata = Metadata {
                    seconds,
                    ..metadata
                };
            }
        }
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
        if self.plugins.take_changed() {
            self.take_plugins();
        }
        self.follow_offer();
        self.tell_unfit();
    }

    /// Takes the language that was chosen, or what can be read of it until it is downloaded.
    fn read_texts(&mut self) {
        let code = self.config.language.as_deref();
        self.i18n = I18n::new(code, &self.folders.texts());
        self.read_sound_effects();
    }

    /// Plays the playlist that the address of the current entry leads to, in its place.
    fn expand(&mut self, id: u64, items: Vec<formats::Item>) {
        self.lists += 1;
        // They may lead to each other for ever.
        if self.lists > MOST_LISTS {
            self.lists = 0;
            return self.failed(stream::EMPTY);
        }
        let paused = self.playback == Playback::Paused;
        let first = self.playlist.edit(|list| list.replace(id, items));
        self.playlist_changed = true;
        if let Some(first) = first {
            self.play(first);
            if paused {
                self.pause(true);
            }
        }
    }

    /// The song that plays goes on with this sound bank.
    fn set_bank(&mut self, path: Option<PathBuf>) {
        bank::choose(path.clone());
        self.config.sound_bank = path;
        if self.playback == Playback::Playing
            && !self.fading
            && let Some(entry) = self.playlist.current()
            && decoders::plays_with_a_bank(&entry.path)
        {
            let position = self.engine.position();
            self.engine.play(entry.id, &entry.path);
            self.engine.seek(position);
            self.following = None;
        }
    }

    /// What plays keeps the duration that it had.
    fn set_song_lengths(&mut self) {
        lengths::choose(self.config.song_lengths());
        for entry in self.playlist.entries() {
            if decoders::has_songs(&entry.path) {
                self.reader.request(entry.id, &entry.path);
            }
        }
    }

    fn failed(&mut self, error: &str) {
        if !self.offer_plugin(error) {
            self.cannot_play(error);
        }
    }

    fn cannot_play(&mut self, error: &str) {
        let no_bank = self.i18n.text("display-no-bank");
        let lost = self.i18n.text("display-lost");
        let empty = self.i18n.text("display-empty-list");
        let hls = self.i18n.text("display-hls");
        let error = match error {
            bank::NONE => &no_bank,
            stream::LOST => &lost,
            stream::EMPTY => &empty,
            stream::HLS => &hls,
            _ => error,
        };
        let file = self.playlist.current().map(|entry| entry.title.clone());
        let values = [("file", file.as_deref().unwrap_or("")), ("error", error)];
        self.show(self.i18n.format("display-cannot-play", &values));
        self.failures += 1;
        // Goes on with the next file, unless none of them plays.
        if self.failures < self.playlist.entries().len() {
            self.ended();
        } else {
            self.failures = 0;
            self.stop();
        }
    }

    fn chosen(&mut self, choice: Choice) {
        let (Choice::Open(paths) | Choice::Add(paths)) = &choice else {
            return match choice {
                Choice::Skin(path) => self.load_skin(&path),
                Choice::Bank(path) => self.set_bank(Some(path)),
                Choice::SongList(path) => {
                    self.config.song_list = Some(path);
                    self.set_song_lengths();
                }
                Choice::SavePlaylist(path) => {
                    let result = formats::write(&path, self.playlist.entries());
                    self.report(result);
                }
                Choice::SaveHtml(path) => self.save_html(&path),
                Choice::LoadPreset(path) => self.load_preset(&path),
                Choice::SavePreset(path) => self.export_preset(&path),
                Choice::Open(_) | Choice::Add(_) => unreachable!("matched above"),
            };
        };
        self.config.folder = paths
            .first()
            .and_then(|path| Some(path.parent()?.to_owned()));
        match &choice {
            Choice::Open(paths) => self.open(paths),
            _ => _ = self.add(paths),
        }
    }

    /// Then shows it in the browser.
    fn save_html(&mut self, path: &Path) {
        let entries = self.playlist.entries();
        let (_, duration) = self.playlist.durations();
        let values = [
            ("count", entries.len().to_string()),
            ("duration", duration_text(duration)),
        ];
        let values = values.each_ref().map(|(key, value)| (*key, value.as_str()));
        let summary = self.i18n.format("html-summary", &values);
        let title = self.i18n.text("menu-playlist");
        let page = html::page(entries, &self.i18n.code(), &title, &summary);
        let result = std::fs::write(path, page);
        if result.is_ok() {
            command::open(path);
        }
        self.report(result);
    }

    fn report(&mut self, result: std::io::Result<()>) {
        if let Err(e) = result {
            self.show(
                self.i18n
                    .format("display-cannot-save", &[("error", &e.to_string())]),
            );
        }
    }

    // Skins

    fn set_skin(&mut self, skin: Skin) {
        if self.skin.playlist_font != skin.playlist_font {
            self.fonts.request(skin.playlist_font.clone());
        }
        self.skin = skin;
        self.cursors.reset();
        for window in self.windows.iter_mut().flatten() {
            window.shaped = None;
        }
        self.controls = None;
    }

    fn load_skin(&mut self, path: &Path) {
        match Skin::load(path) {
            Ok(skin) => {
                self.set_skin(skin);
                let installed = self.folders.install_skin(path);
                self.config.skin = Some(installed.unwrap_or_else(|_| path.to_owned()));
                let name = path.file_stem().unwrap_or_default().to_string_lossy();
                self.show(self.i18n.format("display-skin", &[("name", &name)]));
            }
            Err(e) => {
                let error = e.to_string();
                self.show(
                    self.i18n
                        .format("display-cannot-load-skin", &[("error", &error)]),
                );
            }
        }
    }

    /// Installs the plugins among the files that were opened, and returns the others.
    fn install_plugins(&mut self, mut paths: Vec<PathBuf>) -> Vec<PathBuf> {
        for path in paths.extract_if(.., |path| is_plugin(path)) {
            let added = self.plugins.add_file(&path);
            self.plugin_added(added);
        }
        paths
    }

    fn plugin_added(&mut self, added: Result<Description, plugins::Error>) {
        match added {
            Ok(plugin) => {
                self.config.plugins_off.remove(&plugin.id);
                let name = plugin.texts(&self.i18n.code()).name;
                self.show(self.i18n.format("display-plugin", &[("name", &name)]));
            }
            Err(error) => self.show_plugin_error(error),
        }
    }

    fn show_plugin_error(&mut self, error: plugins::Error) {
        self.show(match error {
            plugins::Error::Damaged => self.i18n.text("display-plugin-damaged"),
            plugins::Error::Interface(_) => self.i18n.text("display-plugin-version"),
            plugins::Error::Write(error) => self
                .i18n
                .format("display-cannot-save", &[("error", &error)]),
        });
    }

    // Messages of the slides

    fn show_volume(&mut self) {
        let percent = format!("{:.0}", self.config.volume * 100.0);
        self.show(self.i18n.format("display-volume", &[("percent", &percent)]));
    }

    fn show_balance(&mut self) {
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

    fn show_seek(&mut self, position: f32) {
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
    fn show_gain(&mut self, slider: usize) {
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

    fn show_gains(&mut self, band: &str, gain: f32) {
        let values = [("band", band), ("gain", &format!("{gain:+.1}"))];
        self.show(self.i18n.format("display-equalizer", &values));
    }

    fn show_state(&mut self, key: &str, on: bool) {
        let state = self
            .i18n
            .text(if on { "display-on" } else { "display-off" });
        self.show(self.i18n.format(key, &[("state", &state)]));
    }

    // Saving

    fn save_later(&mut self, ctx: &egui::Context) {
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

    fn save(&mut self) {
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

impl App {
    fn logic(&mut self, ctx: &egui::Context) {
        self.poll();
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
