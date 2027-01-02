//! Settings kept between two launches.

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::time::Duration;

use directories::ProjectDirs;
use serde::{Deserialize, Serialize};

use crate::audio::equalizer::{self, BANDS, Frequencies, MAX_GAIN};
use crate::audio::gain::{self, MAX_PREAMP};
use crate::audio::lengths;
use crate::audio::output::Device;
use crate::audio::presets::Preset;
use crate::render::layout::PLAYLIST_FONT;
use crate::shortcuts;
use crate::sources::Choices;
use crate::theme::package::{self, is_picture, is_theme};
use crate::visualizer::{self, Mode};

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Config {
    /// Code of a language. `None`: that of the system.
    pub language: Option<String>,
    /// A .wsz file or a folder. `None`: the skin of Power Llama.
    pub skin: Option<PathBuf>,
    /// Another one for each file that is played.
    pub random_skin: bool,
    pub volume: f32,
    pub balance: f32,
    pub shuffle: bool,
    pub repeat: bool,
    /// Of a file into the next one, in seconds. 0: they follow without a gap.
    pub crossfade: u32,
    /// Also between two files of the same album.
    pub crossfade_albums: bool,
    /// Of the plugins, in the order in which the sound goes through them.
    pub effects: Vec<Applied>,
    /// A .sf2 file, for MIDI. `None`: that of the system.
    pub sound_bank: Option<PathBuf>,
    /// Of the songs that never end by themselves, when no list knows them.
    pub song_seconds: u32,
    /// A Songlengths.md5 file. `None`: that of the collection where the files are.
    pub song_list: Option<PathBuf>,
    /// `None`: the default one of the system.
    pub output: Option<Device>,
    pub time_remaining: bool,
    pub visualizer: Mode,
    /// In the windowshade mode.
    pub shade_visualizer: Mode,
    pub title_scroll: TitleScroll,
    pub place: Place,
    pub double_size: bool,
    pub always_on_top: bool,
    /// Installs new versions without asking.
    pub auto_update: bool,
    /// Also betas and release candidates.
    pub prereleases: bool,
    /// Those that are missing are downloaded anyway.
    pub auto_update_translations: bool,
    /// Those that are installed.
    pub auto_update_plugins: bool,
    /// Identifiers of the plugins that are installed but do not serve.
    pub plugins_off: BTreeSet<String>,
    /// The equalizer and the playlist can stay without the main window.
    pub main_visible: bool,
    pub main_shade: bool,
    /// The three parts stay together, as `keep_arrangement` says. `None`: only where programs cannot place their windows.
    pub attached: Option<bool>,
    /// Together, they stay where the user put them, each in its window, instead of one under the other in a single one.
    pub keep_arrangement: bool,
    /// Of the main window, in points. `None`: in the middle of the screen.
    pub position: Option<[f32; 2]>,
    /// Programs cannot place their windows (Wayland). Not a setting: found at each launch.
    #[serde(skip)]
    pub system_places: bool,
    pub visualizer_options: visualizer::Options,
    pub visuals: Visuals,
    /// What was chosen in the windows of the sources, by plugin.
    pub sources: BTreeMap<String, Choices>,
    pub replay_gain: gain::Settings,
    pub equalizer: Equalizer,
    pub playlist: Playlist,
    pub modern: Modern,
    /// Global ones.
    pub shortcuts: shortcuts::Settings,
    /// Last folder of the file dialogs.
    pub folder: Option<PathBuf>,
}

/// An effect of a plugin.
#[derive(Debug, Default, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Applied {
    /// Identifiers.
    pub plugin: String,
    pub effect: String,
    pub on: bool,
    /// Of its parameters that were changed.
    pub values: BTreeMap<String, f32>,
}

/// Where the desktop shows the player.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Place {
    #[default]
    Taskbar,
    /// The notification area.
    Tray,
    Both,
}

/// How a title too long for the taskbar moves.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum TitleScroll {
    Off,
    #[default]
    Loop,
    /// To the end, then back.
    Bounce,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Equalizer {
    pub visible: bool,
    /// Of its window. `None`: under the main one.
    pub position: Option<[f32; 2]>,
    pub shade: bool,
    pub on: bool,
    pub auto: bool,
    pub frequencies: Frequencies,
    pub preamp: f32,
    pub bands: [f32; BANDS],
    /// The gains to go back to after a file that has its own.
    pub before_auto: Option<Preset>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Playlist {
    pub visible: bool,
    /// Of its window. `None`: under the others.
    pub position: Option<[f32; 2]>,
    pub shade: bool,
    /// Size, in steps beyond the smallest.
    pub steps_x: i32,
    pub steps_y: i32,
    /// Of the titles.
    pub font_size: u32,
}

/// The view that takes the place of the three windows.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Modern {
    pub on: bool,
    /// The user said whether they want it. Until then, the program asks when it starts.
    pub chosen: bool,
    /// In points.
    pub size: [f32; 2],
    /// `None`: where the main window is.
    pub position: Option<[f32; 2]>,
    /// The small player, which has its own place.
    pub small: bool,
    pub small_position: Option<[f32; 2]>,
    /// A .poncho file, a picture or a folder. `None`: that of the program.
    pub theme: Option<PathBuf>,
}

impl Default for Modern {
    fn default() -> Self {
        Self {
            on: false,
            chosen: false,
            size: [840.0, 560.0],
            position: None,
            small: false,
            small_position: None,
            theme: None,
        }
    }
}

/// The window of the visualizations.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Visuals {
    /// Its identifier. Empty: the first one.
    pub scene: String,
    /// The scenes change by themselves.
    pub auto: bool,
    /// Of the window, in points.
    pub size: Option<[f32; 2]>,
}

impl Default for Visuals {
    fn default() -> Self {
        Self {
            scene: String::new(),
            auto: true,
            size: None,
        }
    }
}

impl Default for Config {
    fn default() -> Self {
        Self {
            language: None,
            skin: None,
            random_skin: false,
            volume: 0.8,
            balance: 0.0,
            shuffle: false,
            repeat: false,
            crossfade: 0,
            crossfade_albums: false,
            effects: Vec::new(),
            sound_bank: None,
            song_seconds: lengths::USUAL,
            song_list: None,
            output: None,
            time_remaining: false,
            visualizer: Mode::default(),
            shade_visualizer: Mode::default(),
            title_scroll: TitleScroll::default(),
            place: Place::default(),
            double_size: false,
            always_on_top: false,
            auto_update: true,
            prereleases: false,
            auto_update_translations: true,
            auto_update_plugins: true,
            plugins_off: BTreeSet::new(),
            main_visible: true,
            main_shade: false,
            attached: None,
            keep_arrangement: false,
            position: None,
            system_places: false,
            visualizer_options: visualizer::Options::default(),
            visuals: Visuals::default(),
            sources: BTreeMap::new(),
            replay_gain: gain::Settings::default(),
            equalizer: Equalizer::default(),
            playlist: Playlist::default(),
            modern: Modern::default(),
            shortcuts: shortcuts::Settings::default(),
            folder: None,
        }
    }
}

impl Default for Equalizer {
    fn default() -> Self {
        Self {
            visible: true,
            position: None,
            shade: false,
            on: true,
            auto: false,
            frequencies: Frequencies::default(),
            preamp: 0.0,
            bands: [0.0; BANDS],
            before_auto: None,
        }
    }
}

impl Equalizer {
    pub fn settings(&self) -> equalizer::Settings {
        equalizer::Settings {
            on: self.on,
            frequencies: self.frequencies,
            preamp: self.preamp,
            bands: self.bands,
        }
    }
}

impl Default for Playlist {
    fn default() -> Self {
        Self {
            visible: true,
            position: None,
            shade: false,
            steps_x: 0,
            steps_y: 4,
            font_size: PLAYLIST_FONT,
        }
    }
}

impl Config {
    /// Default settings when the file is missing. What cannot be understood is left out, and the file is kept as a
    /// `.bak`: the next change would replace it.
    pub fn load(path: &Path) -> Self {
        let text = match fs::read_to_string(path) {
            Err(e) if e.kind() == io::ErrorKind::NotFound => return Self::default(),
            text => text.unwrap_or_default(),
        };
        let config = toml::from_str(&text).unwrap_or_else(|_| {
            let _ = fs::copy(path, path.with_extension("bak"));
            let mut settings: toml::Table = text.parse().unwrap_or_default();
            settings.retain(|name, value| {
                let alone = toml::Table::from_iter([(name.to_owned(), value.clone())]);
                alone.try_into::<Self>().is_ok()
            });
            settings.try_into().unwrap_or_default()
        });
        Self::checked(config)
    }

    /// The file may have been edited by hand.
    fn checked(mut self) -> Self {
        let within = |value: f32, low: f32, high: f32| {
            if value.is_finite() {
                value.clamp(low, high)
            } else {
                0.0
            }
        };
        self.volume = within(self.volume, 0.0, 1.0);
        self.balance = within(self.balance, -1.0, 1.0);
        self.crossfade = self.crossfade.min(12);
        // An hour.
        self.song_seconds = self.song_seconds.clamp(60, 3600);
        if self.visualizer == Mode::Meter {
            self.visualizer = Mode::default();
        }
        let size = &mut self.visuals.size;
        *size = size.filter(|size| size.iter().all(|side| (100.0..10000.0).contains(side)));
        if !self
            .modern
            .size
            .iter()
            .all(|side| (100.0..10000.0).contains(side))
        {
            self.modern.size = Modern::default().size;
        }
        self.playlist.font_size = self.playlist.font_size.clamp(6, 32);
        let preamp = &mut self.replay_gain.preamp;
        *preamp = within(*preamp, -MAX_PREAMP, MAX_PREAMP);
        let equalizer = &mut self.equalizer;
        equalizer.preamp = within(equalizer.preamp, -MAX_GAIN, MAX_GAIN);
        equalizer.before_auto = equalizer.before_auto.take().map(Preset::checked);
        for band in &mut equalizer.bands {
            *band = within(*band, -MAX_GAIN, MAX_GAIN);
        }
        for position in [
            &mut self.position,
            &mut self.equalizer.position,
            &mut self.playlist.position,
            &mut self.modern.position,
            &mut self.modern.small_position,
        ] {
            *position = position.filter(|at| at.iter().all(|side| side.is_finite()));
        }
        self
    }

    pub fn song_lengths(&self) -> lengths::Settings {
        lengths::Settings {
            seconds: self.song_seconds,
            list: self.song_list.clone(),
        }
    }

    /// The three parts stay together, in one way or the other.
    pub fn is_together(&self) -> bool {
        self.attached.unwrap_or(self.system_places)
    }

    /// The three parts are in a single window.
    pub fn is_attached(&self) -> bool {
        self.is_together() && !self.moves_together()
    }

    /// Each part has its window, and moving one moves them all: only where the program can place them.
    pub fn moves_together(&self) -> bool {
        self.is_together() && self.keep_arrangement && !self.system_places
    }

    pub fn save(&self, path: &Path) -> io::Result<()> {
        let text = toml::to_string_pretty(self).map_err(io::Error::other)?;
        write_atomically(path, &text)
    }
}

/// A crash never leaves half a file.
pub(crate) fn write_atomically(path: &Path, content: impl AsRef<[u8]>) -> io::Result<()> {
    if let Some(folder) = path.parent() {
        fs::create_dir_all(folder)?;
    }
    let part = path.with_extension("part");
    fs::write(&part, content)?;
    fs::rename(part, path)
}

/// Folders of the user.
#[derive(Debug, Clone)]
pub struct Folders {
    config: PathBuf,
    data: PathBuf,
}

impl Folders {
    pub fn new() -> Self {
        match ProjectDirs::from("", "", "power-llama") {
            Some(dirs) => Self {
                config: dirs.config_dir().to_owned(),
                data: dirs.data_dir().to_owned(),
            },
            None => Self {
                config: ".".into(),
                data: ".".into(),
            },
        }
    }

    pub fn config_file(&self) -> PathBuf {
        self.config.join("config.toml")
    }

    /// Where launches of the program find each other.
    pub fn instance(&self) -> PathBuf {
        self.data.clone()
    }

    /// The playlist, found again at the next launch.
    pub fn playlist_file(&self) -> PathBuf {
        self.data.join("playlist.m3u8")
    }

    /// The languages that the user adds.
    pub fn languages(&self) -> PathBuf {
        self.data.join("languages")
    }

    /// The languages that the program downloads.
    pub fn translations(&self) -> PathBuf {
        self.data.join("translations")
    }

    /// Those that are installed, and the catalog.
    pub fn plugins(&self) -> PathBuf {
        self.data.join("plugins")
    }

    /// Where the texts are: those of the user win.
    pub fn texts(&self) -> [PathBuf; 2] {
        [self.languages(), self.translations()]
    }

    pub fn bookmarks_file(&self) -> PathBuf {
        self.data.join("bookmarks.m3u8")
    }

    /// The presets of the equalizer.
    pub fn presets_file(&self) -> PathBuf {
        self.config.join("presets.toml")
    }

    pub fn skins(&self) -> PathBuf {
        self.data.join("skins")
    }

    pub fn themes(&self) -> PathBuf {
        self.data.join("themes")
    }

    /// Skins of the user: name and path, sorted.
    pub fn installed_skins(&self) -> Vec<(String, PathBuf)> {
        listed(&self.skins(), |path| path.is_dir() || is_skin(path))
    }

    pub fn installed_themes(&self) -> Vec<(String, PathBuf)> {
        listed(&self.themes(), |path| is_theme(path) || is_picture(path))
    }

    /// Copies a skin with the others. One that is already there, or a folder, stays in place.
    pub fn install_skin(&self, path: &Path) -> io::Result<PathBuf> {
        install(&self.skins(), path)
    }

    /// In the same way.
    pub fn install_theme(&self, path: &Path) -> io::Result<PathBuf> {
        install(&self.themes(), path)
    }

    /// Writes a skin with the others. One that is already there is not written again, and another one with the
    /// same name stays.
    pub fn add_skin(&self, name: &str, bytes: &[u8]) -> io::Result<PathBuf> {
        add(&self.skins(), name, "wsz", bytes)
    }

    pub fn add_theme(&self, name: &str, bytes: &[u8]) -> io::Result<PathBuf> {
        add(&self.themes(), name, package::EXTENSION, bytes)
    }

    /// A folder that does not exist yet, for a theme that the user makes.
    pub fn new_theme(&self, name: &str) -> PathBuf {
        let name = clean_name(name, "theme");
        let mut folder = self.themes().join(&name);
        for number in 2.. {
            if !folder.exists() {
                break;
            }
            folder = self.themes().join(format!("{name} ({number})"));
        }
        folder
    }
}

fn listed(folder: &Path, is_one: impl Fn(&Path) -> bool) -> Vec<(String, PathBuf)> {
    let entries = fs::read_dir(folder).into_iter().flatten().flatten();
    let mut found: Vec<_> = entries
        .map(|entry| entry.path())
        .filter(|path| is_one(path))
        .filter_map(|path| {
            let name = if path.is_dir() {
                path.file_name()?
            } else {
                path.file_stem()?
            };
            Some((name.to_string_lossy().into_owned(), path))
        })
        .collect();
    found.sort_by_key(|(name, _)| name.to_lowercase());
    found
}

fn install(folder: &Path, path: &Path) -> io::Result<PathBuf> {
    let Some(name) = path.file_name().filter(|_| path.is_file()) else {
        return Ok(path.to_owned());
    };
    let target = folder.join(name);
    if !target.exists() {
        fs::create_dir_all(folder)?;
        fs::copy(path, &target)?;
    } else if fs::read(path)? != fs::read(&target)? {
        // Another one with the same name: used from where it is.
        return Ok(path.to_owned());
    }
    Ok(target)
}

fn add(folder: &Path, name: &str, extension: &str, bytes: &[u8]) -> io::Result<PathBuf> {
    let mut path = folder.join(format!("{name}.{extension}"));
    for number in 2.. {
        match fs::read(&path) {
            Ok(known) if known == bytes => return Ok(path),
            Err(e) if e.kind() == io::ErrorKind::NotFound => break,
            _ => path = folder.join(format!("{name} ({number}).{extension}")),
        }
    }
    write_atomically(&path, bytes)?;
    Ok(path)
}

/// Of a file, without its extension. `usual`: when nothing is left.
pub fn clean_name(name: &str, usual: &str) -> String {
    let is_allowed = |c: &char| !c.is_control() && !r#"/\:*?"<>|"#.contains(*c);
    let name: String = name.chars().filter(is_allowed).collect();
    let name = name.trim_matches(['.', ' ']).chars();
    let name: String = name.take(LONGEST_NAME).collect();
    if name.is_empty() {
        usual.to_owned()
    } else {
        name.trim_end().to_owned()
    }
}

impl Default for Folders {
    fn default() -> Self {
        Self::new()
    }
}

/// Of the name of a file, in characters.
pub const LONGEST_NAME: usize = 80;

pub fn is_skin(path: &Path) -> bool {
    path.extension()
        .is_some_and(|e| e.eq_ignore_ascii_case("wsz") || e.eq_ignore_ascii_case("zip"))
}

/// Between a change and its writing.
pub const SAVE_DELAY: Duration = Duration::from_secs(2);

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_new_skin_never_replaces_another_one() {
        let data = std::env::temp_dir().join(format!("power-llama-skin-{}", std::process::id()));
        let _ = fs::remove_dir_all(&data);
        let folders = Folders {
            config: data.clone(),
            data: data.clone(),
        };
        let add = |bytes: &[u8]| {
            let path = folders.add_skin("v1.2 blue", bytes).unwrap();
            assert_eq!(fs::read(&path).unwrap(), bytes);
            path.file_name().unwrap().to_string_lossy().into_owned()
        };
        assert_eq!(add(b"one"), "v1.2 blue.wsz");
        assert_eq!(add(b"two"), "v1.2 blue (2).wsz");
        assert_eq!(add(b"one"), "v1.2 blue.wsz");
        assert_eq!(add(b"two"), "v1.2 blue (2).wsz");
        let _ = fs::remove_dir_all(&data);
    }

    /// Also someone whose settings are older than the question.
    #[test]
    fn a_view_is_asked_until_one_is_chosen() {
        let read = |text: &str| toml::from_str::<Config>(text).unwrap().modern;
        assert!(!Config::default().modern.chosen);
        assert!(!read("volume = 0.5").chosen);
        assert!(!read("[modern]\non = true").chosen);
        let chosen = read("[modern]\non = false\nchosen = true");
        assert!(chosen.chosen && !chosen.on);
    }

    #[test]
    fn survives_a_round_trip_and_a_bad_file() {
        let folder = std::env::temp_dir().join(format!("power-llama-cfg-{}", std::process::id()));
        let path = folder.join("config.toml");
        let mut config = Config {
            language: Some("fr".to_owned()),
            volume: 0.5,
            ..Config::default()
        };
        config.equalizer.bands[2] = 3.0;
        config.equalizer.before_auto = Some(Preset::default());
        config.save(&path).unwrap();
        assert_eq!(Config::load(&path), config);
        fs::write(
            &path,
            "volume = 7.0\n[playlist]\nshade = true\nfont_size = 900\n",
        )
        .unwrap();
        let loaded = Config::load(&path);
        assert_eq!(loaded.volume, 1.0);
        assert_eq!(loaded.playlist.font_size, 32);
        assert!(loaded.playlist.shade && loaded.playlist.visible);
        let backup = path.with_extension("bak");
        assert!(!backup.exists());
        fs::write(&path, "nonsense").unwrap();
        assert_eq!(Config::load(&path), Config::default());
        assert_eq!(fs::read_to_string(&backup).unwrap(), "nonsense");
        // A single wrong value does not take the others with it.
        let text = "volume = 0.25\nplace = \"tary\"\nshuffle = true\n[equalizer]\non = false\n";
        fs::write(&path, text).unwrap();
        let expected = Config {
            volume: 0.25,
            shuffle: true,
            ..Config::default()
        };
        let loaded = Config::load(&path);
        assert!(!loaded.equalizer.on);
        let equalizer = expected.equalizer.clone();
        assert_eq!(
            Config {
                equalizer,
                ..loaded
            },
            expected
        );
        assert_eq!(fs::read_to_string(&backup).unwrap(), text);
        fs::remove_dir_all(&folder).unwrap();
    }
}
