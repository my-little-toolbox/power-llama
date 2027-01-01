---
name: ui
description: How to add or change the interface of Power Llama that is ours - windows, dialogs, preferences, menu, keys, mouse, commands, full screen visualizations. Use for any work in src/app or src/visuals, such as "add a setting", "a new window", "a shortcut", "un bouton", "une option dans le menu". For the main window, the equalizer and the playlist drawn from a skin, use skin-rendering.
---

# Interface

## Everything is a `Command`

Buttons, menus and keys never act by themselves: they give a `Command`, and `App::execute`
(`src/app/command.rs`) does it. For a new action:

1. a variant of `Command`, with a comment when its name does not say everything;
2. its arm in `execute`; beyond a few lines, a method of `App` in the file of the feature;
3. what gives it: the menu (`menu.rs`), a key (`input.rs`), a page of `preferences.rs`, a window;
4. its texts, in English, then in the translations (skill `translations`);
5. the table of keys of `README.md`, if it has one, and `CHANGELOG.md`.

What the outside asks (command line, media keys, icon, global shortcuts) is an `Action` (`src/instance.rs`) or
an `Order` (`src/media/mod.rs`), which `src/app/remote.rs` carries out.

`App::edit_playlist` (`src/app/entries.rs`) makes the changes of the playlist: they can be undone, are saved, and their new
files are read.

## A setting

- A field of `Config` (`src/config.rs`), with its default value. An older `config.toml` must still load:
  `#[serde(default)]` fills what is missing, but one value that cannot be read loses the whole file. Never
  change the type or the names of the values of an existing field without reading the old ones too.
- `Config::checked` limits what someone may have written by hand.
- What needs more than the field changing is applied in `execute`, and at startup in `App::new`.
- It goes in the preferences. The menu only has what changes often: it was too long once already.

## A window

`bookmarks.rs` is a good model. The state is an `Option` in `App`; `open_...` fills it, `show_...` draws it
and is called by `show_dialogs` (`dialogs.rs`). While it draws, a window collects commands, and executes them
after.

- `window::show` gives the frame, the colors of the skin and `Escape`. `Look` has the buttons, choices and
  lists: use them rather than the widgets of egui, or add one there. Beside them, `list_keys` moves in a list from
  the keyboard, `cell` aligns names, and `Raise` brings in front a window that nobody asked for.
- Colors only come from the skin (`Look::colors`). Try a light skin and a dark one.
- Everything works from the keyboard: arrows, `Enter`, `Escape`, and the field ready to type in.
- `Ctrl+V` is a shortcut of the player: a field for a text needs `dialogs::Paste` or `only_field`.
- Texts have another length in each language: never a width that only fits some. `window::show` widens the window when a
  line of buttons or texts is too long, and `show_whole` also makes it higher, when no list fills it. A `ui.new_child`
  counts for nothing by itself: give its edge to `expand_to_include_x`. Columns take the width of `window::widest`.

## Drawing never waits

`show_...` runs for each picture. Files, network and lists of the system go in a thread, which calls
`request_repaint` when it has something. Nothing repaints without a reason: a player that is stopped uses no
processor. Use `request_repaint_after` for what moves.

## Keys

`input.rs` has them all, by modifier. The same key may do something else when the playlist is active
(`self.active`). Look for the key there and in the README before choosing one. Global shortcuts are the list
`DEEDS`, in `src/shortcuts/mod.rs`.

## Full screen visualizations

The effects are plugins, in [power-llama/plugins](https://github.com/power-llama/plugins): its README says how to write
one. `shaders/common.glsl` is what they can use: a promise to those already published, to which things are only added,
with a new `INTERFACE` (`src/plugins/package.rs`). OpenGL 3.1 is the oldest version that must work. No egui in
`src/visuals`.

To see the window, give the package to `try.sh start`, once: it is installed. Without any effect,
the menu, the keys and the preferences must not show that it exists.

## Before saying that it is done

Look at it with the skill `try-app`: tests do not see the windows.
