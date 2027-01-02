# AGENTS.md - Power Llama

An audio player in Rust + egui (eframe) that loads classic Winamp skins (`.wsz`) and draws them to
the pixel. It is an independent project, unrelated to Winamp. `README.md` describes the features,
GitHub milestones what is left to do.

## Expectations

- Answer the owner **in French**. Code, comments, documentation, commits and issues are **in
  English**. The interface is in English and translated, French first.
- The main window, the equalizer and the playlist are faithful to classic skins: when in doubt, draw
  them as their authors saw them. The other windows are ours: they only take the colors of the skin,
  and may look more modern.
- Name Winamp only to say which skins are supported, or that the project is not affiliated with it: in
  the code, the interface, the documentation, commits, issues and releases.
- Linux, Windows and macOS: no code for a single system without its counterpart, or a `cfg`.
- Never include someone else's skin, or a file of another player: not even in tests.
- `cargo run` works at once. `Cargo.lock` is versioned.
- One issue, one branch, one pull request to `develop`, even for a small bug. The owner merges.
- Nothing that costs money (certificates, services), and no secret that the owner would have to keep.
- Say what was checked and what was not, above all on the systems that could not be tried.

## Skills

How to do each kind of work is in `.claude/skills/<name>/SKILL.md`. Read the one of the subject before
starting, and correct it in the same pull request when it is wrong.

| Skill | For |
| --- | --- |
| `contribute` | the path of a change: issue, branch, checks, commit, pull request |
| `ui` | our windows, preferences, menu, keys, commands, full screen visualizations |
| `skin-rendering` | skins, and the three windows drawn from them |
| `backend` | sound, formats, streams, radios, playlists, settings |
| `platforms` | what differs between Linux, Windows and macOS |
| `translations` | texts of the interface, languages |
| `try-app` | run the program on a hidden screen, and take pictures |
| `documentation` | README, `docs/`, comments, this file, skills |
| `versioning` | version number, `CHANGELOG.md`, milestones |
| `packaging` | AppImage, `.exe`, `.zip`, licenses, CI |
| `release` | publish a version |
| `upgrade` | crates, Rust, GitHub Actions, the AppImage runtime |
| `updater` | how installed players update themselves |

## Code

| Folder | Content |
| --- | --- |
| `src/skin/` | reads `.wsz` files; `sprites.rs` has the place of each element in the bitmaps; `builtin.rs` draws the default skin |
| `src/render/` | draws each window in a `Canvas`, pixel by pixel; `layout.rs` has the places on the screen and finds what is under the pointer |
| `src/theme/` | themes of the modern view, `.poncho` files ([format](docs/themes.md)): `dark.toml` is that of the program, and has every setting; `package.rs` reads and writes them and finds their mistakes, `colors.rs` computes the colors that are not given, `watch.rs` follows the changes of a folder; no egui |
| `src/visuals/` | full screen visualizations, whose effects are plugins: `effects.rs` reads them, `sound.rs` measures the sound and its beats, `renderer.rs` draws with OpenGL, and `shaders/` has what all the effects share; no egui there either |
| `src/audio/` | a thread that plays (`mod.rs`); `replay.rs` reads files and decodes in a thread for each sound; `ogg.rs` reads Opus, `decoders.rs` the formats of plugins, with the sound banks of `bank.rs`, the songs of a same file of `song.rs` and their durations of `lengths.rs`, rodio the other formats; `output.rs` opens the outputs and replaces those that stop; `gain.rs` applies ReplayGain to each file; `queue.rs` joins files without a gap, once `trim.rs` removed the silence of encoders; `effects.rs` applies those of plugins; `stream/` plays Internet addresses, each one from a thread that waits for the network and decodes; equalizer, volume and samples for the visualizer in `chain.rs`, in the audio thread: never wait there |
| `src/playlist/` | list, playlist files, metadata; `order.rs` says what plays next, `selection.rs`, `arrange.rs` and `undo.rs` change the list; `tags.rs` writes tags, `cover.rs` reads the covers, `search.rs` finds entries |
| `src/sources.rs` | what plugins find on the Internet, such as radios: they say what to ask, it asks, only the servers that they name, in threads of its own; `src/app/source.rs` is their window |
| `src/pictures.rs` | the picture of the splash screen: a plugin chooses it, from the date and the place that it is given |
| `src/app/` | state, `Command`s, mouse and keys, menus, dialogs: the only part that knows egui; `playing.rs` follows what plays, `entries.rs` fills the playlist, `messages.rs` writes in the place of the title, and `saving.rs` keeps the settings; `modern/` draws the modern view, a single window of our own, with what `dress.rs` makes of a theme; `themes.rs` shows themes, and makes others; `choice.rs` asks at the first launch which view to show; `surface.rs` has the windows of the three parts, separate or attached; `snap.rs` moves them, `screens.rs` keeps them on the screens, and `dock.rs` keeps together those that touch; `shape.rs` tells the system which parts of the window receive clicks |
| `src/translations.rs` | downloads the languages of [power-llama/i18n](https://github.com/power-llama/i18n), and checks them |
| `src/plugins/` | what is added on demand from [power-llama/plugins](https://github.com/power-llama/plugins): `package.rs` reads a plugin, `catalog.rs` the list of those that exist, `machine.rs` runs their code (WebAssembly); `src/app/plugin_page.rs` is their page in the preferences, `src/app/sound_effects.rs` that of the effects applied to the sound, and `src/app/offer.rs` offers the one that a file needs |
| `src/link.rs` | reads the `power-llama://` links of websites, says which are ours, and downloads what they give; `src/app/install.rs` asks before the others |
| `src/instance.rs` | keeps a single player: the others give it their command line |
| `src/media/` | shows what plays to the desktop, and receives its media keys: `mpris.rs` on Linux, `system.rs` elsewhere |
| `src/tray/` | the icon in the notification area: `linux.rs` on D-Bus, `system.rs` elsewhere |
| `src/shortcuts/` | global shortcuts: `keys.rs` reads and writes keys, `direct.rs` asks X11, Windows or macOS for them, `portal.rs` a Wayland desktop |
| `src/desktop/` | tells the desktop which files the program opens: `linux.rs` adds the AppImage to the applications menu, with its icon and its types; `windows.rs` writes in the registry; `macos.rs` receives what the system opens, that `Info.plist` declares |
| `src/update/` | looks for a release, checks it and installs it |

- `skin/` and `render/` do not depend on egui: they are tested without a screen.
- Everything that buttons, menus and keys do goes through `Command` (`src/app/command.rs`).
- `src/lib.rs` only makes public what `main.rs`, `tests/` and `examples/` use: the compiler then finds what nothing uses
  in the rest. Keep new modules `pub(crate)`.
- The pixels of a skin are always whole pixels of the screen (`Scale`, `src/app/view.rs`).

## Translations

The English texts are in `locales/en/main.ftl`
([Fluent](https://projectfluent.org)). They are the source: all the translations, French too, are in
[power-llama/i18n](https://github.com/power-llama/i18n), which checks its files against them. The program downloads
them (`src/translations.rs`). Users can also add languages in their data folder (`de.ftl`).
Texts drawn on skins are not translated.

## Checks

```bash
cargo fmt --check && cargo clippy --all-targets -- -D warnings && cargo test
```

On GitHub, pull requests are only checked on Linux x86_64. ARM, Windows and macOS wait for the merge into
`develop` or `master`: for code of these systems, run `gh workflow run ci.yml --ref BRANCH` before.

To see the interface without disturbing the desktop: `.claude/skills/try-app/try.sh`.

## Versions

`X.Y.Z` (Semantic Versioning), `X.Y.Z-betaN` or `X.Y.Z-rcN`, in `Cargo.toml`. Changes are written in the `[Unreleased]` section
of `CHANGELOG.md`.

`master` holds the published versions and `develop` the next one. Both only change through pull
requests; work goes to `develop`. The skill `release` has the steps to publish.

A tag `vX.Y.Z` publishes the packages, and the running programs install them by themselves. They look for
`power-llama-X.Y.Z-linux-<arch>.AppImage`, `-windows-<arch>.exe` or `-macos-<arch>.zip` in the latest
release: never rename the packages without changing `package_name` (`src/update/install.rs`).
