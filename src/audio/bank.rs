//! Sound banks, that the user or the system has: plugins play notes with their instruments.

use std::fs;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, PoisonError};

/// The error when the system has none: the interface tells what to do.
pub const NONE: &str = "no sound bank";

/// Larger ones are not read, in bytes.
const LARGEST: u64 = 512 << 20;

/// The file chosen by the user. `None`: that of the system.
static CHOSEN: Mutex<Option<PathBuf>> = Mutex::new(None);

pub fn choose(path: Option<PathBuf>) {
    *CHOSEN.lock().unwrap_or_else(PoisonError::into_inner) = path;
}

/// Those to try, from the best one, and whether the user chose it.
pub fn candidates() -> (Vec<PathBuf>, bool) {
    let chosen = CHOSEN.lock().unwrap_or_else(PoisonError::into_inner);
    match &*chosen {
        Some(chosen) => (vec![chosen.clone()], true),
        None => (of_the_system(), false),
    }
}

pub fn read(path: &Path) -> Result<Vec<u8>, String> {
    let size = path.metadata().map_err(|error| error.to_string())?.len();
    if size > LARGEST {
        return Err("the sound bank is too large".to_owned());
    }
    fs::read(path).map_err(|error| error.to_string())
}

/// Where systems and their packages put sound banks.
fn folders() -> Vec<PathBuf> {
    let home = directories::BaseDirs::new();
    let home = |folder: &str| home.as_ref().map(|dirs| dirs.home_dir().join(folder));
    if cfg!(windows) {
        let data = std::env::var_os("ProgramData").map(PathBuf::from);
        data.map(|data| data.join("soundfonts"))
            .into_iter()
            .chain([PathBuf::from(r"C:\soundfonts")])
            .collect()
    } else if cfg!(target_os = "macos") {
        home("Library/Audio/Sounds/Banks")
            .into_iter()
            .chain(
                [
                    "/Library/Audio/Sounds/Banks",
                    "/opt/homebrew/share/soundfonts",
                    "/usr/local/share/soundfonts",
                ]
                .map(PathBuf::from),
            )
            .collect()
    } else {
        let shared = ["/usr/local/share", "/usr/share"].map(PathBuf::from);
        home(".local/share")
            .into_iter()
            .chain(shared)
            .flat_map(|share| ["soundfonts", "sounds/sf2", "sounds/sf3"].map(|f| share.join(f)))
            .collect()
    }
}

/// From the best one.
fn of_the_system() -> Vec<PathBuf> {
    let mut banks: Vec<PathBuf> = folders()
        .iter()
        .filter_map(|folder| fs::read_dir(folder).ok())
        .flat_map(|files| files.flatten().map(|file| file.path()))
        .filter(|path| {
            let extension = path.extension().and_then(|e| e.to_str()).unwrap_or("");
            // The sounds of .sf3 files are compressed, but not always: distributions use links.
            ["sf2", "sf3"].contains(&extension.to_lowercase().as_str())
        })
        .collect();
    banks.sort_by_key(|path| {
        let name = path.file_name().unwrap_or_default().to_ascii_lowercase();
        (!name.to_string_lossy().starts_with("default"), name)
    });
    banks
}
