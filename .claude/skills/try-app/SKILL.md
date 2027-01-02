---
name: try-app
description: Runs Power Llama on a hidden screen of its own, drives it with keys and mouse, and takes screenshots, without touching the desktop, the settings or the player of the user. Use to see any change of the interface, to reproduce a bug, to take a picture for the documentation, or when asked to run, start or show the program ("lance l'appli", "montre-moi").
---

# Trying the program

`.claude/skills/try-app/try.sh` starts it in Xvfb, with a window manager, a `HOME` and a D-Bus of its own, and
the volume at 0. Never start the program on the desktop of the user: it would talk to the player that is open
there. Linux only.

```bash
try=.claude/skills/try-app/try.sh
$try start tests/fixtures          # builds it, and gives it these files
$try x xdotool key ctrl+p          # any key of the README
sleep 1
$try shot target/try/preferences.png
$try stop                          # always, even after a failure
```

Then **look at the picture** (Read): a command without an error proves nothing.

- `$try x power-llama --next` talks to this player from the command line, as another program would.
- In a worktree with a long path, `$try x power-llama` opens a second player instead: the socket of the first one needs
  a path of less than 108 characters. Go through a short symbolic link to the worktree.
- Mouse: `$try x xdotool mousemove X Y click 1`. Positions are those of the screenshot, 1280 x 1200.
- Keys go to the active window. The playlist has some of its own: activate a window first with
  `$try x xdotool search --onlyvisible --name TITLE windowactivate`. Titles are in the language of the system.
- `$try log` shows errors. Lines of `dbus-daemon` are normal.
- Settings are in `target/try/home/.config/power-llama/config.toml`, and stay from one start to the next. Edit
  them while it is stopped: `language = "en"`, `double_size = true`... `volume = 0.0` must stay.
- `FIRST=1 $try start` deletes these settings, to see the question of the first launch. The sound then goes nowhere, and the
  next start puts the volume back to 0.
- The fixtures only last a second: with them alone, the title changes all the time. Make a longer file with
  `ffmpeg -f lavfi -i sine=440:duration=60 target/try/long.wav`.
- If the program dies with `Illegal instruction` when the visualization window opens, it is the software OpenGL of this
  screen (seen with llvmpipe on an Intel Core Ultra 5): start it again with `GALLIUM_DRIVER=softpipe`, which is slower.
- To reach a radio, serve something on `127.0.0.1` rather than use a real one.

## What to look at

The change itself, in French and in English; the double size; a light skin and a dark one when colors are
concerned; what is next to the change. For a bug: reproduce it first, before changing anything.

It does not show Wayland, Windows, macOS, nor what one hears. Say so rather than let it be believed.
