//! Keys pressed together, as they are written: `Ctrl+Alt+PageDown`.

use std::fmt;
use std::str::FromStr;

/// The names of each key: ours, that of the standard of web browsers, and that of X11.
const KEYS: [(&str, &str, &str); 72] = [
    ("Insert", "Insert", "Insert"),
    ("Delete", "Delete", "Delete"),
    ("Home", "Home", "Home"),
    ("End", "End", "End"),
    ("PageUp", "PageUp", "Page_Up"),
    ("PageDown", "PageDown", "Page_Down"),
    ("Up", "ArrowUp", "Up"),
    ("Down", "ArrowDown", "Down"),
    ("Left", "ArrowLeft", "Left"),
    ("Right", "ArrowRight", "Right"),
    ("Space", "Space", "space"),
    ("Comma", "Comma", "comma"),
    ("Period", "Period", "period"),
    ("Minus", "Minus", "minus"),
    ("Equals", "Equal", "equal"),
    ("Slash", "Slash", "slash"),
    ("0", "Digit0", "0"),
    ("1", "Digit1", "1"),
    ("2", "Digit2", "2"),
    ("3", "Digit3", "3"),
    ("4", "Digit4", "4"),
    ("5", "Digit5", "5"),
    ("6", "Digit6", "6"),
    ("7", "Digit7", "7"),
    ("8", "Digit8", "8"),
    ("9", "Digit9", "9"),
    ("A", "KeyA", "a"),
    ("B", "KeyB", "b"),
    ("C", "KeyC", "c"),
    ("D", "KeyD", "d"),
    ("E", "KeyE", "e"),
    ("F", "KeyF", "f"),
    ("G", "KeyG", "g"),
    ("H", "KeyH", "h"),
    ("I", "KeyI", "i"),
    ("J", "KeyJ", "j"),
    ("K", "KeyK", "k"),
    ("L", "KeyL", "l"),
    ("M", "KeyM", "m"),
    ("N", "KeyN", "n"),
    ("O", "KeyO", "o"),
    ("P", "KeyP", "p"),
    ("Q", "KeyQ", "q"),
    ("R", "KeyR", "r"),
    ("S", "KeyS", "s"),
    ("T", "KeyT", "t"),
    ("U", "KeyU", "u"),
    ("V", "KeyV", "v"),
    ("W", "KeyW", "w"),
    ("X", "KeyX", "x"),
    ("Y", "KeyY", "y"),
    ("Z", "KeyZ", "z"),
    ("F1", "F1", "F1"),
    ("F2", "F2", "F2"),
    ("F3", "F3", "F3"),
    ("F4", "F4", "F4"),
    ("F5", "F5", "F5"),
    ("F6", "F6", "F6"),
    ("F7", "F7", "F7"),
    ("F8", "F8", "F8"),
    ("F9", "F9", "F9"),
    ("F10", "F10", "F10"),
    ("F11", "F11", "F11"),
    ("F12", "F12", "F12"),
    ("F13", "F13", "F13"),
    ("F14", "F14", "F14"),
    ("F15", "F15", "F15"),
    ("F16", "F16", "F16"),
    ("F17", "F17", "F17"),
    ("F18", "F18", "F18"),
    ("F19", "F19", "F19"),
    ("F20", "F20", "F20"),
];

const LOGO: &str = if cfg!(target_os = "macos") {
    "Cmd"
} else {
    "Super"
};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Modifiers {
    pub ctrl: bool,
    pub alt: bool,
    pub shift: bool,
    /// The key of Windows, or Command.
    pub logo: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Keys {
    pub modifiers: Modifiers,
    /// In `KEYS`.
    key: usize,
}

impl Keys {
    /// `None` for those that would no longer be typed in other programs, or that are not known.
    pub fn new(modifiers: Modifiers, key: &str) -> Option<Self> {
        let index = KEYS
            .iter()
            .position(|(name, ..)| name.eq_ignore_ascii_case(key))?;
        let function = key.len() > 1 && key.starts_with(['F', 'f']);
        let held = modifiers.ctrl || modifiers.alt || modifiers.logo;
        (function || held).then_some(Self {
            modifiers,
            key: index,
        })
    }

    /// In the standard of web browsers.
    pub fn code(self) -> &'static str {
        KEYS[self.key].1
    }

    /// As the portal of Linux desktops wants it:
    /// <https://specifications.freedesktop.org/shortcuts-spec/latest>.
    pub fn trigger(self) -> String {
        let Modifiers {
            ctrl,
            alt,
            shift,
            logo,
        } = self.modifiers;
        let held = [
            (ctrl, "CTRL"),
            (alt, "ALT"),
            (shift, "SHIFT"),
            (logo, "LOGO"),
        ];
        join(held, KEYS[self.key].2)
    }
}

fn join(held: [(bool, &str); 4], key: &str) -> String {
    let held = held.into_iter().filter(|(held, _)| *held);
    let names: Vec<_> = held.map(|(_, name)| name).chain([key]).collect();
    names.join("+")
}

impl fmt::Display for Keys {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        let Modifiers {
            ctrl,
            alt,
            shift,
            logo,
        } = self.modifiers;
        let held = [(ctrl, "Ctrl"), (alt, "Alt"), (shift, "Shift"), (logo, LOGO)];
        f.write_str(&join(held, KEYS[self.key].0))
    }
}

impl FromStr for Keys {
    type Err = ();

    fn from_str(text: &str) -> Result<Self, ()> {
        let mut modifiers = Modifiers::default();
        let mut names: Vec<_> = text.split('+').map(str::trim).collect();
        let key = names.pop().ok_or(())?;
        for name in names {
            let held = match name.to_ascii_lowercase().as_str() {
                "ctrl" => &mut modifiers.ctrl,
                "alt" => &mut modifiers.alt,
                "shift" => &mut modifiers.shift,
                "super" | "cmd" => &mut modifiers.logo,
                _ => return Err(()),
            };
            *held = true;
        }
        Self::new(modifiers, key).ok_or(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn come_back_as_they_were_written() {
        for text in ["Ctrl+Alt+PageDown", "Ctrl+Shift+A", "F9", "Alt+Up"] {
            let keys: Keys = text.parse().unwrap();
            assert_eq!(keys.to_string(), text);
        }
        let keys: Keys = " ctrl + alt+pagedown".parse().unwrap();
        assert_eq!(keys.trigger(), "CTRL+ALT+Page_Down");
        assert_eq!(keys.code(), "PageDown");
    }

    #[test]
    fn typing_is_never_taken_from_other_programs() {
        for text in ["", "A", "Shift+A", "Ctrl+", "Ctrl+What", "Hyper+A", "Space"] {
            assert!(text.parse::<Keys>().is_err(), "{text}");
        }
    }
}
