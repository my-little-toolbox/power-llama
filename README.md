<p align="center"><img src="assets/power-llama.png" alt="Power Llama" width="128"></p>

# Power Llama

An audio player that loads classic Winamp skins (`.wsz`). Written in Rust with
[egui](https://github.com/emilk/egui) for Linux, Windows and macOS.

Power Llama is an independent project, not affiliated with Winamp or its owners, nor endorsed by them.
It names Winamp only to say which skins it can load. It contains none of its code or files: the
default skin was drawn for this program.

The [website](https://power-llama.github.io/) has the downloads, the plugins, the skins, and a manual with pictures. It is in
English, French, German, Spanish, Japanese and Chinese.

<p align="center"><img src="docs/screenshot.png" alt="The main window, the equalizer and the playlist" width="275"></p>

## Status

The main window, the equalizer and the playlist work, and a modern view, larger, can take their place: the program
asks once which one you want, and the menu or the page `Display` of the preferences changes it. What is left to do is
in the [milestones](https://github.com/power-llama/power-llama/milestones). The main limits:

- on Wayland, where a program cannot place its windows, the three are attached in a single one unless
  the menu separates them, and neither snap nor move together;
- modern skins (`.wal`) are not supported;
- no media library;
- radios in HLS (`.m3u8`) do not play, and those in HE-AAC (often called AAC+) play
  without their highest sounds;
- the programs for Windows and macOS are recent, and little used yet;
- on macOS, the Finder does not offer the program for the files that only plugins play: drop them on the window, or
  use the menu.

## Install

The programs are not signed: a certificate is not free. Windows and macOS warn about it, and ask you to accept
the program the first time. Only do it for a file that comes from the
[releases](https://github.com/power-llama/power-llama/releases) of this project.

### Linux

Download the AppImage from the
[releases](https://github.com/power-llama/power-llama/releases), `x86_64` for most computers or
`aarch64` for those with an ARM processor, then:

```bash
chmod +x power-llama-*.AppImage
```

Linux does not ask for a signature: this command, which allows the file to run, is enough. File managers can do
it too, in the properties of the file, under the permissions.

It updates itself: at each launch, the splash screen looks for a newer release, checks it (SHA-256),
replaces its own file, and restarts in the new version. The menu turns this off. Betas and release
candidates are only for those who ask for them in the preferences, or who download one: it then updates itself to the
next ones, up to the final version.

At startup, the AppImage also adds itself to the applications menu, with its icon, and to the
programs that open audio files, playlists, skins (`.wsz`), plugins (`.llama`) and themes (`.poncho`): it opens those for
which no other program was chosen.
The menu follows it when it is moved, once it is started from its new place. It writes three files in
`~/.local/share`, to delete with it:

- `applications/power-llama.desktop` (an existing one that it did not write is left as it is)
- `icons/hicolor/scalable/apps/power-llama.svg`
- `mime/packages/power-llama.xml`, the types of skins, plugins and themes

### Windows

Download `power-llama-X.Y.Z-windows-x86_64.exe` from the
[releases](https://github.com/power-llama/power-llama/releases), and put it in a folder that you can
write to: it is the whole program, and it updates itself like the AppImage. It needs a graphics driver with
OpenGL.

To accept it, the first time:

1. If the browser holds the download back, choose to keep the file.
2. Open the program. Windows shows "Windows protected your PC".
3. Click "More info", then "Run anyway".

When Smart App Control is on, Windows 11 blocks unsigned programs, and has no button to accept a single one.

Its settings, playlist and skins are in `%APPDATA%\power-llama`.

### macOS

Download `power-llama-X.Y.Z-macos-aarch64.zip` from the
[releases](https://github.com/power-llama/power-llama/releases) (`x86_64` for Macs with an Intel
processor), open it, and move `Power Llama` to the Applications folder: it only updates itself once it was
moved.

To accept it, the first time:

1. Open `Power Llama`. macOS refuses, as it does not know its developer: close this message, without moving the
   application to the trash.
2. Open System Settings, then Privacy & Security, and scroll down to Security.
3. Click "Open Anyway", next to the name of the application. This button stays for about an hour after the
   first step.
4. Confirm, with your password if macOS asks for it.

Its settings, playlist and skins are in `~/Library/Application Support/power-llama`.

## Command line

```bash
power-llama [OPTION]... [FILE|ADDRESS]...
```

There is a single player for each user: when it is already open, it receives the files and the options, and
the command ends at once. Without any, it comes to the front.

| Option | Action |
| --- | --- |
| `--add` | add the files to the playlist, instead of replacing it |
| `--play`, `--pause`, `--play-pause`, `--stop` | what they say; `--play` and `--play-pause` open the player if needed |
| `--next`, `--previous` | play another file |

The media keys of the keyboard and the controls of the desktop work too (MPRIS on Linux).

## Skins

Load one from the menu (button at the top left, or right click), drop it on the window, or give it
on the command line. It is copied to `~/.local/share/power-llama/skins`, and listed in the menu and in
the skin browser (`Alt+S`), which applies skins as you go through them.
[The Winamp Skin Museum](https://skins.webamp.org) has thousands of them.

To make one, start from the bitmaps of the default skin:

```bash
cargo run --example export_skin -- my-skin
```

## Themes

The modern view has themes instead of skins: `.poncho` files, or a single picture. Load one from the menu, drop a `.poncho` file
on the window, or give it on the command line. It is copied to the folder `themes` of the data, and listed in the menu and on
the page `Modern themes` of the preferences. Those of [power-llama/skins](https://github.com/power-llama/skins) are Light and
Llamelody.

To make one, `New theme...` asks for two colors or a picture, as does a picture dropped on the modern view, and `Copy this theme`
writes every setting in a file to change. [How themes are written](docs/themes.md) has the rest.

## Radios

The [plugin](#plugins) `Radios` finds Internet radios by name, genre and country, the most popular ones first: `Ctrl+R`, or
the menu. They come from [Radio Browser](https://www.radio-browser.info/), a free directory that anyone can complete. It
receives what is searched and which radio plays from this window, and nothing while the window is closed. Radios
that this program cannot play are left out. Not all of them have a genre.

Without any plugin, `Ctrl+L` plays a radio from its address, and so do playlists and bookmarks.

## Preferences

`Ctrl+P`, or the menu, opens the window of the settings, with a tree of pages. What changes often is also in
the menu.

## Global shortcuts

The media keys of the keyboard always work. In the preferences, `Global shortcuts` adds keys that drive the
player while another program has the focus: `Ctrl+Alt+Insert` plays, `Ctrl+Alt+PageDown` goes to the next
file... Each one can be changed, and says when another program already has it. On Wayland, the desktop asks
which keys to give: KDE, GNOME 48 and Hyprland can do it.

## Bookmarks

`Alt+I` keeps what plays, file or address, or the selected lines when the playlist is active. The menu plays
them. `Ctrl+Alt+I` opens their window, which names, removes and orders them (`Alt+↑` `Alt+↓`). They are in
`bookmarks.m3u8`, in the data folder, which other players can read.

## Visualizations

With the [plugin](#plugins) `visualizations`, `Ctrl+Shift+K`, or the menu, opens a window with effects that follow the
music and fade into one another. Without it, nothing shows this window. The effects need OpenGL 3.1 or later. They are
our own: the program does not read MilkDrop presets.

| Key, in this window | Action |
| --- | --- |
| `F`, `Alt+Enter`, double click | full screen |
| `Space`, `Backspace` | next, previous effect |
| `Escape` | leaves full screen, or closes the window |
| right click | choice of an effect, and whether they change by themselves |

The other keys are those of the main window.

## Notification area

`Taskbar`, in the preferences, shows the player in the taskbar, in the notification area, or in both. There, a click
shows or hides it, the middle button pauses, the wheel changes the volume (Linux), and the right button opens
a menu. GNOME needs an extension for these icons. On Wayland, the window cannot leave the taskbar.

## Languages

The program only contains English. The other languages come from
[power-llama/i18n](https://github.com/power-llama/i18n), on GitHub: the list of the languages, then the one that is
needed, checked (SHA-256) and kept in the folder `translations` of the data of the program. This happens at the first
launch, when the system uses another language, and when the preferences open or a language is chosen there. Without a
network, the player starts in English after a few seconds, and tries again at the next launch.

At each launch, unless the texts are in English, the splash screen also looks for a newer translation.
The preferences turn this off, and have a button to look for one: a language that is missing is still downloaded. The
requests say nothing about you.

To translate the interface, `Add a language...`, in the preferences, opens a folder with all the texts, in
`en.ftl`. Copy this file as `it.ftl`, or the code of your language, translate it, and choose the language there:
again after each change. Your file wins over the one that is downloaded. Texts that are missing stay in English. Please
share your work in [power-llama/i18n](https://github.com/power-llama/i18n), so that everyone gets it.

## Formats

The program plays MP3, MP2, MP1, FLAC, AAC, ALAC, Vorbis, Opus, WAV and AIFF. [Plugins](#plugins) add others: modules of
trackers (MOD, S3M, XM, IT), MIDI, SID and Speex. When a file needs one, a window offers to download it, and the file plays at
once. Refused, a plugin is not offered again until the next launch.

MIDI files play with a sound bank (`.sf2`): that of the system, or another one chosen in the preferences.

SID files, the music of the Commodore 64, often have several songs: each one gets its own line in the playlist, and the one that the
file names plays first. In playlists and on the command line, `tune.sid#3` is the third song. They never end by themselves: the
program takes their durations from `DOCUMENTS/Songlengths.md5` when the files are in the
[High Voltage SID Collection](https://www.hvsc.c64.org), or from a copy of this list chosen in the preferences. The others play
for three minutes, or another time chosen there. Files that need the programs of the computer itself do not play well, and those
in BASIC not at all: these programs are not free.

## Effects

The [plugin](#plugins) `Sound effects` has a reverb, for the echoes of a room, and a compressor, to hear what is quiet without
being deafened by the rest. The page `Effects` of the preferences, which is only there with such a plugin, applies them to all
that plays, before the equalizer: the sound goes through them from the top of the list to the bottom. Changes are heard
at once. An effect that fails, or for which this computer is too slow, is turned off.

## Plugins

What few people need comes from [power-llama/plugins](https://github.com/power-llama/plugins), on GitHub, on demand.
The page `Plugins` of the preferences lists them, says what each one plays or has, and installs, turns off or removes
them. They work at once, and what they add to the menu, the keys and the preferences goes with them. With the keyboard:
`→` goes to the list and `←` back to the pages, `Enter` installs, `Space` turns off or on, `Delete` removes. A plugin
made for another version of the program is shown, but cannot be installed. What is downloaded is only installed when its
size and its SHA-256 are those of the list.

A plugin is a `.llama` file, in the folder `plugins` of the data. Opening one with the program, dropping it on the
window or giving it on the command line also installs it. The code of a plugin only reaches the file or the sound that it is given: neither
the others, nor the network. When it finds things on the Internet, the program asks for it, and only the servers that the page
`Plugins` shows, before it is installed. The program compiles the code once, in the folder `compiled` beside it.

The plugin `Llamas of the splash screen` shows another llama at each start, and special ones on some holidays. To choose, it is
given the date, the time zone, and the language of the program and of the system, which stay on the computer.

The splash screen updates the plugins that are installed. The player starts after 5 seconds anyway, and takes the new
versions when they come. A plugin that no longer works with a new version of the program, and has no update yet, is
turned off, and the player says so. `Update the plugins automatically`, on the page `Plugins`, turns this off, apart
from the updates of the program and of the translations; a button there looks for updates by hand.

For this, the program downloads the list of the plugins: at each launch when some are installed, at most once a day
otherwise, and when the page opens. The requests say nothing about you.

## Links of websites

A page can have a button that gives a skin, a theme or a plugin to the player. The link holds the whole address of the file,
encoded as in any query:

```html
<a href="power-llama://install?url=https%3A%2F%2Fexample.com%2Fblue.wsz">Install in Power Llama</a>
<a href="https://example.com/blue.wsz">Download</a>
```

In JavaScript, `"power-llama://install?url=" + encodeURIComponent(address)` makes it. Keep a normal download beside it:
nothing happens where Power Llama is not installed. The link is the same for everyone. The address must be in `https`,
also after a redirection, and the file has at most 64 MB. The file itself says whether it is a skin, a theme
or a plugin. Skins and themes are shown at once.

What comes from the branch `main` or the releases of a repository of
[power-llama](https://github.com/power-llama) is installed without a question. For the rest, a window shows the site and the
whole address first, and nothing is downloaded before you accept.

The AppImage and the `.exe` tell the system about these links when they start: open the program once before.

## Keys

| Key | Action | Key | Action |
| --- | --- | --- | --- |
| `Z` `X` `C` `V` `B` | previous, play, pause, stop, next | `Ctrl+D` | double size |
| `L`, `Shift+L` | play files, a folder | `Ctrl+W` | windowshade mode, small player |
| `←` `→` | 5 seconds back, forward | `Ctrl+T` | elapsed or remaining time |
| `↑` `↓` | volume (selection in the playlist) | `Ctrl+A` | always on top (select all in the playlist) |
| `S`, `R` | shuffle, repeat | `Alt+G`, `Alt+E` | equalizer, playlist |
| `Delete` | remove from the playlist | `Alt+W` | main window |
| `Alt+S`, `Alt+F` | skin browser, menu | `Shift+V` | fade out, then stop |
| `Ctrl+Z`, `Ctrl+B` | start (undo in the playlist), end of the playlist | `Ctrl+V` | stop after the current track |
| `Ctrl+J` | jump to a time (`1:30` or `90`) | `Alt+↑` `Alt+↓` | move the selected lines of the playlist |
| `Ctrl+E` | edit the path of an entry of the playlist | `Q` | queue the selected lines of the playlist, or not |
| `J` | jump to a file: `Enter` plays it, `Ctrl+Enter` queues it | `Alt+3` | file info, and its tags |
| `Ctrl+L` | play an address (add it, in the playlist) | `Ctrl+Shift+K` | visualization window |
| `Ctrl+R` | with the plugin `Radios`, find some: `Enter` plays one, `Ctrl+Enter` adds it | `Alt+I`, `Ctrl+Alt+I` | add to the bookmarks, edit them |
| `Ctrl+P` | preferences | | |

## Development

Linux needs the ALSA headers (`libasound2-dev` on Debian and Ubuntu).

```bash
cargo run -- some-folder
```

[AGENTS.md](AGENTS.md) describes the code and its rules, and [.claude/skills](.claude/skills) how to translate it,
test it and publish a version. They are written for programming assistants, and people can read them too.

## License

[MIT](LICENSE)
