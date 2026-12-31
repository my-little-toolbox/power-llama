---
name: platforms
description: How to write what differs between Linux (X11, Wayland), Windows and macOS in Power Llama - windows on the desktop, media keys, notification area, global shortcuts, file types, single instance - and how to check it without these systems. Use for work in src/media, src/tray, src/shortcuts, src/desktop, src/instance.rs, src/app/shape.rs, screens.rs or snap.rs, or for a bug seen on a single system.
---

# The three systems

Every feature exists on Linux, Windows and macOS, or the README says where it does not and why.

## Shape of a module

`mod.rs` has the types, the logic and its tests, common to all. One file for each system only speaks to it:
`linux.rs` (or `mpris.rs`, `portal.rs`), `windows.rs`, and `system.rs` where a crate does Windows and macOS.

- `#[cfg(target_os = "linux")]`, `#[cfg(windows)]`, `#[cfg(target_os = "macos")]`, always with an answer for
  the others, if only a function that does nothing.
- Code that only one system runs, but that any can compile, is tested everywhere:
  `#[cfg(any(target_os = "macos", all(test, unix)))]` in `src/update/install.rs` is an example.
- Dependencies in the `[target...]` of `Cargo.toml` that needs them.
- On Linux, D-Bus goes through the `zbus` that is already there, and libraries of the desktop are loaded only
  if they exist. No GTK.
- The desktop may refuse, or stop halfway: no notification area, no portal, a panel that quits. The player
  goes on, and never hides where nothing could bring it back.

## What to remember

- **Wayland**: a program cannot place its windows, know where they are, nor leave the taskbar.
  `Config::system_places` tells it. The three parts are then in one window. Global shortcuts go through the
  portal.
- **X11**: window managers differ. A window that opens is not yet where one asked, nor in front: ask again,
  with a limit of time, as `menu.rs` does.
- **macOS**: an application downloaded and not moved runs from a copy that cannot be written. The Dock keeps a
  picture of minimized windows: hide them instead.
  Files and links come as Apple events, never on the command line: `src/desktop/macos.rs`. Only an application in a
  bundle gets them, not `cargo run`.
- **Windows**: no console, so nothing to read on the output. A running `.exe` cannot be overwritten.

## Checking without the system

This computer only builds for its own system. For the others:

- `gh workflow run ci.yml --ref BRANCH` builds, runs clippy and the tests on all the machines, which pull
  requests do not: wait for it before saying that something compiles;
- to see something, a workflow on a throwaway branch can start the program on `windows-latest` or
  `macos-latest`, and send screenshots as artifacts. Pushing it needs the agreement of the owner; delete the
  branch after. It can take the packages of a run of the CI, with `gh run download`, rather than build them. Windows
  needs the `opengl32.dll` of Mesa beside the program there;
- on Linux, `try-app` has X11 and a D-Bus of its own; a fake portal or panel can be started there.

Say in the pull request what was tried, and under **Not checked** what was not: a real Wayland desktop,
macOS... Never write that a system works because it compiles.
