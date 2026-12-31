---
name: backend
description: How to work on what is behind the interface of Power Llama - audio engine, decoders and file formats, equalizer, ReplayGain, Internet streams, radios, playlists, tags, bookmarks, settings files. Use for any work in src/audio, src/playlist, src/radios.rs or src/config.rs, such as "add a format", "le son coupe", "a file does not play".
---

# Behind the interface

None of these modules knows egui. They tell the interface that something is new with a `wake` closure, and it
comes to read it.

## Threads

| Thread | May wait? |
| --- | --- |
| the interface | no: a file on a slow disk would freeze the windows |
| the sound card (`Chain`, and every `Source` it reads) | **never**: no file, no network, no lock that someone may hold for long, as little memory taken as possible |
| `audio` (`Worker`, `src/audio/mod.rs`) | a little: it opens and seeks |
| one for each stream, reading of tags, radios | yes, with a limit of time |

- `Engine` sends commands and receives events. Each event has the number of its session: those of a file that
  is no longer playing are ignored. Keep this for any new event.
- Values that the sound reads at each moment are atomics in `chain::Shared`.
- What takes long while the sound plays (seeking in a module) goes to another thread, and gives silence
  meanwhile: `Seeking`, in `replay.rs`.

## Files come from anywhere

A damaged file must not stop the program: errors, not `unwrap`, and `replay::guard` around the decoders that
panic. Never take memory from a size written in a file without a limit. A file that fails is skipped, and the
title says why.

## A new format

1. The decoder: rodio when it has it; notes to compute, a `Performer` (`replay.rs`); otherwise a `Source`. In
   Rust, with a license that suits MIT, and nothing to install (skill `upgrade`).
2. `open`, in `src/audio/mod.rs`, and `EXTENSIONS`: the file dialogs and Windows read this list.
3. Its type in `packaging/linux/power-llama.desktop`, which does not read it.
4. Its duration and tags: `src/playlist/metadata.rs`, `tags.rs`.
5. A gap at its start or its end: `trim.rs`. ReplayGain: `gain.rs`.
6. A fixture of a second in `tests/fixtures`: `sine.*`, made by ffmpeg, or a tune composed for the test. Never
   someone's music. `decodes_every_format` counts them.
7. `[profile.dev.package...]` with `opt-level = 3` in `Cargo.toml`, or it stutters with `cargo run`.

Read #180 first: the formats that few people use are to become plugins.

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
