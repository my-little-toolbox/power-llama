//! Presets of the equalizer: those of the program, those of the user, and the .eqf files.

use std::path::Path;
use std::{fs, io};

use serde::{Deserialize, Serialize};

use super::equalizer::{BANDS, MAX_GAIN};
use crate::config::write_atomically;

#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Preset {
    pub name: String,
    /// Gains in decibels.
    pub preamp: f32,
    pub bands: [f32; BANDS],
}

impl Preset {
    /// The same sound, as far as an .eqf file can tell.
    fn sounds_like(&self, other: &Self) -> bool {
        let gains = |preset: &Self| preset.bands.into_iter().chain([preset.preamp]);
        gains(self)
            .zip(gains(other))
            .all(|(a, b)| to_byte(a) == to_byte(b))
    }

    /// The file may have been edited by hand.
    pub fn checked(mut self) -> Self {
        for gain in self.bands.iter_mut().chain([&mut self.preamp]) {
            *gain = if gain.is_finite() {
                gain.clamp(-MAX_GAIN, MAX_GAIN)
            } else {
                0.0
            };
        }
        self
    }
}

/// The presets of the user.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Library {
    /// For the files that have none. Before the lists, as TOML wants it.
    pub default: Option<Preset>,
    /// Sorted by name. Each name is there once.
    presets: Vec<Preset>,
    /// Each one has the name of the file that it is for. Sorted too.
    files: Vec<Preset>,
}

/// Adds a preset, or replaces the one that has its name.
fn put(presets: &mut Vec<Preset>, preset: Preset) {
    match presets.iter_mut().find(|other| other.name == preset.name) {
        Some(other) => *other = preset,
        None => {
            presets.push(preset);
            presets.sort_by_cached_key(|p| p.name.to_lowercase());
        }
    }
}

impl Library {
    /// Empty when there is no file yet. A file that cannot be understood is kept as a `.bak`: the
    /// next change would replace it.
    pub fn load(path: &Path) -> io::Result<Self> {
        let text = match fs::read_to_string(path) {
            Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(Self::default()),
            text => text,
        };
        let library = text.and_then(|text| toml::from_str(&text).map_err(io::Error::other));
        let read: Self = library.inspect_err(|_| _ = fs::copy(path, path.with_extension("bak")))?;
        let mut library = Self {
            default: read.default.map(Preset::checked),
            ..Self::default()
        };
        for preset in read.presets {
            library.set(preset.checked());
        }
        for preset in read.files {
            library.set_for_file(preset.checked());
        }
        Ok(library)
    }

    pub fn save(&self, path: &Path) -> io::Result<()> {
        let text = toml::to_string_pretty(self).map_err(io::Error::other)?;
        write_atomically(path, &text)
    }

    pub fn presets(&self) -> &[Preset] {
        &self.presets
    }

    pub fn position(&self, name: &str) -> Option<usize> {
        self.presets.iter().position(|preset| preset.name == name)
    }

    /// Adds a preset, or replaces the one that has its name.
    pub fn set(&mut self, preset: Preset) {
        put(&mut self.presets, preset);
    }

    pub fn remove(&mut self, name: &str) {
        self.presets.retain(|preset| preset.name != name);
    }

    /// `file`: its name, without its folders.
    pub fn for_file(&self, file: &str) -> Option<&Preset> {
        self.files.iter().find(|preset| preset.name == file)
    }

    /// For the file that has the name of the preset.
    pub fn set_for_file(&mut self, preset: Preset) {
        put(&mut self.files, preset);
    }

    pub fn remove_for_file(&mut self, file: &str) {
        self.files.retain(|preset| preset.name != file);
    }

    /// Adds the presets of a file, but those that are already there. Nothing is replaced: a number
    /// follows a name that is taken. Returns how many were added.
    pub fn import(&mut self, presets: Vec<Preset>) -> usize {
        let mut added = 0;
        for mut preset in presets {
            preset.name = match preset.name.trim() {
                "" => "Preset".to_owned(),
                name => name.to_owned(),
            };
            let name = preset.name.clone();
            let known = |other: &Preset| other.name == name && other.sounds_like(&preset);
            let mut new = !builtin().any(|other| known(&other));
            let mut number = 1;
            while new && let Some(index) = self.position(&preset.name) {
                new = !self.presets[index].sounds_like(&preset);
                number += 1;
                preset.name = format!("{name} ({number})");
            }
            if !new {
                continue;
            }
            self.set(preset);
            added += 1;
        }
        added
    }
}

/// The presets of the program.
pub fn builtin() -> impl Iterator<Item = Preset> {
    PRESETS.iter().map(|(name, bands)| Preset {
        name: (*name).to_owned(),
        preamp: 0.0,
        bands: *bands,
    })
}

/// By their usual names.
const PRESETS: [(&str, [f32; BANDS]); 16] = [
    ("Flat", [0.0; BANDS]),
    (
        "Classical",
        [0.0, 0.0, 0.0, 0.0, 0.0, 0.0, -4.8, -4.8, -4.8, -6.0],
    ),
    ("Club", [0.0, 0.0, 2.4, 3.6, 3.6, 3.6, 2.4, 0.0, 0.0, 0.0]),
    (
        "Dance",
        [6.0, 4.2, 1.2, 0.0, 0.0, -3.6, -4.8, -4.8, 0.0, 0.0],
    ),
    (
        "Full Bass",
        [6.0, 6.0, 6.0, 3.6, 1.2, -2.4, -4.8, -6.0, -6.6, -6.6],
    ),
    (
        "Full Bass & Treble",
        [4.2, 3.6, 0.0, -4.2, -3.0, 1.2, 5.4, 6.6, 7.2, 7.2],
    ),
    (
        "Full Treble",
        [-6.0, -6.0, -6.0, -2.4, 1.8, 6.6, 9.6, 9.6, 9.6, 10.2],
    ),
    (
        "Headphones",
        [3.0, 6.6, 3.0, -2.4, -1.2, 1.2, 3.0, 5.4, 7.2, 8.4],
    ),
    (
        "Large Hall",
        [6.0, 6.0, 3.6, 3.6, 0.0, -3.0, -3.0, -3.0, 0.0, 0.0],
    ),
    ("Live", [-3.0, 0.0, 2.4, 3.0, 3.6, 3.6, 2.4, 1.8, 1.8, 1.2]),
    ("Party", [4.2, 4.2, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 4.2, 4.2]),
    (
        "Pop",
        [-1.2, 3.0, 4.2, 4.8, 3.0, 0.0, -1.2, -1.2, -1.2, -1.2],
    ),
    (
        "Reggae",
        [0.0, 0.0, 0.0, -3.6, 0.0, 4.2, 4.2, 0.0, 0.0, 0.0],
    ),
    (
        "Rock",
        [4.8, 3.0, -3.6, -4.8, -2.4, 2.4, 5.4, 6.6, 6.6, 6.6],
    ),
    ("Soft", [3.0, 1.2, 0.0, -1.2, 0.0, 2.4, 4.8, 5.4, 6.0, 6.6]),
    (
        "Techno",
        [4.8, 3.6, 0.0, -3.6, -3.0, 0.0, 4.8, 6.0, 6.0, 5.4],
    ),
];

/// The format demands these exact bytes.
const EQF_HEADER: &[u8] = b"Winamp EQ library file v1.1\x1a!--";
const EQF_NAME: usize = 257;
const EQF_ENTRY: usize = EQF_NAME + BANDS + 1;
/// 0 dB in these files, which go from 0 (+12 dB) to `EQF_LAST` (-12 dB).
const EQF_MIDDLE: u8 = 31;
const EQF_LAST: u8 = 63;

fn from_byte(byte: u8) -> f32 {
    let byte = byte.min(EQF_LAST);
    let from_middle = f32::from(EQF_MIDDLE) - f32::from(byte);
    let steps = if byte < EQF_MIDDLE {
        EQF_MIDDLE
    } else {
        EQF_LAST - EQF_MIDDLE
    };
    from_middle / f32::from(steps) * MAX_GAIN
}

fn to_byte(gain: f32) -> u8 {
    let steps = if gain > 0.0 {
        EQF_MIDDLE
    } else {
        EQF_LAST - EQF_MIDDLE
    };
    (f32::from(EQF_MIDDLE) - gain / MAX_GAIN * f32::from(steps)).round() as u8
}

/// Reads an .eqf file, or a library (.q1): the same format, with several presets.
pub fn read_eqf(bytes: &[u8]) -> Option<Vec<Preset>> {
    let entries = bytes.strip_prefix(EQF_HEADER)?;
    let presets = entries.as_chunks::<EQF_ENTRY>().0.iter().map(|entry| {
        let (name, values) = entry.split_at(EQF_NAME);
        let end = name.iter().position(|&b| b == 0).unwrap_or(EQF_NAME);
        let name = &name[..end];
        Preset {
            // Old files have the encoding of their system, most often a Western one.
            name: match std::str::from_utf8(name) {
                Ok(name) => name.to_owned(),
                Err(_) => name.iter().copied().map(char::from).collect(),
            },
            bands: std::array::from_fn(|i| from_byte(values[i])),
            preamp: from_byte(values[BANDS]),
        }
    });
    Some(presets.collect())
}

pub fn write_eqf(preset: &Preset) -> Vec<u8> {
    let mut bytes = EQF_HEADER.to_vec();
    let mut name = preset.name.as_bytes().to_vec();
    name.resize(EQF_NAME, 0);
    name[EQF_NAME - 1] = 0;
    bytes.extend(name);
    bytes.extend(
        preset
            .bands
            .iter()
            .chain([&preset.preamp])
            .map(|&g| to_byte(g)),
    );
    bytes
}

#[cfg(test)]
mod tests {
    use super::*;

    fn preset(name: &str, gain: f32) -> Preset {
        Preset {
            name: name.to_owned(),
            bands: [gain; BANDS],
            preamp: 0.0,
        }
    }

    fn names(library: &Library) -> Vec<&str> {
        library.presets().iter().map(|p| p.name.as_str()).collect()
    }

    #[test]
    fn eqf_files() {
        let preset = Preset {
            name: "Mine".to_owned(),
            bands: [12.0, -12.0, 0.0, 6.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0],
            preamp: 3.0,
        };
        let bytes = write_eqf(&preset);
        assert_eq!(bytes.len(), EQF_HEADER.len() + EQF_ENTRY);
        let read = read_eqf(&bytes).unwrap().remove(0);
        assert_eq!(read.name, "Mine");
        for (a, b) in read.bands.iter().zip(preset.bands) {
            assert!((a - b).abs() < 0.3, "{a} {b}");
        }
        // These are exact: a flat preset stays flat.
        assert_eq!(read.bands[..3], preset.bands[..3]);
        assert_eq!(read_eqf(b"something else"), None);
        for byte in 0..=EQF_LAST {
            assert_eq!(to_byte(from_byte(byte)), byte);
        }
    }

    #[test]
    fn eqf_libraries() {
        let mut bytes = write_eqf(&preset("One", 3.0));
        let mut second = write_eqf(&preset("Caf_", 6.0));
        second[EQF_HEADER.len() + 3] = 0xe9;
        bytes.extend(&second[EQF_HEADER.len()..]);
        // A file that was cut.
        bytes.extend([b'x'; 20]);
        let read = read_eqf(&bytes).unwrap();
        let names: Vec<_> = read.iter().map(|p| p.name.as_str()).collect();
        assert_eq!(names, ["One", "Café"]);
    }

    #[test]
    fn a_name_is_there_once() {
        let mut library = Library::default();
        library.set(preset("b", 1.0));
        library.set(preset("A", 2.0));
        library.set(preset("b", 3.0));
        assert_eq!(names(&library), ["A", "b"]);
        assert_eq!(library.presets()[1].bands[0], 3.0);
        library.remove("A");
        assert_eq!(names(&library), ["b"]);
    }

    #[test]
    fn imports_what_is_new() {
        let mut library = Library::default();
        library.set(preset("Mine", 3.0));
        let rock = builtin().find(|p| p.name == "Rock").unwrap();
        // As they come back from a file.
        let rock = read_eqf(&write_eqf(&rock)).unwrap().remove(0);
        let mine = read_eqf(&write_eqf(&preset("Mine", 3.0)))
            .unwrap()
            .remove(0);
        let new = vec![rock, mine, preset("Mine", 5.0), preset(" ", 1.0)];
        assert_eq!(library.import(new.clone()), 2);
        assert_eq!(library.import(new), 0);
        assert_eq!(names(&library), ["Mine", "Mine (2)", "Preset"]);
        assert_eq!(library.presets()[0].bands[0], 3.0);
    }

    #[test]
    fn presets_of_files_are_apart() {
        let mut library = Library::default();
        library.set(preset("song.mp3", 1.0));
        assert_eq!(library.for_file("song.mp3"), None);
        library.set_for_file(preset("song.mp3", 2.0));
        library.set_for_file(preset("song.mp3", 3.0));
        assert_eq!(library.for_file("song.mp3").unwrap().bands[0], 3.0);
        library.remove_for_file("song.mp3");
        assert_eq!(library.for_file("song.mp3"), None);
        assert_eq!(names(&library), ["song.mp3"]);
    }

    #[test]
    fn library_files() {
        let folder = std::env::temp_dir().join(format!("power-llama-eq-{}", std::process::id()));
        let path = folder.join("presets.toml");
        assert_eq!(Library::load(&path).unwrap(), Library::default());
        let mut library = Library::default();
        library.set(preset("Mine", 3.3));
        library.set_for_file(preset("song.mp3", 1.0));
        library.default = Some(preset("", 2.0));
        library.save(&path).unwrap();
        assert_eq!(Library::load(&path).unwrap(), library);
        fs::write(&path, "[[presets]]\nname = \"Loud\"\npreamp = 900.0\n").unwrap();
        assert_eq!(Library::load(&path).unwrap().presets()[0].preamp, MAX_GAIN);
        fs::write(&path, "nonsense").unwrap();
        assert!(Library::load(&path).is_err());
        assert_eq!(fs::read(folder.join("presets.bak")).unwrap(), b"nonsense");
        fs::remove_dir_all(&folder).unwrap();
    }
}
