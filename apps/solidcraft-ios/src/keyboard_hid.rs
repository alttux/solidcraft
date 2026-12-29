//! USB HID keyboard usage codes (`UIKeyboardHIDUsage`) and `UIKeyModifierFlags` mapped to
//! `egui::Key` and `egui::Modifiers`. Pure Rust so it is unit-tested on the host.

use egui::{Key, Modifiers};

/// `UIKeyModifierFlags` bit masks from UIKit.
pub const UI_MOD_SHIFT: usize = 1 << 17;
pub const UI_MOD_CONTROL: usize = 1 << 18;
pub const UI_MOD_ALTERNATE: usize = 1 << 19;
pub const UI_MOD_COMMAND: usize = 1 << 20;

/// USB HID usage codes for modifier keys themselves.
pub fn is_modifier_usage(usage: isize) -> bool {
    matches!(usage, 224..=231)
}

/// Convert `UIKeyModifierFlags` (plus a modifier key's own press/release) into `egui::Modifiers`
/// using Apple/macOS conventions (`command == mac_cmd`).
pub fn modifiers_from_uikit(flags: usize, usage: isize, pressed: bool) -> Modifiers {
    let mut shift = (flags & UI_MOD_SHIFT) != 0;
    let mut ctrl = (flags & UI_MOD_CONTROL) != 0;
    let mut alt = (flags & UI_MOD_ALTERNATE) != 0;
    let mut cmd = (flags & UI_MOD_COMMAND) != 0;

    // UIKit may omit or retain the modifier bit for the modifier key itself on press/release.
    match usage {
        224 | 228 => ctrl = pressed,
        225 | 229 => shift = pressed,
        226 | 230 => alt = pressed,
        227 | 231 => cmd = pressed,
        _ => {}
    }

    Modifiers { alt, ctrl, shift, mac_cmd: cmd, command: cmd }
}

/// Map a USB HID Keyboard/Keypad usage code (`UIKeyboardHIDUsage`) to an `egui::Key`.
pub fn hid_to_egui_key(usage: isize) -> Option<Key> {
    Some(match usage {
        4 => Key::A,
        5 => Key::B,
        6 => Key::C,
        7 => Key::D,
        8 => Key::E,
        9 => Key::F,
        10 => Key::G,
        11 => Key::H,
        12 => Key::I,
        13 => Key::J,
        14 => Key::K,
        15 => Key::L,
        16 => Key::M,
        17 => Key::N,
        18 => Key::O,
        19 => Key::P,
        20 => Key::Q,
        21 => Key::R,
        22 => Key::S,
        23 => Key::T,
        24 => Key::U,
        25 => Key::V,
        26 => Key::W,
        27 => Key::X,
        28 => Key::Y,
        29 => Key::Z,
        30 => Key::Num1,
        31 => Key::Num2,
        32 => Key::Num3,
        33 => Key::Num4,
        34 => Key::Num5,
        35 => Key::Num6,
        36 => Key::Num7,
        37 => Key::Num8,
        38 => Key::Num9,
        39 => Key::Num0,
        40 | 88 => Key::Enter,
        41 => Key::Escape,
        42 => Key::Backspace,
        43 => Key::Tab,
        44 => Key::Space,
        45 | 86 => Key::Minus,
        46 => Key::Equals,
        47 => Key::OpenBracket,
        48 => Key::CloseBracket,
        49 | 50 => Key::Backslash,
        51 => Key::Semicolon,
        52 => Key::Quote,
        53 => Key::Backtick,
        54 => Key::Comma,
        55 | 99 => Key::Period,
        56 | 84 => Key::Slash,
        58 => Key::F1,
        59 => Key::F2,
        60 => Key::F3,
        61 => Key::F4,
        62 => Key::F5,
        63 => Key::F6,
        64 => Key::F7,
        65 => Key::F8,
        66 => Key::F9,
        67 => Key::F10,
        68 => Key::F11,
        69 => Key::F12,
        73 => Key::Insert,
        74 => Key::Home,
        75 => Key::PageUp,
        76 => Key::Delete,
        77 => Key::End,
        78 => Key::PageDown,
        79 => Key::ArrowRight,
        80 => Key::ArrowLeft,
        81 => Key::ArrowDown,
        82 => Key::ArrowUp,
        87 => Key::Plus,
        89 => Key::Num1,
        90 => Key::Num2,
        91 => Key::Num3,
        92 => Key::Num4,
        93 => Key::Num5,
        94 => Key::Num6,
        95 => Key::Num7,
        96 => Key::Num8,
        97 => Key::Num9,
        98 => Key::Num0,
        224 => Key::ControlLeft,
        225 => Key::ShiftLeft,
        226 => Key::AltLeft,
        227 => Key::SuperLeft,
        228 => Key::ControlRight,
        229 => Key::ShiftRight,
        230 => Key::AltRight,
        231 => Key::SuperRight,
        _ => return None,
    })
}

/// Map an ASCII `charactersIgnoringModifiers` string (e.g. QWERTZ/AZERTY Latin layouts) to an
/// `egui::Key`. Non-ASCII characters (such as Cyrillic) return `None` so callers fall back to the
/// physical HID key and shortcuts like Cmd+Z or E keep working across keyboard layouts.
pub fn ascii_char_to_egui_key(chars: &str) -> Option<Key> {
    let mut it = chars.chars();
    let ch = it.next()?;
    if it.next().is_some() {
        return None;
    }
    Some(match ch.to_ascii_lowercase() {
        'a' => Key::A,
        'b' => Key::B,
        'c' => Key::C,
        'd' => Key::D,
        'e' => Key::E,
        'f' => Key::F,
        'g' => Key::G,
        'h' => Key::H,
        'i' => Key::I,
        'j' => Key::J,
        'k' => Key::K,
        'l' => Key::L,
        'm' => Key::M,
        'n' => Key::N,
        'o' => Key::O,
        'p' => Key::P,
        'q' => Key::Q,
        'r' => Key::R,
        's' => Key::S,
        't' => Key::T,
        'u' => Key::U,
        'v' => Key::V,
        'w' => Key::W,
        'x' => Key::X,
        'y' => Key::Y,
        'z' => Key::Z,
        '0' => Key::Num0,
        '1' => Key::Num1,
        '2' => Key::Num2,
        '3' => Key::Num3,
        '4' => Key::Num4,
        '5' => Key::Num5,
        '6' => Key::Num6,
        '7' => Key::Num7,
        '8' => Key::Num8,
        '9' => Key::Num9,
        '-' => Key::Minus,
        '=' => Key::Equals,
        '+' => Key::Plus,
        '[' => Key::OpenBracket,
        ']' => Key::CloseBracket,
        '\\' => Key::Backslash,
        ';' => Key::Semicolon,
        '\'' => Key::Quote,
        '`' => Key::Backtick,
        ',' => Key::Comma,
        '.' => Key::Period,
        '/' => Key::Slash,
        _ => return None,
    })
}

/// Resolve `(logical_key, physical_key)` from a `UIKey`'s HID usage and `charactersIgnoringModifiers`.
pub fn resolve_key(usage: isize, chars_ignoring_modifiers: Option<&str>) -> Option<(Key, Option<Key>)> {
    let physical = hid_to_egui_key(usage);
    let logical = chars_ignoring_modifiers.and_then(ascii_char_to_egui_key).or(physical)?;
    Some((logical, physical))
}

/// Keys that UIKit's `UIKeyInput` (`insertText:` / `deleteBackward`) already handles when a text
/// field has focus (so we forward them to `super` while editing to avoid duplicate characters and
/// keep international layouts, dead keys, and Option diacritics working).
pub fn is_text_input_key(key: Key) -> bool {
    !matches!(
        key,
        Key::Escape
            | Key::Tab
            | Key::ArrowUp
            | Key::ArrowDown
            | Key::ArrowLeft
            | Key::ArrowRight
            | Key::Home
            | Key::End
            | Key::PageUp
            | Key::PageDown
            | Key::Delete
            | Key::Insert
            | Key::F1
            | Key::F2
            | Key::F3
            | Key::F4
            | Key::F5
            | Key::F6
            | Key::F7
            | Key::F8
            | Key::F9
            | Key::F10
            | Key::F11
            | Key::F12
            | Key::ShiftLeft
            | Key::ShiftRight
            | Key::ControlLeft
            | Key::ControlRight
            | Key::AltLeft
            | Key::AltRight
            | Key::SuperLeft
            | Key::SuperRight
    )
}

/// Whether `pressesBegan`/`pressesEnded` should let UIKit handle a key via `UIKeyInput` instead of
/// injecting an `egui::Event::Key` directly.
pub fn should_forward_to_text_input(editing: bool, key: Key, mods: Modifiers, usage: isize) -> bool {
    editing
        && !mods.command
        && !mods.ctrl
        && !(mods.alt && matches!(key, Key::Backspace | Key::Enter))
        && !is_modifier_usage(usage)
        && is_text_input_key(key)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hid_keys_and_cyrillic_fallback_work() {
        // US 'Z' and Russian 'я' on the same physical key both map to Key::Z.
        assert_eq!(resolve_key(29, Some("z")), Some((Key::Z, Some(Key::Z))));
        assert_eq!(resolve_key(29, Some("я")), Some((Key::Z, Some(Key::Z))));
        // German QWERTZ swaps Y/Z logically while keeping physical HID key.
        assert_eq!(resolve_key(29, Some("y")), Some((Key::Y, Some(Key::Z))));
        assert_eq!(resolve_key(41, None), Some((Key::Escape, Some(Key::Escape))));
        assert_eq!(resolve_key(76, None), Some((Key::Delete, Some(Key::Delete))));
    }

    #[test]
    fn command_modifier_sets_mac_cmd_and_command() {
        let mods = modifiers_from_uikit(UI_MOD_COMMAND | UI_MOD_SHIFT, 29, true);
        assert!(mods.command);
        assert!(mods.mac_cmd);
        assert!(mods.shift);
        assert!(!mods.ctrl);
        assert!(!mods.alt);

        // Pressing/releasing Left Command itself updates the command bit.
        let down = modifiers_from_uikit(0, 227, true);
        assert!(down.command && down.mac_cmd);
        let up = modifiers_from_uikit(UI_MOD_COMMAND, 227, false);
        assert!(!up.command && !up.mac_cmd);
    }

    #[test]
    fn editing_forwards_plain_text_but_keeps_shortcuts_and_navigation() {
        let none = Modifiers::NONE;
        let cmd = Modifiers { command: true, mac_cmd: true, ..Modifiers::NONE };
        // Plain letter while editing -> forwarded to UIKeyInput.
        assert!(should_forward_to_text_input(true, Key::E, none, 8));
        // Plain letter in viewport -> handled as CAD hotkey.
        assert!(!should_forward_to_text_input(false, Key::E, none, 8));
        // Cmd+Z while editing -> handled as shortcut, not forwarded.
        assert!(!should_forward_to_text_input(true, Key::Z, cmd, 29));
        // Escape and arrows while editing -> handled directly.
        assert!(!should_forward_to_text_input(true, Key::Escape, none, 41));
        assert!(!should_forward_to_text_input(true, Key::ArrowLeft, none, 80));
    }
}
