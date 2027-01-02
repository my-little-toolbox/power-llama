# Modern view

What the view of [#260](https://github.com/power-llama/power-llama/issues/260) should look like: pictures of a mockup, made
before any code. The large player is 1000 x 640, the small one 412 x 174. Songs are invented. Each picture was drawn from the
theme beside it and nothing else: what looks special is in its file.

## Themes

The program has one, `dark`, with the colors of the default skin of the classic windows. The others are files, which anyone can
make, from a picture to a file that says everything: what a theme does not say comes from `dark`. `light` and `llamelody` are
only drafts here: they go in [power-llama/skins](https://github.com/power-llama/skins) once the program reads them.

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

A theme is a `.poncho` file: an archive with `theme.toml`, its pictures and its fonts. A folder with the same content works too, to
write one. Where a background, a slide, a handle or a
bar of the spectrum is asked for, any of these goes:

| | |
| --- | --- |
| a name of `[colors]` | `"accent"` |
| a color | `"#4fd1c5"`, or `"#4fd1c580"` to see through it |
| a name, seen through | `{ color = "surface", opacity = 0.8 }` |
| from one color to another | `{ from = "blue", to = "accent", angle = 90 }` |
| a picture of the theme, stretched | `{ image = "clasp.svg" }` |
| repeated | `{ image = "band.svg", tile = true }` |
| filling the place, cut where it is too large | `{ image = "mountains.jpg", fit = "cover" }` |
| any picture, under a color | `{ image = "band.svg", tile = true, shade = "#3d0311bd" }` |

A theme changes how things look, not where they are. There are two exceptions: the slide of the position goes inside or from edge
to edge, and sizes such as that of a slide. There is no script.

Themes come from strangers: pictures and files have limits, a name that does not exist is told with its line, and the player then
shows what it can.
