# Themes of the modern view

A theme changes how the modern view looks: its colors, backgrounds, pictures and fonts. It can be a single picture, or say
everything. It never changes where things are, and has no script. The classic windows have [skins](../README.md#skins) instead.

The program has one theme, `Dark`. Others, such as Light and Llamelody, are in
[power-llama/skins](https://github.com/power-llama/skins).

## The quickest ones

- **A picture.** Load a `.jpg` or a `.png` as a theme: it goes behind the window, and its colors give the others.
- **Two colors.** `New theme...`, on the page `Modern themes` of the preferences, asks for a background and an accent, and for
  a picture if you want one. The player shows the theme as you choose.

The other colors are computed so that texts can always be read.

## Everything

1. `Copy this theme`, on the same page, writes the theme in a folder, and opens it. Its `theme.toml` has every setting, with a
   comment. That of the program is [`dark.toml`](../src/theme/dark.toml).
2. Change it in a text editor. The player shows each change as soon as the file is saved. What is wrong is told with its
   line, and the rest is shown.
3. `Export...` makes a single `.poncho` file, to share.

Start from `Dark` when you can: what a theme does not say comes from it, so a short file is enough.

```toml
name = "Ocean"

[colors]
background = "#0b2733"
accent = "#4fd1c5"

[playlist]
background = { image = "waves.jpg", fit = "cover", shade = "#0b2733c0" }
rounding = 4

[small.window]
background = "accent"
```

## The file

A `.poncho` file is a `.zip` archive with:

- `theme.toml`, its description, in [TOML](https://toml.io);
- pictures, in PNG or JPEG;
- fonts, in TTF, OTF or TTC.

A folder with the same content works too. Give with a theme only what you have the right to share, fonts above all: a `LICENSE`
or a `README.md` beside the description stays in the file.

### Colors

`[colors]` gives names to colors, and the rest of the file uses them. With only `background` and `accent`, the others are
computed. More names can be added.

| Written | Is |
| --- | --- |
| `"accent"` | a name of `[colors]` |
| `"#4fd1c5"`, `"#4fd1c580"` | a color, also seen through |
| `{ color = "surface", opacity = 0.8 }` | a name, seen through |
| `"none"` | nothing |

### Backgrounds

Where the theme asks for a background, the parts of a slide, a handle or the bars of the spectrum, a color, or any of these,
goes:

| Written | Is |
| --- | --- |
| `{ from = "blue", to = "accent", angle = 90 }` | a gradient |
| `{ image = "clasp.png" }` | a picture, stretched |
| `{ image = "mountains.jpg", fit = "cover" }` | filling the place, cut where it is too large |
| `{ image = "band.png", tile = true }` | repeated, at the height of its place |
| `{ image = "dots.png", tile = true, size = 32 }` | repeated, at this height |
| `{ image = "band.png", tile = true, shade = "#00000080" }` | any picture, under a color |

### Sections

| Section | What it changes |
| --- | --- |
| `[fonts]` | that of texts and that of titles: a file of the theme (`"my-font.ttf"`), or the name of a font of the computer. Titles take that of texts when only it is given. By default: Figtree and Bricolage Grotesque |
| `[window]`, `[title_bar]`, `[bottom]` | the window, its bar, and an edge below everything |
| `[cover]`, `[song]` | the cover, the picture of what has none, the title and the artist |
| `[playlist]`, `[scroll_bar]`, `[search]` | the list, its lines in each state, and what goes with it |
| `[controls]`, `[button]`, `[main_button]` | the buttons and what is behind them |
| `[icons]` | pictures in the place of the signs: draw them in white, each one takes the color of its button |
| `[position]`, `[volume]`, `[equalizer]` | the slides. That of the position can go from one edge of the window to the other |
| `[spectrum]` | bars, each one with its own look, or a line |
| `[small.…]` | any of these sections, only for the small player |

Sizes are in points: 1 is a pixel, except on screens where the system enlarges everything.

## Limits

Themes come from strangers. A description has at most 256 KiB, any other file 32 MiB, all of them 64 MiB, and there are at
most 64. Pictures are reduced to 2048 pixels. Sizes that would hide something are refused.
