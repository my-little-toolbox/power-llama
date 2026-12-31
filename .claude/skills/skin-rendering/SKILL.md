---
name: skin-rendering
description: How to work on the skins of Power Llama and on the three windows drawn from them - main window, equalizer, playlist - reading of .wsz files, sprites, places, regions, cursors, default skin. Use for any work in src/skin or src/render, or when a skin looks wrong ("ce skin s'affiche mal", "décalé d'un pixel").
---

# Skins

These three windows must look as the authors of skins saw them, to the pixel. Doubts are settled by what
classic skins expect, never by taste. Our other windows are in the skill `ui`.

## Where things are

| To change | File |
| --- | --- |
| where an element lies in the bitmaps | `src/skin/sprites.rs` |
| where it goes in the window, and what is under the pointer | `src/render/layout.rs` (`main_widget`, `eq_widget`, `PlaylistSize::widget`) |
| how a window is drawn | `src/render/main_window.rs`, `equalizer.rs`, `playlist.rs` |
| the frame and the colors of our windows | `src/render/generic.rs`, `src/skin/generic.rs` |
| `viscolor.txt`, `pledit.txt`, `region.txt` | `src/skin/settings.rs` |
| the default skin | `src/skin/builtin.rs` |

`skin/` and `render/` draw in a `Canvas` and do not know egui. Keep it so: it is what makes them testable. A
window is a function of the skin and of a view (`MainView`, `EqualizerView`, `PlaylistView`): new state goes
in the view.

## Skins are often damaged

They come from strangers, and many are incomplete or wrong. Never panic, never trust a size:

- names in any case, files in a folder of the archive, bitmaps of any depth, smaller or larger than expected;
- a file that is missing comes from the default skin; `Skin::own` tells which ones the skin really has;
- `Canvas` clips what goes out of it. The archive has limits against files that would fill the memory: keep
  them (`archive.rs`, `bitmap.rs`).

## Pixels

A pixel of a skin is always a whole number of pixels of the screen (`Scale`, `src/app/view.rs`), and textures
use `NEAREST`. Check the double size, and the windowshade mode, which has its own places.

## Rules

- Never add someone else's skin, not even for a test, nor copy its drawings into the default one. `.gitignore`
  refuses `.wsz` files: do not go around it.
- The texts of the bitmaps are not translated.
- The font of a skin draws every character that it has, or its closest neighbor. For the others only,
  `text::missing` gives their places, two cells for Chinese, Japanese and Korean, and `App::paint_glyphs` draws
  them with a font of the system.
- The default skin must have every sheet: `cargo run --example export_skin -- target/my-skin` writes them, to
  look at.

## Tests

`tests/skins.rs` builds its skins in memory, with bitmaps of a single color: do the same, then check pixels of
the `Canvas`. A bug with a real skin becomes a test with the smallest skin that has the same defect. Then look
at it with the skill `try-app`, giving the skin as an argument.
