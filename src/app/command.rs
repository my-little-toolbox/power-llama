//! What buttons, menus and keys can ask for.

use std::path::PathBuf;

use eframe::egui::{self, ViewportCommand, ViewportId};

use super::App;
use super::files::Request as Question;
use super::menu::Page;
use super::window::Window;
use crate::audio::equalizer::{BANDS, Frequencies};
use crate::audio::gain;
use crate::audio::output::Device;
use crate::audio::presets::Preset;
use crate::config::{Applied, Place, TitleScroll};
use crate::i18n::write_model;
use crate::instance::Request;
use crate::playlist::Step;
use crate::render::main_window::Playback;
use crate::shortcuts::keys::Keys;
use crate::skin::Skin;
use crate::sources::{Choices, Found};
use crate::update::install;
use crate::update::release::Release;
use crate::visualizer::{self, Mode};
use crate::visuals::effects::Scene;

#[derive(Debug, Clone, PartialEq)]
pub enum Command {
    Previous,
    Play,
    /// Plays a line of the playlist.
    PlayIndex(usize),
    Pause,
    Stop,
    /// Fades out first.
    FadeOut,
    ToggleStopAfter,
    Next,
    /// The start of the playlist.
    First,
    Last,
    /// In seconds.
    SeekBy(f32),
    /// In seconds, from the start.
    SeekTo(f32),
    ChangeVolume(f32),
    ToggleShuffle,
    ToggleRepeat,
    /// In seconds.
    SetCrossfade(u32),
    ToggleCrossfadeAlbums,
    SetReplayGain(gain::Settings),
    /// `None`: that of the system.
    SetBank(Option<PathBuf>),
    /// Of the songs whose duration is not known.
    SetSongSeconds(u32),
    /// `None`: that of the collection where the files are.
    SetSongList(Option<PathBuf>),
    /// `None`: the default one of the system.
    SetOutput(Option<Device>),
    ToggleTime,
    SetVisualizer(Mode),
    /// In the windowshade mode.
    SetShadeVisualizer(Mode),
    SetVisualizerOptions(visualizer::Options),
    /// The window of the visualizations.
    ToggleVisuals,
    ToggleFullScreen,
    SetScene(Scene),
    /// By a number of scenes.
    StepScene(isize),
    ToggleSceneChanges,
    SetTitleScroll(TitleScroll),
    SetPlace(Place),

    Ask(Question),
    /// Asks for an address, to play it.
    OpenAddress,
    /// The same, to add it to the playlist.
    AddAddress,
    /// Finds things to play with this plugin.
    ShowSource(String),
    /// Which ones it finds.
    FilterSource(Choices),
    PlayFound(Found),
    /// To the playlist.
    AddFound(Found),
    /// The selected lines of the playlist, or what plays.
    AddBookmarks,
    ShowBookmarks,
    /// Plays it, in the place of the playlist.
    OpenBookmark(PathBuf),
    AddBookmarkToPlaylist(PathBuf),
    RemoveBookmark(PathBuf),
    RenameBookmark(PathBuf, String),
    /// By a number of lines.
    MoveBookmark(PathBuf, isize),
    ClearPlaylist,
    RemoveSelected,
    CropToSelected,
    RemoveMissing,
    RemoveDuplicates,
    /// Asks for the path of the selected entry.
    EditEntry,
    SetPath(u64, PathBuf),
    SelectAll,
    SelectNone,
    InvertSelection,
    SortByTitle,
    SortByPath,
    Reverse,
    Randomize,
    SetFontSize(u32),
    /// A line of the playlist joins the queue, or leaves it.
    ToggleQueued(usize),
    ToggleSelectedQueued,
    /// By a number of lines.
    MoveSelected(isize),
    /// The last change of the playlist.
    Undo,

    ToggleEqualizerOn,
    ToggleEqualizerAuto,
    /// All of them to the same gain, in decibels.
    SetBands(f32),
    SetFrequencies(Frequencies),
    SetPreset(Preset),
    /// Keeps the gains under a name.
    SavePreset(String),
    RemovePreset(String),
    ShowPresets,
    /// For the current file.
    SaveFilePreset,
    RemoveFilePreset,
    /// For the files that have none.
    SaveDefaultPreset,
    RemoveDefaultPreset,

    ToggleEqualizer,
    TogglePlaylist,
    ToggleMain,
    ToggleMainShade,
    ToggleEqualizerShade,
    TogglePlaylistShade,
    ToggleDoubleSize,
    /// The three windows drawn from skins, or a single one of our own.
    ToggleModern,
    /// The small player of the modern view, or the large one.
    ToggleSmall,
    ToggleOnTop,
    /// The three parts stay together, or not.
    ToggleTogether,
    /// Together, they stay where they are, instead of one under the other.
    SetKeepArrangement(bool),
    Minimize,
    /// In front of the other programs.
    Raise,
    /// `None`: the skin of Power Llama.
    SetSkin(Option<PathBuf>),
    RandomSkin,
    ToggleRandomSkin,
    /// Deletes its file.
    RemoveSkin(PathBuf),
    ShowSkins,
    OpenSkinsFolder,
    /// Of the modern view. `None`: that of the program.
    SetTheme(Option<PathBuf>),
    NewTheme,
    /// In a folder, with every setting, to change it.
    CopyTheme,
    OpenThemesFolder,
    /// `None`: that of the system.
    SetLanguage(Option<String>),
    /// Where the user adds some.
    OpenLanguagesFolder,
    OpenMenu(Page),
    ShowInfo,
    /// Those of the window about a file.
    SaveTags,
    /// Asks for a time in the current file.
    ShowJump,
    /// Finds a file of the playlist.
    ShowSearch,
    ShowAbout,
    ShowPreferences,
    /// The global ones.
    ToggleShortcuts,
    /// By the name of what it does. `None`: no keys.
    SetShortcut(&'static str, Option<Keys>),
    /// In the settings of the desktop.
    ConfigureShortcuts,

    ToggleAutoUpdate,
    TogglePrereleases,
    ToggleAutoUpdateTranslations,
    CheckTranslations,
    ToggleAutoUpdatePlugins,
    /// Downloads those of the plugins that are installed.
    UpdatePlugins,
    /// Downloads the catalog of the plugins, once.
    ListPlugins,
    /// By its identifier, as the next ones.
    InstallPlugin(String),
    RemovePlugin(String),
    /// Without removing it.
    TogglePlugin(String),
    /// All of them, in their order.
    SetSoundEffects(Vec<Applied>),
    CheckUpdates,
    InstallUpdate(Release),
    OpenPage(String),
    Restart,
    Exit,
}

impl App {
    pub(super) fn execute(&mut self, ctx: &egui::Context, command: Command) {
        let command = if self.config.modern.on {
            match self.modern_command(command) {
                Some(command) => command,
                None => return,
            }
        } else {
            command
        };
        match command {
            Command::Previous => self.go(Step::Previous),
            Command::Next => self.go(Step::Next),
            Command::Play => match self.playback {
                Playback::Paused => self.pause(false),
                _ => self.play_current(),
            },
            Command::PlayIndex(index) => {
                if let Some(id) = self.playlist.entries().get(index).map(|entry| entry.id) {
                    self.playlist.bring_forward(id);
                    self.play(id);
                }
            }
            Command::Pause => match self.playback {
                Playback::Playing => self.pause(true),
                Playback::Paused => self.pause(false),
                Playback::Stopped => {}
            },
            Command::Stop => self.stop(),
            Command::FadeOut => self.fade_out(),
            Command::ToggleStopAfter => {
                self.stop_after ^= true;
                self.show_state("display-stop-after", self.stop_after);
            }
            Command::First | Command::Last => {
                let entries = self.playlist.entries();
                let entry = match command {
                    Command::First => entries.first(),
                    _ => entries.last(),
                };
                if let Some(id) = entry.map(|entry| entry.id) {
                    self.playlist.bring_forward(id);
                    self.go_to(id);
                }
            }
            Command::SeekBy(seconds) => {
                self.seek(self.engine.position().as_secs_f32() + seconds);
            }
            Command::SeekTo(seconds) => self.seek(seconds),
            Command::ChangeVolume(change) => {
                self.config.volume = (self.config.volume + change).clamp(0.0, 1.0);
                self.apply_sound();
                self.show_volume();
            }
            Command::ToggleShuffle => {
                self.config.shuffle ^= true;
                self.show_state("display-shuffle", self.config.shuffle);
            }
            Command::ToggleRepeat => {
                self.config.repeat ^= true;
                self.show_state("display-repeat", self.config.repeat);
            }
            Command::SetCrossfade(seconds) => self.config.crossfade = seconds,
            Command::ToggleCrossfadeAlbums => self.config.crossfade_albums ^= true,
            Command::SetReplayGain(settings) => {
                self.config.replay_gain = settings;
                self.apply_sound();
            }
            Command::SetBank(path) => self.set_bank(path),
            Command::SetSongSeconds(seconds) => {
                self.config.song_seconds = seconds;
                self.set_song_lengths();
            }
            Command::SetSongList(path) => {
                self.config.song_list = path;
                self.set_song_lengths();
            }
            Command::SetOutput(device) => {
                self.engine
                    .set_output(device.as_ref().map(|d| d.id.clone()));
                self.config.output = device;
            }
            Command::ToggleTime => self.config.time_remaining ^= true,
            Command::SetVisualizer(mode) => {
                self.config.visualizer = mode;
                self.visualizer.mode = mode;
            }
            Command::SetShadeVisualizer(mode) => {
                self.config.shade_visualizer = mode;
                self.visualizer.shade_mode = mode;
            }
            Command::SetVisualizerOptions(options) => {
                self.config.visualizer_options = options;
                self.visualizer.options = options;
            }
            Command::ToggleVisuals => self.toggle_visuals(ctx),
            Command::ToggleFullScreen => self.toggle_full_screen(ctx),
            Command::SetScene(scene) => self.show_scene(ctx, scene),
            Command::StepScene(by) => self.step_scene(ctx, by),
            Command::ToggleSceneChanges => self.config.visuals.auto ^= true,
            Command::SetPlace(place) => self.set_place(place),
            Command::SetTitleScroll(scroll) => self.config.title_scroll = scroll,

            Command::Ask(request) => {
                let folder = self.config.folder.as_deref();
                let theme = self.theme_file();
                self.dialogs.ask(request, &self.i18n, folder, &theme);
            }
            Command::OpenAddress => self.open_address(true),
            Command::AddAddress => self.open_address(false),
            Command::ShowSource(id) => self.open_source(ctx, &id),
            Command::FilterSource(choices) => self.filter_source(choices),
            Command::PlayFound(found) => self.open_found(found, true),
            Command::AddFound(found) => self.open_found(found, false),
            Command::AddBookmarks => self.add_bookmarks(),
            Command::ShowBookmarks => self.open_bookmarks(),
            Command::OpenBookmark(path) => self.open_bookmark(&path, true),
            Command::AddBookmarkToPlaylist(path) => self.open_bookmark(&path, false),
            Command::RemoveBookmark(path) => self.remove_bookmark(&path),
            Command::RenameBookmark(path, name) => self.rename_bookmark(&path, &name),
            Command::MoveBookmark(path, by) => self.move_bookmark(&path, by),
            Command::ClearPlaylist => self.edit_playlist(|list| list.clear()),
            Command::RemoveSelected => self.edit_playlist(|list| list.remove_selected()),
            Command::CropToSelected => self.edit_playlist(|list| list.crop_to_selected()),
            Command::RemoveMissing => self.edit_playlist(|list| list.remove_missing()),
            Command::RemoveDuplicates => self.edit_playlist(|list| list.remove_duplicates()),
            Command::EditEntry => self.open_editor(),
            Command::SetPath(id, path) => {
                self.edit_playlist(|list| list.set_path(id, &path));
            }
            Command::SelectAll => self.playlist.select_all(),
            Command::SelectNone => self.playlist.select_none(),
            Command::InvertSelection => self.playlist.invert_selection(),
            Command::SortByTitle => self.edit_playlist(|list| list.sort_by_title()),
            Command::SortByPath => self.edit_playlist(|list| list.sort_by_path()),
            Command::Reverse => self.edit_playlist(|list| list.reverse()),
            Command::Randomize => self.edit_playlist(|list| list.randomize()),
            Command::SetFontSize(size) => self.config.playlist.font_size = size,
            Command::ToggleQueued(index) => {
                if let Some(entry) = self.playlist.entries().get(index) {
                    self.playlist.toggle_queued(entry.id);
                }
            }
            Command::ToggleSelectedQueued => self.playlist.toggle_selected_queued(),
            Command::MoveSelected(by) => {
                self.edit_playlist(|list| _ = list.move_selected(by));
                self.reveal_selection(by < 0);
            }
            Command::Undo => self.undo(),

            Command::ToggleEqualizerOn => {
                self.config.equalizer.on ^= true;
                self.apply_sound();
            }
            Command::ToggleEqualizerAuto => self.toggle_auto(),
            Command::SetBands(gain) => {
                self.config.equalizer.bands = [gain; BANDS];
                self.apply_sound();
                self.show_gains(&self.i18n.text("display-all-bands"), gain);
            }
            Command::SetFrequencies(frequencies) => {
                self.config.equalizer.frequencies = frequencies;
                self.apply_sound();
            }
            Command::SetPreset(preset) => self.set_preset(&preset),
            Command::SavePreset(name) => self.save_preset(name),
            Command::RemovePreset(name) => self.remove_preset(&name),
            Command::ShowPresets => self.open_presets(),
            Command::SaveFilePreset => self.save_file_preset(),
            Command::RemoveFilePreset => self.remove_file_preset(),
            Command::SaveDefaultPreset => self.set_default_preset(true),
            Command::RemoveDefaultPreset => self.set_default_preset(false),

            Command::ToggleEqualizer => self.config.equalizer.visible ^= true,
            Command::TogglePlaylist => self.config.playlist.visible ^= true,
            // Alone, it stays: nothing would be left to bring it back.
            Command::ToggleMain => {
                let others = self.config.equalizer.visible || self.config.playlist.visible;
                self.config.main_visible = !(self.config.main_visible && others);
            }
            Command::ToggleMainShade => {
                self.resize_docked(ctx, |app| app.config.main_shade ^= true)
            }
            Command::ToggleEqualizerShade => {
                self.resize_docked(ctx, |app| app.config.equalizer.shade ^= true)
            }
            Command::TogglePlaylistShade => {
                self.resize_docked(ctx, |app| app.config.playlist.shade ^= true)
            }
            Command::ToggleDoubleSize => {
                self.resize_docked(ctx, |app| app.config.double_size ^= true)
            }
            Command::ToggleModern => self.toggle_modern(ctx),
            Command::ToggleSmall => self.toggle_small(ctx),
            Command::ToggleOnTop => {
                self.config.always_on_top ^= true;
                let level = super::surface::level(&self.config);
                ctx.send_viewport_cmd_to(ViewportId::ROOT, ViewportCommand::WindowLevel(level));
            }
            Command::ToggleTogether => {
                self.change_attachment(|config| config.attached = Some(!config.is_together()))
            }
            Command::SetKeepArrangement(keep) => {
                self.change_attachment(|config| config.keep_arrangement = keep)
            }
            Command::Minimize => self.minimize(ctx),
            Command::Raise => self.raise(ctx),
            Command::SetSkin(None) => {
                self.config.skin = None;
                self.set_skin(Skin::builtin());
            }
            Command::SetSkin(Some(path)) => self.load_skin(&path),
            Command::RandomSkin => self.load_random_skin(),
            Command::ToggleRandomSkin => self.config.random_skin ^= true,
            Command::RemoveSkin(path) => self.remove_skin(ctx, &path),
            Command::ShowSkins => self.open_browser(),
            Command::OpenSkinsFolder => self.open_folder(&self.folders.skins()),
            Command::SetTheme(path) => self.set_theme(ctx, path.as_deref()),
            Command::NewTheme => self.new_theme(ctx),
            Command::CopyTheme => self.copy_theme(ctx),
            Command::OpenThemesFolder => self.open_folder(&self.folders.themes()),
            Command::SetLanguage(code) => {
                let update = self.config.auto_update_translations;
                self.translations.need(code.as_deref(), update);
                self.translations.list();
                self.config.language = code;
                self.read_texts();
            }
            Command::OpenLanguagesFolder => {
                let folder = self.folders.languages();
                match write_model(&folder) {
                    Ok(()) => open(&folder),
                    error => self.report(error),
                }
            }
            Command::OpenMenu(page) => self.open_menu(ctx, page),
            Command::ShowInfo => self.open_info(ctx),
            Command::SaveTags => self.save_tags(ctx),
            Command::ShowJump => self.open_jump(),
            Command::ShowSearch => self.open_search(),
            Command::ToggleShortcuts => self.config.shortcuts.on ^= true,
            Command::SetShortcut(id, keys) => self.config.shortcuts.set(id, keys),
            Command::ConfigureShortcuts => {
                if let Some(shortcuts) = &self.shortcuts {
                    shortcuts.configure();
                }
            }
            Command::ShowPreferences => self.open_preferences(ctx),
            Command::ShowAbout => self.about = Some(Window::default()),

            Command::ToggleAutoUpdate => self.config.auto_update ^= true,
            Command::TogglePrereleases => self.config.prereleases ^= true,
            Command::ToggleAutoUpdateTranslations => {
                self.config.auto_update_translations ^= true;
            }
            Command::CheckTranslations => {
                self.translations.check(self.config.language.as_deref());
            }
            Command::ToggleAutoUpdatePlugins => self.config.auto_update_plugins ^= true,
            Command::UpdatePlugins => self.plugins.update(true),
            Command::ListPlugins => self.plugins.list(),
            Command::InstallPlugin(id) => self.plugins.install(&id),
            Command::RemovePlugin(id) => self.remove_plugin(&id),
            Command::TogglePlugin(id) => self.toggle_plugin(id),
            Command::SetSoundEffects(effects) => self.set_sound_effects(effects),
            Command::CheckUpdates => {
                self.about = Some(Window::default());
                self.updater.check(false, self.config.prereleases);
            }
            Command::InstallUpdate(release) => self.updater.install(release),
            Command::OpenPage(url) => ctx.open_url(egui::OpenUrl::new_tab(url)),
            Command::Restart => {
                if let Some(program) = self.updater.program.clone() {
                    // Before the new one reads them.
                    self.save();
                    match install::restart(&program, &Request::default()) {
                        Ok(()) => {
                            ctx.send_viewport_cmd_to(ViewportId::ROOT, ViewportCommand::Close)
                        }
                        Err(e) => self.report(Err(e)),
                    }
                }
            }
            Command::Exit => ctx.send_viewport_cmd_to(ViewportId::ROOT, ViewportCommand::Close),
        }
    }
}

/// Shows a folder or a file with the program that the system chooses.
impl App {
    /// One where the user may add files.
    fn open_folder(&mut self, folder: &std::path::Path) {
        match std::fs::create_dir_all(folder) {
            Ok(()) => open(folder),
            error => self.report(error),
        }
    }
}

pub(super) fn open(path: &std::path::Path) {
    let program = if cfg!(windows) {
        "explorer"
    } else if cfg!(target_os = "macos") {
        "open"
    } else {
        "xdg-open"
    };
    if let Ok(mut child) = std::process::Command::new(program).arg(path).spawn() {
        // Waited for, or it would stay as a zombie.
        std::thread::spawn(move || child.wait());
    }
}
