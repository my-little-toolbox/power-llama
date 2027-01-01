---
name: backend
description: How to work on what is behind the interface of Power Llama - audio engine, decoders and file formats, equalizer, ReplayGain, Internet streams, sources such as radios, playlists, tags, bookmarks, settings files. Use for any work in src/audio, src/playlist, src/sources.rs or src/config.rs, such as "add a format", "le son coupe", "a file does not play".
---

# Behind the interface

None of these modules knows egui. They tell the interface that something is new with a `wake` closure, and it
comes to read it.

## Threads

| Thread | May wait? |
| --- | --- |
| the interface | no: a file on a slow disk would freeze the windows |
| the sound card (`Chain`, and every `Source` it reads) | **never**: no file, no network, no lock that someone may hold for long, as little memory taken as possible |
| `audio` (`Worker`, `src/audio/mod.rs`) | a little: it opens the outputs and seeks, but files open in threads of their own (`open_apart`) |
| one for each stream, reading of tags, sources | yes, with a limit of time |

- `Engine` sends commands and receives events. Each event has the number of its session: those of a file that
  is no longer playing are ignored. Keep this for any new event.
- Values that the sound reads at each moment are atomics in `chain::Shared`.
- What reads a file, what takes long while the sound plays, and all that the code of a plugin does, except effects, goes to
  another thread, which gives silence when it is late: `Replay`, in `replay.rs`. It has two seconds of files in advance.
- What is slow to free is not freed in the thread of the sound card either: `Effects::leave` keeps the effects until the
  sound that used them is gone.

## Files come from anywhere

A damaged file must not stop the program: errors, not `unwrap`, and `replay::guard` around the decoders that
panic. Never take memory from a size written in a file without a limit. A file that fails is skipped, and the
title says why.

## A new format

First: do most people need it? Otherwise it is a plugin, in
[power-llama/plugins](https://github.com/power-llama/plugins), whose README has the interface: nothing changes here. To try it,
see the skill `updater`. In the program:

1. The decoder: rodio when it has it; otherwise a `Source`. In Rust, with a license that suits MIT, and nothing to
   install (skill `upgrade`).
2. `open`, in `src/audio/mod.rs`, and `EXTENSIONS`: the file dialogs and Windows read this list.
3. Its type in `packaging/linux/power-llama.desktop`, which does not read it.
4. Its duration and tags: `src/playlist/metadata.rs`, `tags.rs`.
5. A gap at its start or its end: `trim.rs`. ReplayGain: `gain.rs`.
6. A fixture of a second in `tests/fixtures`: `sine.*`, made by ffmpeg. Never
   someone's music. `decodes_every_format` counts them.
7. `[profile.dev.package...]` with `opt-level = 3` in `Cargo.toml`, or it stutters with `cargo run`.

## The code of plugins

`plugins::machine` runs it, and `decoders.rs` calls it. Whatever it does, the player goes on: each call has a limit of time,
and after an error the plugin is not called again. What it answers is not trusted: places in its memory, sizes, rates and
samples are checked. A function that plugins did not have before needs a new `INTERFACE` (`src/plugins/package.rs`), and a
word in the README there.

`effects.rs` calls those that change the sound: the only code of plugins that runs in the audio thread. The thread of the
engine starts them, with a first block of silence, and swaps them under a lock that the audio thread only tries. There, each
block is timed: an effect that takes more than half of the time of the sound for a second is turned off, and one that never ends
is stopped after 0.1 to 0.2 seconds, which is heard. In December 2026, a reverb and a compressor took 1.7 % of the time in
stereo, 0.5 ms at worst for a block of 5.8 ms, on a computer with 14 cores: not measured on a slow one. LV2 and CLAP were
left out: their plugins are native programs, one for each system, which could reach everything.

`src/pictures.rs` calls those of the splash screen, which waits for them: half a second at most. They have no clock: the program
gives them the date, the locale and the time zone, and they choose. The days of holidays are in the plugin, never here.

`sources.rs` calls those that find things on the Internet. They never reach it: each answer is what to ask next, or a list. The
program refuses any server that the description does not name, and follows no redirection. `docs/sources.md` says how accounts
would fit in, for online storage.

A file with several songs is an entry for each one, once it was read: `tune.sid#3` (`src/audio/song.rs`). The path of an
entry is thus not always that of a file: `song::file` gives it before any access to the disk.

## Network

- Nothing is sent without the user asking for it, or the README saying it. Never anything about them: the
  `User-Agent` only names the program.
- `https`, except for the addresses that users give. Limits for the connection, the answer and the size.
- Tests never use the Internet: they listen on `127.0.0.1:0`, as `src/audio/stream/tests.rs` does.
- Passwords in addresses are never shown: `without_password`.

## What is kept

`Folders` (`src/config.rs`) has the paths, and `write_atomically` writes: a crash never leaves half a file.
What an older version wrote must still be read. Tests write in a folder of their own in `temp_dir`, named
after the process.

## Checks

`cargo test audio::`, `playlist::` or `config::` for a quick answer, then the skill `contribute`. What one
hears is not tested: say so when you could not listen.
