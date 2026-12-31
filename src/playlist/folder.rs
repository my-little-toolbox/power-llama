//! The audio files of a folder.

use std::fs;
use std::path::{Path, PathBuf};

use crate::audio::is_audio;

/// Audio files of a folder and of those inside, in order.
pub(super) fn files_in(folder: &Path) -> Vec<PathBuf> {
    // Links to folders may loop.
    fn visit(folder: &Path, depth: usize, files: &mut Vec<PathBuf>) {
        let Ok(entries) = fs::read_dir(folder) else {
            return;
        };
        // Asking about each file would be slow on a network. The folder knows, but for links.
        let is_folder = |entry: &fs::DirEntry| match entry.file_type() {
            Ok(kind) if !kind.is_symlink() => kind.is_dir(),
            _ => entry.path().is_dir(),
        };
        let mut paths: Vec<(PathBuf, bool)> = entries
            .flatten()
            .map(|entry| (entry.path(), is_folder(&entry)))
            .collect();
        paths.sort();
        for (path, is_folder) in paths {
            if is_folder {
                if depth < 16 {
                    visit(&path, depth + 1, files);
                }
            } else if is_audio(&path) {
                files.push(path);
            }
        }
    }
    let mut files = Vec::new();
    visit(folder, 0, &mut files);
    files
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_the_songs_of_a_folder_in_order() {
        let folder =
            std::env::temp_dir().join(format!("power-llama-folder-{}", std::process::id()));
        fs::create_dir_all(folder.join("b/inside")).unwrap();
        for file in [
            "c.mp3",
            "a.ogg",
            "b/2.flac",
            "b/inside/1.wav",
            "cover.jpg",
            "b/notes.txt",
        ] {
            fs::write(folder.join(file), "").unwrap();
        }
        let found = files_in(&folder);
        let expected = ["a.ogg", "b/2.flac", "b/inside/1.wav", "c.mp3"];
        assert_eq!(found, expected.map(|file| folder.join(file)));
        fs::remove_dir_all(&folder).unwrap();
        assert_eq!(files_in(&folder), Vec::<PathBuf>::new());
    }
}
