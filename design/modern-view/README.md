# Modern view

What the view of [#260](https://github.com/power-llama/power-llama/issues/260) should look like: pictures of a mockup, made
before any code. The large player is 1000 x 640, the small one 412 x 174. Songs are invented. Each picture was drawn from the
theme beside it and nothing else: what looks special is in its file.

## Themes

The program has one, `dark`, with the colors of the default skin of the classic windows. The others are files, which anyone can
make, from a picture to a file that says everything: what a theme does not say comes from `dark`. `light` and `llamelody` are
only drafts here: the real ones are in [power-llama/skins](https://github.com/power-llama/skins).

### A picture

A `.jpg` or a `.png` is a theme. It goes behind the window, and its colors give the others.

![A theme made from a picture](picture.png)

### Two colors

[ocean](themes/ocean/theme.toml) is the whole theme:

```toml
name = "Ocean"

[colors]
background = "#0b2733"
accent = "#4fd1c5"
```

The other colors are computed from these, so that texts can always be read.

![Ocean](ocean.png)

### Everything

[dark](themes/dark/theme.toml) has each setting, with its comment: copy the lines to change. [llamelody](themes/llamelody/theme.toml)
uses many of them, and pictures of its own. Each bar of the spectrum has its color, in turn.

![Llamelody](llamelody.png)

| Light | Dark |
| --- | --- |
| ![Light](light.png) | ![Dark](dark.png) |

## The file

[How themes are written](../../docs/themes.md) has the format. It changed a little since these drafts: pictures are in PNG or JPEG,
not SVG, and some settings have other names.
