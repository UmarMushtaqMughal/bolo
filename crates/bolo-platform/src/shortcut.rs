//! Shortcut names such as `Ctrl+Shift+Space` or `RightCtrl`.

use std::fmt;

use crate::PlatformError;

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Modifiers {
    pub ctrl: bool,
    pub alt: bool,
    pub shift: bool,
    /// The Windows, Command or Super key.
    pub meta: bool,
}

impl Modifiers {
    pub fn is_empty(self) -> bool {
        self == Self::default()
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Shortcut {
    Combination {
        modifiers: Modifiers,
        key: String,
    },
    /// One modifier key pressed on its own, for push-to-talk.
    LoneModifier(String),
}

/// Modifiers that may be used alone. Caps Lock stops switching to capitals
/// while it is Bolo's key; Shift with Caps Lock still does.
const LONE_MODIFIERS: &[&str] = &[
    "RightCtrl",
    "RightAlt",
    "RightShift",
    "LeftCtrl",
    "LeftAlt",
    "CapsLock",
];

/// Keys that need no modifier because nobody types text with them.
fn is_free_standing(key: &str) -> bool {
    let is_function_key = key
        .strip_prefix('F')
        .and_then(|number| number.parse::<u8>().ok())
        .is_some_and(|number| (1..=24).contains(&number));
    is_function_key || matches!(key, "Pause" | "ScrollLock" | "Insert")
}

const NAMED_KEYS: &[&str] = &[
    "Space",
    "Tab",
    "Enter",
    "Backspace",
    "Escape",
    "Insert",
    "Delete",
    "Home",
    "End",
    "PageUp",
    "PageDown",
    "Up",
    "Down",
    "Left",
    "Right",
    "Pause",
    "ScrollLock",
    "CapsLock",
    ";",
    "=",
    ",",
    "-",
    ".",
    "/",
    "`",
    "[",
    "\\",
    "]",
    "'",
];

/// The usual spelling of a key name, or `None` if it is not a key.
fn canonical_key(name: &str) -> Option<String> {
    let upper = name.to_ascii_uppercase();
    let is_character = upper.len() == 1 && upper.chars().all(|c| c.is_ascii_alphanumeric());
    if is_character || (upper.starts_with('F') && is_free_standing(&upper)) {
        return Some(upper);
    }
    let alias = match upper.as_str() {
        "RETURN" => "Enter",
        "ESC" => "Escape",
        "DEL" => "Delete",
        "INS" => "Insert",
        "PGUP" => "PageUp",
        "PGDN" => "PageDown",
        _ => name,
    };
    NAMED_KEYS
        .iter()
        .find(|known| known.eq_ignore_ascii_case(alias))
        .map(|known| (*known).to_owned())
}

impl Shortcut {
    /// The name as printed on the keys, such as `Right Ctrl`.
    pub fn label(&self) -> String {
        let name = self.to_string();
        let mut label = String::with_capacity(name.len() + 1);
        for (index, letter) in name.char_indices() {
            let follows_small = name[..index].ends_with(|c: char| c.is_ascii_lowercase());
            if letter.is_ascii_uppercase() && follows_small {
                label.push(' ');
            }
            label.push(letter);
        }
        label
    }

    pub fn parse(text: &str) -> Result<Self, PlatformError> {
        let bad = || PlatformError::BadShortcut(text.to_owned());
        let trimmed = text.trim();
        if let Some(lone) = LONE_MODIFIERS
            .iter()
            .find(|known| known.eq_ignore_ascii_case(trimmed))
        {
            return Ok(Self::LoneModifier((*lone).to_owned()));
        }
        let mut modifiers = Modifiers::default();
        let mut key = None;
        for part in trimmed.split('+').map(str::trim) {
            match part.to_ascii_lowercase().as_str() {
                "ctrl" | "control" => modifiers.ctrl = true,
                "alt" | "option" => modifiers.alt = true,
                "shift" => modifiers.shift = true,
                "win" | "super" | "meta" | "cmd" | "command" => modifiers.meta = true,
                _ if key.is_none() => key = Some(canonical_key(part).ok_or_else(bad)?),
                _ => return Err(bad()),
            }
        }
        let key = key.ok_or_else(bad)?;
        // A bare letter, or Shift with one, would make typing impossible.
        let types_text = !modifiers.ctrl && !modifiers.alt && !modifiers.meta;
        if types_text && !is_free_standing(&key) {
            return Err(bad());
        }
        Ok(Self::Combination { modifiers, key })
    }
}

impl fmt::Display for Shortcut {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::LoneModifier(name) => formatter.write_str(name),
            Self::Combination { modifiers, key } => {
                for (active, name) in [
                    (modifiers.ctrl, "Ctrl+"),
                    (modifiers.alt, "Alt+"),
                    (modifiers.shift, "Shift+"),
                    (modifiers.meta, "Win+"),
                ] {
                    if active {
                        formatter.write_str(name)?;
                    }
                }
                formatter.write_str(key)
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_are_normalised() {
        for (typed, expected) in [
            ("ctrl + shift + space", "Ctrl+Shift+Space"),
            ("Shift+Ctrl+m", "Ctrl+Shift+M"),
            ("win+alt+esc", "Alt+Win+Escape"),
            ("f8", "F8"),
            ("rightctrl", "RightCtrl"),
            ("Ctrl+[", "Ctrl+["),
        ] {
            assert_eq!(Shortcut::parse(typed).unwrap().to_string(), expected);
        }
    }

    #[test]
    fn labels_are_readable() {
        for (shortcut, label) in [
            ("RightCtrl", "Right Ctrl"),
            ("CapsLock", "Caps Lock"),
            ("Ctrl+Shift+PageUp", "Ctrl+Shift+Page Up"),
            ("F8", "F8"),
        ] {
            assert_eq!(Shortcut::parse(shortcut).unwrap().label(), label);
        }
    }

    #[test]
    fn shortcuts_that_would_break_typing_are_refused() {
        for bad in [
            "",
            "A",
            "Shift+A",
            "Space",
            "Enter",
            "Ctrl",
            "Ctrl+Shift",
            "Ctrl+A+B",
            "Ctrl+Nope",
            "F25",
        ] {
            assert!(Shortcut::parse(bad).is_err(), "{bad}");
        }
    }
}
