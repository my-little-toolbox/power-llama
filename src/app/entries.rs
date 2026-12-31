//! What goes in the playlist, and what was read in its files.

use std::path::{Path, PathBuf};

use super::{App, command};
use crate::audio::song;
use crate::audio::stream::{self, is_address};
use crate::playlist::formats::Item;
use crate::playlist::metadata::Metadata;
use crate::playlist::{Playlist, html};
use crate::render::duration_text;
use crate::render::main_window::Playback;

/// See `App::lists`.
const MOST_LISTS: usize = 5;

impl App {
    /// Replaces the playlist and plays it, unless there is nothing to play.
    pub(super) fn open(&mut self, paths: &[PathBuf]) {
        let paths = existing(paths);
        let count = self.edit_playlist(|list| {
            let count = paths.map(|path| list.add(path)).sum();
            list.keep_last(count);
            count
        });
        if count > 0 {
            self.scroll = 0;
            let first = self.playlist.entries()[0].id;
            self.play(first);
        } else {
            self.show(self.i18n.text("display-cannot-read"));
        }
    }

    pub(super) fn add(&mut self, paths: &[PathBuf]) -> usize {
        self.add_at(paths, None)
    }

    /// `at`: line of the first new entry, or else they go to the end.
    pub(super) fn add_at(&mut self, paths: &[PathBuf], at: Option<usize>) -> usize {
        let paths = existing(paths);
        self.edit_playlist(|list| {
            let end = list.entries().len();
            let count = paths.map(|path| list.add(path)).sum();
            let first = at.map_or(end, |at| at.min(end));
            list.move_last(count, first);
            count
        })
    }

    /// The same, with something that has a name.
    pub(super) fn open_item(&mut self, item: Item, plays: bool) {
        self.open_items(vec![item], plays);
    }

    pub(super) fn open_items(&mut self, items: Vec<Item>, plays: bool) {
        if items.is_empty() {
            return;
        }
        let first = self.edit_playlist(|list| {
            if plays {
                list.clear();
            }
            let ids = items.into_iter().map(|item| list.add_item(item));
            ids.collect::<Vec<_>>()[0]
        });
        if plays {
            self.scroll = 0;
            self.play(first);
        }
    }

    /// Plays the playlist that the address of the current entry leads to, in its place.
    pub(super) fn expand(&mut self, id: u64, items: Vec<Item>) {
        self.lists += 1;
        // They may lead to each other for ever.
        if self.lists > MOST_LISTS {
            self.lists = 0;
            return self.failed(stream::EMPTY);
        }
        let paused = self.playback == Playback::Paused;
        let first = self.edit_playlist(|list| list.replace(id, items));
        if let Some(first) = first {
            self.play(first);
            if paused {
                self.pause(true);
            }
        }
    }

    /// A change that can be undone.
    pub(super) fn edit_playlist<T>(&mut self, edit: impl FnOnce(&mut Playlist) -> T) -> T {
        let result = self.playlist.edit(edit);
        self.playlist_edited();
        result
    }

    /// It will be saved, and its new files read.
    fn playlist_edited(&mut self) {
        self.playlist_changed = true;
        self.reader.read_later(self.playlist.unknown());
    }

    pub(super) fn undo(&mut self) {
        let Some(back) = self.playlist.undo() else {
            self.show(self.i18n.text("display-no-undo"));
            return;
        };
        self.playlist_edited();
        if let Some(first) = back.first() {
            self.reveal(*first);
        }
    }

    /// What was read in the files.
    pub(super) fn poll_reader(&mut self) {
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
    }

    /// Then shows it in the browser.
    pub(super) fn save_html(&mut self, path: &Path) {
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
}

fn existing(paths: &[PathBuf]) -> impl Iterator<Item = &PathBuf> {
    let paths = paths.iter();
    paths.filter(|path| is_address(path) || song::file(path).exists())
}
