//! Registers the AppImage in the desktop when it starts: launcher of the applications menu, icons,
//! and audio files that it opens (freedesktop.org).
//!
//! The launcher remembers the AppImage and the version that wrote it. It is only written again
//! when one of them changes, so that changes made by the user are kept. A launcher without this
//! mark is not ours, and is never replaced.

use std::fs::{self, File};
use std::io;
use std::path::Path;
use std::process::{Command, Stdio};
use std::time::SystemTime;

use crate::config::write_atomically;
use crate::plugins::Files;

const LAUNCHER: &str = "applications/power-llama.desktop";
/// Key of the launcher: the AppImage that wrote it.
const MARK: &str = "X-PowerLlama-AppImage";
const VERSION_MARK: &str = "X-AppImage-Version";
/// Types of files that plugins added to `MimeType`.
const TYPES_MARK: &str = "X-PowerLlama-Types";

/// The types of skins, plugins and themes, that desktops do not know.
const TYPES: &str = "mime/packages/power-llama.xml";
/// Where the icons go.
const ICON_THEME: &str = "icons/hicolor";

const TEMPLATE: &str = include_str!("../../packaging/linux/power-llama.desktop");
/// That of the program, and those of plugins and themes, which have the names of their types (`TYPES`). Their small
/// sizes are drawn apart, as the pixels of the large ones do not fit in them.
const ICONS: [(&str, &[u8]); 9] = [
    (
        "scalable/apps/power-llama.svg",
        include_bytes!("../../assets/power-llama.svg"),
    ),
    (
        "scalable/mimetypes/application-x-power-llama-plugin.svg",
        include_bytes!("../../assets/plugin.svg"),
    ),
    (
        "16x16/mimetypes/application-x-power-llama-plugin.png",
        include_bytes!("../../assets/plugin-16.png"),
    ),
    (
        "24x24/mimetypes/application-x-power-llama-plugin.png",
        include_bytes!("../../assets/plugin-24.png"),
    ),
    (
        "48x48/mimetypes/application-x-power-llama-plugin.png",
        include_bytes!("../../assets/plugin-48.png"),
    ),
    (
        "scalable/mimetypes/application-x-power-llama-theme.svg",
        include_bytes!("../../assets/poncho.svg"),
    ),
    (
        "16x16/mimetypes/application-x-power-llama-theme.png",
        include_bytes!("../../assets/poncho-16.png"),
    ),
    (
        "24x24/mimetypes/application-x-power-llama-theme.png",
        include_bytes!("../../assets/poncho-24.png"),
    ),
    (
        "48x48/mimetypes/application-x-power-llama-theme.png",
        include_bytes!("../../assets/poncho-48.png"),
    ),
];
const TYPES_TEXT: &str = include_str!("../../packaging/linux/power-llama.xml");

/// Registers this AppImage, if not already done. `files`: what the plugins play.
pub fn register(appimage: &Path, files: &Files) -> io::Result<()> {
    let Some(dirs) = directories::BaseDirs::new() else {
        return Ok(());
    };
    let data = dirs.data_dir();
    if install(appimage, data, &files.types)? {
        // The desktop finds the types of files, then which ones a launcher opens, in caches.
        let caches = [
            ("update-mime-database", data.join("mime")),
            ("update-desktop-database", data.join("applications")),
        ];
        std::thread::spawn(move || {
            for (tool, folder) in caches {
                // Without this tool, the desktop does without the cache, or updates it itself.
                let _ = Command::new(tool)
                    .arg(folder)
                    .stdin(Stdio::null())
                    .stdout(Stdio::null())
                    .stderr(Stdio::null())
                    .status();
            }
        });
    }
    Ok(())
}

/// Returns whether the launcher or the types were written.
fn install(appimage: &Path, data: &Path, types: &[String]) -> io::Result<bool> {
    let launcher = data.join(LAUNCHER);
    let current = match fs::read(&launcher) {
        Ok(bytes) => Some(String::from_utf8_lossy(&bytes).into_owned()),
        Err(e) if e.kind() == io::ErrorKind::NotFound => None,
        Err(e) => return Err(describe(&launcher, e)),
    };
    let path = launchable(appimage)?;
    let mut up_to_date = false;
    if let Some(current) = &current {
        let Some(owner) = value(current, MARK) else {
            return Ok(false);
        };
        up_to_date =
            owner == path && value(current, VERSION_MARK) == Some(env!("CARGO_PKG_VERSION"));
    }
    // The icons first: the launcher never shows without its own.
    let theme = data.join(ICON_THEME);
    let mut new_icons = false;
    for (name, content) in ICONS {
        let icon = theme.join(name);
        if !up_to_date || !icon.exists() {
            write_atomically(&icon, content).map_err(|e| describe(&icon, e))?;
            new_icons = true;
        }
    }
    if new_icons {
        // GTK ignores an icon cache older than its folder.
        let _ = File::open(&theme).and_then(|folder| folder.set_modified(SystemTime::now()));
    }
    let known_types = data.join(TYPES);
    let new_types = !up_to_date || !known_types.exists();
    if new_types {
        write_atomically(&known_types, TYPES_TEXT).map_err(|e| describe(&known_types, e))?;
    }
    let text = match current {
        Some(current) if up_to_date => current,
        _ => entry(path),
    };
    let new = with_types(&text, types);
    let changed = !up_to_date || new != text;
    if changed {
        write_atomically(&launcher, &new).map_err(|e| describe(&launcher, e))?;
    }
    Ok(new_types || changed)
}

/// The launcher with these types of files, instead of those that plugins added before. The rest stays as the user
/// changed it.
fn with_types(launcher: &str, types: &[String]) -> String {
    let split = |list: Option<&str>| -> Vec<String> {
        let list = list.unwrap_or("").split(';');
        list.filter(|kind| !kind.is_empty())
            .map(str::to_owned)
            .collect()
    };
    let before = split(value(launcher, TYPES_MARK));
    let mut all = split(value(launcher, "MimeType"));
    all.retain(|kind| !before.contains(kind));
    let mut added: Vec<_> = types.iter().filter(|kind| !all.contains(kind)).collect();
    added.sort();
    added.dedup();
    let list = |types: &mut dyn Iterator<Item = &String>| -> String {
        types.map(|kind| format!("{kind};")).collect()
    };
    let mark = format!("{TYPES_MARK}=");
    let mut text = String::new();
    for line in launcher.lines().filter(|line| !line.starts_with(&mark)) {
        if line.starts_with("MimeType=") {
            let types = list(&mut all.iter().chain(added.iter().copied()));
            text += &format!("MimeType={types}\n");
        } else {
            text += &format!("{line}\n");
        }
    }
    if !added.is_empty() {
        text += &format!("{mark}{}\n", list(&mut added.iter().copied()));
    }
    text
}

/// Path of the AppImage, unless `Exec` would need to escape it.
fn launchable(appimage: &Path) -> io::Result<&str> {
    appimage
        .to_str()
        .filter(|path| !path.contains(['"', '`', '$', '\\', '%']))
        .filter(|path| !path.contains(char::is_control))
        .ok_or_else(|| {
            let message = format!("unsupported character in {}", appimage.display());
            io::Error::new(io::ErrorKind::InvalidInput, message)
        })
}

fn value<'a>(launcher: &'a str, key: &str) -> Option<&'a str> {
    launcher
        .lines()
        .find_map(|line| line.strip_prefix(key)?.strip_prefix('='))
}

fn entry(appimage: &str) -> String {
    let mut text = String::new();
    for line in TEMPLATE.lines().filter(|line| !line.starts_with('#')) {
        if line.starts_with("Exec=") {
            // The desktop hides the launcher once the AppImage is deleted.
            // XFCE always hides it if this path contains a space.
            if !appimage.contains(char::is_whitespace) {
                text += &format!("TryExec={appimage}\n");
            }
            text += &format!("Exec=\"{appimage}\" %U\n");
        } else {
            text += &format!("{line}\n");
        }
    }
    let version = env!("CARGO_PKG_VERSION");
    text + &format!("{VERSION_MARK}={version}\n{MARK}={appimage}\n")
}

fn describe(path: &Path, error: io::Error) -> io::Error {
    io::Error::new(error.kind(), format!("{}: {error}", path.display()))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Runs a test in its own data folder.
    fn with_data(name: &str, test: impl FnOnce(&Path)) {
        let id = std::process::id();
        let data = std::env::temp_dir().join(format!("power-llama-desktop-{name}-{id}"));
        let _ = fs::remove_dir_all(&data);
        test(&data);
        let _ = fs::remove_dir_all(&data);
    }

    fn launcher(data: &Path) -> String {
        fs::read_to_string(data.join(LAUNCHER)).unwrap()
    }

    #[test]
    fn registers_with_its_icon_and_audio_files() {
        with_data("new", |data| {
            assert!(install(Path::new("/My Apps/llama.AppImage"), data, &[]).unwrap());
            let text = launcher(data);
            assert_eq!(value(&text, "Exec"), Some("\"/My Apps/llama.AppImage\" %U"));
            assert_eq!(value(&text, "TryExec"), None);
            assert!(value(&text, "MimeType").unwrap().contains("audio/mpeg;"));
            for ours in [
                "x-winamp-skin;",
                "x-power-llama-plugin;",
                "x-power-llama-theme;",
                "x-scheme-handler/power-llama;",
            ] {
                assert!(value(&text, "MimeType").unwrap().contains(ours));
            }
            for (icon, _) in ICONS {
                assert!(data.join(ICON_THEME).join(icon).is_file());
            }
            assert!(data.join(TYPES).is_file());
        });
    }

    #[test]
    fn follows_the_appimage_but_keeps_user_changes() {
        with_data("again", |data| {
            install(Path::new("/one"), data, &[]).unwrap();
            let edited = launcher(data) + "NoDisplay=true\n";
            fs::write(data.join(LAUNCHER), &edited).unwrap();
            let icon = data.join(ICON_THEME).join(ICONS[0].0);
            fs::remove_file(&icon).unwrap();
            assert!(!install(Path::new("/one"), data, &[]).unwrap());
            assert_eq!(launcher(data), edited);
            assert!(icon.is_file());
            assert!(install(Path::new("/two"), data, &[]).unwrap());
            assert_eq!(value(&launcher(data), "Exec"), Some("\"/two\" %U"));
            assert_eq!(value(&launcher(data), "TryExec"), Some("/two"));
        });
    }

    #[test]
    fn keeps_foreign_launchers() {
        with_data("foreign", |data| {
            let mine = "[Desktop Entry]\nExec=mine\n";
            write_atomically(&data.join(LAUNCHER), mine).unwrap();
            assert!(!install(Path::new("/one"), data, &[]).unwrap());
            assert_eq!(launcher(data), mine);
        });
    }

    #[test]
    fn refuses_paths_that_need_escaping() {
        with_data("escape", |data| {
            assert!(install(Path::new("/a$b"), data, &[]).is_err());
            assert!(!data.join(LAUNCHER).exists());
        });
    }

    #[test]
    fn opens_the_files_of_plugins_while_they_are_there() {
        with_data("types", |data| {
            let one = Path::new("/one");
            let read = || fs::read_to_string(data.join(LAUNCHER)).unwrap();
            install(one, data, &[]).unwrap();
            // Changed by the user.
            let base = read().replace("Terminal=false", "Terminal=true");
            write_atomically(&data.join(LAUNCHER), &base).unwrap();
            let types = ["audio/midi", "audio/x-mod", "audio/mpeg"].map(str::to_owned);
            assert!(install(one, data, &types).unwrap());
            let with = read();
            let list = value(&with, "MimeType").unwrap();
            assert!(list.ends_with(";audio/midi;audio/x-mod;"));
            assert_eq!(list.matches("audio/mpeg;").count(), 1);
            assert!(with.contains("Terminal=true"));
            assert!(!install(one, data, &types).unwrap());
            assert!(install(one, data, &types[1..2]).unwrap());
            assert!(!read().contains("audio/midi"));
            assert!(install(one, data, &[]).unwrap());
            assert_eq!(read(), base);
        });
    }
}
