//! What a key does in a terminal: the app keeps some, the program gets the rest, encoded by `libghostty-vt`
//! (`terminal-keys.ts`, the shortcuts of `terminal-view.tsx`).

use gpui_kit::component::input as kit;
use gpui_kit::{App, Global, KeyBinding, KeyDownEvent, KeyUpEvent, Keystroke, Modifiers, NoAction};
use libghostty_vt::key::{self, Key};

pub const CONTEXT: &str = "Terminal";

/// A key the app keeps from the program.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Own {
    Copy,
    Paste,
    SelectAll,
    Find,
    Top,
    Bottom,
    PageUp,
    PageDown,
    /// The window's or the system's: nothing here acts on it.
    Other,
}

/// What the app does with a key of a terminal, None when the program gets it.
pub fn own(key: &str, modifiers: Modifiers, mac: bool) -> Option<Own> {
    let Modifiers { control, alt, shift, platform, .. } = modifiers;
    // The keys of the app: Command on macOS, Ctrl and Shift elsewhere.
    let ours = !alt && if mac { platform && !control } else { control && shift && !platform };
    if ours {
        let shifted = mac && shift;
        match key {
            "home" => return Some(Own::Top),
            "end" => return Some(Own::Bottom),
            "f" if !shifted => return Some(Own::Find),
            "a" if !shifted => return Some(Own::SelectAll),
            "c" if !shifted => return Some(Own::Copy),
            "v" if !shifted => return Some(Own::Paste),
            _ => {}
        }
    }
    match key {
        _ if platform => Some(Own::Other),
        "insert" if shift => Some(Own::Paste),
        "insert" if control => Some(Own::Copy),
        "pageup" if shift => Some(Own::PageUp),
        "pagedown" if shift => Some(Own::PageDown),
        _ => None,
    }
}

struct Bound;

impl Global for Bound {}

/// The keys the window would take before a terminal hears them: tab moves the focus, Escape closes a dialog, Ctrl+C
/// copies elsewhere.
pub fn bind(cx: &mut App) {
    if cx.has_global::<Bound>() {
        return;
    }
    cx.set_global(Bound);
    cx.bind_keys([KeyBinding::new("tab", NoAction {}, Some(CONTEXT)), KeyBinding::new("shift-tab", NoAction {}, Some(CONTEXT)), KeyBinding::new("escape", NoAction {}, Some(CONTEXT))]);
    #[cfg(target_os = "macos")]
    cx.bind_keys([KeyBinding::new("cmd-c", kit::Copy, Some(CONTEXT)), KeyBinding::new("cmd-v", kit::Paste, Some(CONTEXT)), KeyBinding::new("cmd-a", kit::SelectAll, Some(CONTEXT))]);
    #[cfg(not(target_os = "macos"))]
    cx.bind_keys([
        KeyBinding::new("ctrl-c", NoAction {}, Some(CONTEXT)),
        KeyBinding::new("ctrl-shift-c", kit::Copy, Some(CONTEXT)),
        KeyBinding::new("ctrl-shift-v", kit::Paste, Some(CONTEXT)),
        KeyBinding::new("ctrl-shift-a", kit::SelectAll, Some(CONTEXT)),
    ]);
}

/// Writes keys as the program asked for them.
pub struct Keys {
    encoder: key::Encoder<'static>,
    event: key::Event<'static>,
}

/// What becomes of a key press.
#[derive(Debug, PartialEq, Eq)]
pub enum Typed {
    Send(Vec<u8>),
    /// Text, or half of a letter: the input method has it, and types what it makes of it.
    Compose,
    Nothing,
}

impl Keys {
    pub fn new() -> Keys {
        Keys { encoder: key::Encoder::new().expect("a key encoder"), event: key::Event::new().expect("a key event") }
    }

    pub fn press(&mut self, event: &KeyDownEvent, vt: &libghostty_vt::Terminal<'static>) -> Typed {
        let (text, bytes) = self.encode(&event.keystroke, if event.is_held { key::Action::Repeat } else { key::Action::Press }, vt);
        // A dead key (Option+E) types nothing yet: the input method composes it with the next key.
        if text.as_deref() == Some("") {
            return Typed::Compose;
        }
        // Plain text comes through the input method, which has the event's own text: a key that carries Unicode and a
        // composed letter arrive right. A held key repeats here, since the input method would open the accent menu.
        if !event.is_held && text.is_some_and(|text| bytes == text.as_bytes()) {
            return Typed::Compose;
        }
        if bytes.is_empty() { Typed::Nothing } else { Typed::Send(bytes) }
    }

    /// Only a program with the kitty protocol hears a key go up.
    pub fn release(&mut self, event: &KeyUpEvent, vt: &libghostty_vt::Terminal<'static>) -> Vec<u8> {
        self.encode(&event.keystroke, key::Action::Release, vt).1
    }

    fn encode(&mut self, keystroke: &Keystroke, action: key::Action, vt: &libghostty_vt::Terminal<'static>) -> (Option<String>, Vec<u8>) {
        let modifiers = keystroke.modifiers;
        let Some((key, unshifted)) = key_of(&keystroke.key) else { return (None, Vec::new()) };
        // Windows reports AltGr (the right Alt) as Ctrl+Alt: AltGr+A types `ą` on the Polish layout.
        let alt_gr = modifiers.control && modifiers.alt;
        // Enter and Tab type no text of their own: with one, Shift would count as spent on it.
        let text = keystroke.key_char.clone().filter(|text| !text.contains(char::is_control) && (!modifiers.control || (alt_gr && *text != keystroke.key)));
        let mods = if alt_gr && text.is_some() { Modifiers { control: false, alt: false, ..modifiers } } else { modifiers };
        let mut consumed = key::Mods::empty();
        if text.is_some() && modifiers.shift {
            consumed |= key::Mods::SHIFT;
        }
        // Option made a character (Option+S types `ß`), so the program gets the character, not Alt.
        if modifiers.alt && text.as_deref().is_some_and(|text| text != keystroke.key) {
            consumed |= key::Mods::ALT;
        }
        self.event.set_action(action).set_key(key).set_mods(mods_of(mods)).set_consumed_mods(consumed).set_unshifted_codepoint(unshifted).set_utf8(text.clone());
        let mut bytes = Vec::new();
        let _ = self.encoder.set_options_from_terminal(vt).encode_to_vec(&self.event, &mut bytes);
        // Without the kitty protocol a program gets the key as xterm.js sent it: Shift+Enter is Enter to a shell.
        if bytes.starts_with(b"\x1b[27;") && vt.kitty_keyboard_flags().is_ok_and(|flags| flags.is_empty()) {
            let plain = match key {
                Key::Enter => 13,
                Key::Tab => 9,
                Key::Escape => 27,
                Key::Space => u8::from(!mods.control) * 32,
                Key::Backspace => {
                    if mods.control {
                        8
                    } else {
                        127
                    }
                }
                _ => return (text, bytes),
            };
            bytes = if mods.alt { vec![27, plain] } else { vec![plain] };
        }
        // A press is what a key's code says by itself (`ESC [ A`); the encoder writes it out as `ESC [ 1;1:1A`.
        if action == key::Action::Press && bytes.starts_with(b"\x1b[") {
            let last = bytes.len() - 1;
            if let Some(rest) = bytes[2..last].strip_suffix(b":1") {
                let rest = rest.strip_suffix(b";1").unwrap_or(rest);
                let rest = if rest == b"1" && bytes[last].is_ascii_uppercase() { b"" } else { rest };
                bytes = [b"\x1b[", rest, &bytes[last..]].concat();
            }
        }
        // The encoder has no bytes for the three it could not tell from Tab, Enter and Escape; a shell knows them as those.
        if bytes.is_empty() && action != key::Action::Release && mods == (Modifiers { control: true, ..Modifiers::default() }) {
            match unshifted {
                'i' => bytes.push(9),
                'm' => bytes.push(13),
                '[' => bytes.push(27),
                _ => {}
            }
        }
        (text, bytes)
    }
}

pub fn mods_of(modifiers: Modifiers) -> key::Mods {
    let mut mods = key::Mods::empty();
    mods.set(key::Mods::SHIFT, modifiers.shift);
    mods.set(key::Mods::ALT, modifiers.alt);
    mods.set(key::Mods::CTRL, modifiers.control);
    mods.set(key::Mods::SUPER, modifiers.platform);
    mods
}

/// GPUI's name of a key as `libghostty-vt`'s key and the character it types without modifiers.
fn key_of(name: &str) -> Option<(Key, char)> {
    let named = match name {
        "enter" => Key::Enter,
        "tab" => Key::Tab,
        "backspace" => Key::Backspace,
        "escape" => Key::Escape,
        "space" => return Some((Key::Space, ' ')),
        "up" => Key::ArrowUp,
        "down" => Key::ArrowDown,
        "left" => Key::ArrowLeft,
        "right" => Key::ArrowRight,
        "home" => Key::Home,
        "end" => Key::End,
        "pageup" => Key::PageUp,
        "pagedown" => Key::PageDown,
        "delete" => Key::Delete,
        "insert" => Key::Insert,
        _ => {
            if let Some(number) = name.strip_prefix('f').and_then(|number| number.parse::<i32>().ok()).filter(|number| (1..=12).contains(number)) {
                return Key::try_from(Key::F1 as i32 + number - 1).ok().map(|key| (key, '\0'));
            }
            let mut chars = name.chars();
            let (Some(c), None) = (chars.next(), chars.next()) else { return None };
            let key = match c {
                'a'..='z' => Key::try_from(Key::A as i32 + (c as i32 - 'a' as i32)).ok()?,
                '0'..='9' => Key::try_from(Key::Digit0 as i32 + (c as i32 - '0' as i32)).ok()?,
                '-' => Key::Minus,
                '=' => Key::Equal,
                '[' => Key::BracketLeft,
                ']' => Key::BracketRight,
                '\\' => Key::Backslash,
                ';' => Key::Semicolon,
                '\'' => Key::Quote,
                ',' => Key::Comma,
                '.' => Key::Period,
                '/' => Key::Slash,
                '`' => Key::Backquote,
                _ => Key::Unidentified,
            };
            return Some((key, c));
        }
    };
    Some((named, '\0'))
}

#[cfg(test)]
mod tests {
    use libghostty_vt::Terminal;

    use super::*;

    const NONE: Modifiers = Modifiers { control: false, alt: false, shift: false, platform: false, function: false };
    const SHIFT: Modifiers = Modifiers { shift: true, ..NONE };
    const COMMAND: Modifiers = Modifiers { platform: true, ..NONE };
    const CONTROL: Modifiers = Modifiers { control: true, ..NONE };
    const BOTH: Modifiers = Modifiers { control: true, shift: true, ..NONE };

    #[test]
    fn a_program_gets_its_chords_and_the_app_keeps_its_own() {
        for (key, modifiers) in [("enter", SHIFT), ("i", CONTROL), ("pageup", NONE), ("insert", NONE), ("c", CONTROL), ("v", CONTROL)] {
            assert_eq!(own(key, modifiers, true), None, "{key}");
            assert_eq!(own(key, modifiers, false), None, "{key}");
        }
        for mac in [true, false] {
            assert_eq!(own("insert", SHIFT, mac), Some(Own::Paste));
            assert_eq!(own("insert", CONTROL, mac), Some(Own::Copy));
            assert_eq!(own("pageup", SHIFT, mac), Some(Own::PageUp));
            assert_eq!(own("pagedown", SHIFT, mac), Some(Own::PageDown));
            assert_eq!(own("k", COMMAND, mac), Some(Own::Other));
        }
        let ours = [("home", Own::Top), ("end", Own::Bottom), ("f", Own::Find), ("a", Own::SelectAll), ("c", Own::Copy), ("v", Own::Paste)];
        for (key, own_key) in ours {
            assert_eq!(own(key, COMMAND, true), Some(own_key), "{key}");
            assert_eq!(own(key, BOTH, false), Some(own_key), "{key}");
        }
        assert_eq!(own("f", Modifiers { shift: true, ..COMMAND }, true), Some(Own::Other));
        assert_eq!(own("v", BOTH, true), None, "on a Mac the program gets Ctrl+Shift+V");
        assert_eq!(own("a", Modifiers { alt: true, ..COMMAND }, true), Some(Own::Other));
    }

    fn typed(keys: &mut Keys, vt: &Terminal<'static>, stroke: &'static str, text: Option<&'static str>) -> Typed {
        let mut keystroke = Keystroke::parse(stroke).unwrap();
        keystroke.key_char = text.map(Into::into);
        keys.press(&KeyDownEvent { keystroke, is_held: false, prefer_character_input: false }, vt)
    }

    #[test]
    fn keys_reach_the_program_as_it_asked_for_them() {
        let (mut keys, mut vt) = (Keys::new(), Terminal::new(20, 4).unwrap());
        assert_eq!(typed(&mut keys, &vt, "a", Some("a")), Typed::Compose);
        assert_eq!(typed(&mut keys, &vt, "alt-e", Some("")), Typed::Compose);
        assert_eq!(typed(&mut keys, &vt, "ctrl-c", None), Typed::Send(vec![3]));
        for (stroke, byte) in [("ctrl-i", 9), ("ctrl-m", 13), ("ctrl-[", 27), ("ctrl-h", 8)] {
            assert_eq!(typed(&mut keys, &vt, stroke, None), Typed::Send(vec![byte]), "{stroke}");
        }
        assert_eq!(typed(&mut keys, &vt, "up", None), Typed::Send(b"\x1b[A".into()));
        assert_eq!(typed(&mut keys, &vt, "shift-tab", None), Typed::Send(b"\x1b[Z".into()));
        assert_eq!(typed(&mut keys, &vt, "shift-enter", None), Typed::Send(b"\r".into()));
        assert_eq!(typed(&mut keys, &vt, "alt-enter", None), Typed::Send(b"\x1b\r".into()));
        vt.vt_write(b"\x1b[?1h\x1b[>1u");
        assert_eq!(typed(&mut keys, &vt, "shift-enter", None), Typed::Send(b"\x1b[13;2u".into()));
        assert_eq!(typed(&mut keys, &vt, "shift-enter", Some("\n")), Typed::Send(b"\x1b[13;2u".into()));
        assert_eq!(typed(&mut keys, &vt, "ctrl-i", None), Typed::Send(b"\x1b[105;5u".into()));
    }

    #[test]
    fn keys_map_to_ghostty_keys() {
        assert_eq!(key_of("a"), Some((Key::A, 'a')));
        assert_eq!(key_of("7"), Some((Key::Digit7, '7')));
        assert_eq!(key_of("f5"), Some((Key::F5, '\0')));
        assert_eq!(key_of("enter"), Some((Key::Enter, '\0')));
        assert_eq!(key_of("shift"), None);
    }
}
