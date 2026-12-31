//! The audio files of a folder.

use std::fs;
use std::path::{Path, PathBuf};

use crate::audio::is_audio;

/// Folders inside each other.
const DEEPEST: usize = 16;

/// Audio files of a folder and of those inside, in order.
pub(super) fn files_in(folder: &Path) -> Vec<PathBuf> {
    /// `inside`: the real places of `folder` and of those that led to it. A link to one of them would loop.
    fn visit(folder: &Path, inside: &mut Vec<PathBuf>, files: &mut Vec<PathBuf>) {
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
                let real = fs::canonicalize(&path).unwrap_or_else(|_| path.clone());
                let loops = inside.iter().any(|place| place.starts_with(&real));
                if !loops && inside.len() <= DEEPEST {
                    inside.push(real);
                    visit(&path, inside, files);
                    inside.pop();
                }
            } else if is_audio(&path) {
                files.push(path);
            }
        }
    }
    let mut files = Vec::new();
    let real = fs::canonicalize(folder).unwrap_or_else(|_| folder.to_owned());
    visit(folder, &mut vec![real], &mut files);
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
        // Links that loop, by themselves or together.
        #[cfg(unix)]
        {
            fs::create_dir_all(folder.join("d")).unwrap();
            for (to, from) in [
                ("..", "b/up"),
                (".", "b/inside/same"),
                ("../d", "b/over"),
                ("../b", "d/back"),
            ] {
                std::os::unix::fs::symlink(to, folder.join(from)).unwrap();
            }
            let expected = [
                "a.ogg",
                "b/2.flac",
                "b/inside/1.wav",
                "c.mp3",
                "d/back/2.flac",
                "d/back/inside/1.wav",
            ];
            assert_eq!(files_in(&folder), expected.map(|file| folder.join(file)));
        }
        fs::remove_dir_all(&folder).unwrap();
        assert_eq!(files_in(&folder), Vec::<PathBuf>::new());
    }
}
