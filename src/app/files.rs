//! The file dialogs of the system, which must not block the interface.

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::mpsc::{Receiver, Sender, channel};

use rfd::{AsyncFileDialog, FileHandle};

use super::App;
use crate::audio::{EXTENSIONS, decoders};
use crate::i18n::I18n;
use crate::playlist::formats;
use crate::theme::package;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Request {
    OpenFiles,
    OpenFolder,
    AddFiles,
    AddFolder,
    LoadPlaylist,
    SavePlaylist,
    /// As a web page.
    SaveHtml,
    LoadSkin,
    LoadTheme,
    /// To make a theme from it.
    ThemePicture,
    ExportTheme,
    LoadBank,
    LoadSongList,
    LoadPreset,
    SavePreset,
}

#[derive(Debug)]
pub enum Choice {
    Open(Vec<PathBuf>),
    Add(Vec<PathBuf>),
    SavePlaylist(PathBuf),
    SaveHtml(PathBuf),
    Skin(PathBuf),
    Theme(PathBuf),
    ThemePicture(PathBuf),
    ExportTheme(PathBuf),
    Bank(PathBuf),
    SongList(PathBuf),
    LoadPreset(PathBuf),
    SavePreset(PathBuf),
}

pub struct Dialogs {
    sender: Sender<Choice>,
    receiver: Receiver<Choice>,
    wake: Arc<dyn Fn() + Send + Sync>,
}

impl Dialogs {
    pub fn new(wake: impl Fn() + Send + Sync + 'static) -> Self {
        let (sender, receiver) = channel();
        Self {
            sender,
            receiver,
            wake: Arc::new(wake),
        }
    }

    pub fn next(&self) -> Option<Choice> {
        self.receiver.try_recv().ok()
    }

    /// `theme`: the name of the file where one is exported.
    pub fn ask(&self, request: Request, i18n: &I18n, folder: Option<&Path>, theme: &str) {
        let playlists = formats::EXTENSIONS;
        let audio = || {
            // Also those that a plugin could play: the program offers it then.
            let others = decoders::extensions();
            let mut extensions = [&EXTENSIONS[..], &playlists[..]].concat();
            extensions.extend(others.iter().map(String::as_str));
            AsyncFileDialog::new().add_filter(i18n.text("dialog-audio"), &extensions)
        };
        let of = |key: &str, extensions: &[&str]| {
            AsyncFileDialog::new().add_filter(i18n.text(key), extensions)
        };
        let dialog = match request {
            Request::OpenFiles | Request::AddFiles => audio(),
            Request::OpenFolder | Request::AddFolder => AsyncFileDialog::new(),
            Request::LoadPlaylist => of("dialog-playlists", &playlists),
            Request::SavePlaylist => {
                of("dialog-playlists", &playlists).set_file_name("playlist.m3u8")
            }
            Request::SaveHtml => of("dialog-html", &["html"]).set_file_name("playlist.html"),
            Request::LoadSkin => of("dialog-skins", &["wsz", "zip"]),
            Request::LoadTheme => {
                let known = [&[package::EXTENSION], &package::PICTURES[..]].concat();
                of("dialog-themes", &known)
            }
            Request::ThemePicture => of("dialog-pictures", &package::PICTURES),
            Request::ExportTheme => of("dialog-themes", &[package::EXTENSION]).set_file_name(theme),
            Request::LoadBank => of("dialog-banks", &["sf2"]),
            Request::LoadSongList => of("dialog-song-list", &["md5"]),
            Request::LoadPreset => of("dialog-presets", &["eqf", "q1"]),
            Request::SavePreset => of("dialog-presets", &["eqf"]).set_file_name("preset.eqf"),
        };
        let dialog = match folder {
            Some(folder) => dialog.set_directory(folder),
            None => dialog,
        };
        // Created here, in the main thread, as macOS demands; waited for elsewhere.
        match request {
            Request::OpenFiles => self.wait(dialog.pick_files(), |f| Choice::Open(paths(f))),
            Request::AddFiles => self.wait(dialog.pick_files(), |f| Choice::Add(paths(f))),
            Request::OpenFolder => self.wait(dialog.pick_folders(), |f| Choice::Open(paths(f))),
            Request::AddFolder => self.wait(dialog.pick_folders(), |f| Choice::Add(paths(f))),
            Request::LoadPlaylist => {
                self.wait(dialog.pick_file(), |f| Choice::Open(paths(vec![f])));
            }
            Request::SavePlaylist => {
                self.wait(dialog.save_file(), |f| Choice::SavePlaylist(f.into()))
            }
            Request::SaveHtml => self.wait(dialog.save_file(), |f| Choice::SaveHtml(f.into())),
            Request::LoadSkin => self.wait(dialog.pick_file(), |f| Choice::Skin(f.into())),
            Request::LoadTheme => self.wait(dialog.pick_file(), |f| Choice::Theme(f.into())),
            Request::ThemePicture => {
                self.wait(dialog.pick_file(), |f| Choice::ThemePicture(f.into()));
            }
            Request::ExportTheme => {
                self.wait(dialog.save_file(), |f| Choice::ExportTheme(f.into()));
            }
            Request::LoadBank => self.wait(dialog.pick_file(), |f| Choice::Bank(f.into())),
            Request::LoadSongList => self.wait(dialog.pick_file(), |f| Choice::SongList(f.into())),
            Request::LoadPreset => self.wait(dialog.pick_file(), |f| Choice::LoadPreset(f.into())),
            Request::SavePreset => self.wait(dialog.save_file(), |f| Choice::SavePreset(f.into())),
        }
    }

    fn wait<T: 'static>(
        &self,
        dialog: impl Future<Output = Option<T>> + Send + 'static,
        choice: impl FnOnce(T) -> Choice + Send + 'static,
    ) {
        let (sender, wake) = (self.sender.clone(), self.wake.clone());
        std::thread::spawn(move || {
            if let Some(chosen) = pollster::block_on(dialog) {
                let _ = sender.send(choice(chosen));
                wake();
            }
        });
    }
}

fn paths(files: Vec<FileHandle>) -> Vec<PathBuf> {
    files.into_iter().map(PathBuf::from).collect()
}

impl App {
    pub(super) fn chosen(&mut self, choice: Choice) {
        let (Choice::Open(paths) | Choice::Add(paths)) = &choice else {
            return match choice {
                Choice::Skin(path) => self.load_skin(&path),
                Choice::Theme(path) => self.set_theme(&self.ctx.clone(), Some(&path)),
                Choice::ThemePicture(path) => self.draft_from(&self.ctx.clone(), &path),
                Choice::ExportTheme(path) => self.export_theme(&path),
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
            _ => self.add(paths),
        }
    }
}
