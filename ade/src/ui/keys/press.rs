//! A key press as the keymap reads it: which key it is by its place on the keyboard, as the web's `code`, so that an
//! option, a shift or another layout's letter does not move a command. gpui's keystroke names the typed character
//! instead, and says neither that a key is held nor that an input method composes, so on macOS the press comes from the
//! event itself; elsewhere it is read back from the keystroke over a US layout.

use std::cell::Cell;

use gpui_kit::Keystroke;

use super::rules::{Stroke, dash_key, is_function_key, is_named};

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Press {
    /// The key's place in the file's names, that of a US keyboard: `b`, `]`, `up`, `numpad1`.
    pub place: String,
    /// The character it types, in lower case, or its place's name when it types none.
    pub typed: String,
    pub ctrl: bool,
    pub alt: bool,
    pub shift: bool,
    pub meta: bool,
    /// The key is held and this is not its first press.
    pub held: bool,
    /// The key goes to an input method's composition, as a Japanese or Chinese candidate, and so to no shortcut.
    pub composing: bool,
}

/// The symbols of a US keyboard and what shift makes of each, digits last.
const PLAIN: &str = "`-=[]\\;',./1234567890";
const SHIFTED: &str = "~_+{}|:\"<>?!@#$%^&*()";

fn shifted(key: &str) -> Option<&'static str> {
    let at = PLAIN.find(key).filter(|_| key.len() == 1)?;
    SHIFTED.get(at..at + 1)
}

fn unshifted(key: &str) -> Option<&'static str> {
    let at = SHIFTED.find(key).filter(|_| key.len() == 1)?;
    PLAIN.get(at..at + 1)
}

/// Whether the key has a place of its own on a US keyboard. One without, such as `~` or `ł`, is matched by what it types.
fn has_place(key: &str) -> bool {
    is_named(key) || key.len() == 1 && (key.as_bytes()[0].is_ascii_alphanumeric() || PLAIN.contains(key))
}

impl Press {
    /// The press `keystroke` reads as on a US keyboard.
    pub fn of(keystroke: &Keystroke) -> Press {
        let modifiers = keystroke.modifiers;
        let key = keystroke.key.to_lowercase();
        // gpui drops shift where it changed the symbol: cmd-shift-] arrives as cmd-}.
        let (place, shift) = unshifted(&key).map_or((key.as_str(), modifiers.shift), |plain| (plain, true));
        let typed = if shift { shifted(place).unwrap_or(&key) } else { &key };
        Press { place: place.into(), typed: typed.into(), ctrl: modifiers.control, alt: modifiers.alt, shift, meta: modifiers.platform, held: false, composing: false }
    }

    /// The main block's key for a digit of the numpad.
    fn main_place(&self) -> &str {
        self.place.strip_prefix("numpad").filter(|digit| digit.len() == 1).unwrap_or(&self.place)
    }

    pub fn matches(&self, stroke: &Stroke) -> bool {
        if (self.ctrl, self.alt, self.meta) != (stroke.ctrl, stroke.alt, stroke.meta) {
            return false;
        }
        if has_place(&stroke.key) {
            return self.shift == stroke.shift && (self.place == stroke.key || self.main_place() == stroke.key);
        }
        // A shifted symbol such as `~` names its own shift.
        self.typed == stroke.key && (self.shift == stroke.shift || self.shift && !stroke.key.chars().all(char::is_alphabetic))
    }

    /// Exactly control and the key are down.
    pub fn is_ctrl(&self, key: &str) -> bool {
        self.ctrl && !self.alt && !self.shift && !self.meta && self.place == key
    }

    /// Exactly the platform's command key and the key are down.
    pub fn is_mod(&self, key: &str, shift: bool, mac: bool) -> bool {
        (self.ctrl, self.meta) == (!mac, mac) && !self.alt && self.shift == shift && self.place == key
    }

    /// Whether the press leaves the keys that type and move to the focused text field, list or button.
    pub fn is_chord(&self) -> bool {
        self.ctrl || self.meta || self.place == "escape" || is_function_key(&self.place)
    }

    /// The press as `keybindings.json` writes it, such as `cmd-shift-u`, in the order and names of 0.1.138.
    pub fn recorded(&self) -> String {
        let platform = if cfg!(target_os = "macos") {
            "cmd"
        } else if cfg!(target_os = "windows") {
            "win"
        } else {
            "super"
        };
        dash_key(&Stroke { key: self.main_place().into(), ctrl: self.ctrl, alt: self.alt, shift: self.shift, meta: self.meta }, platform)
    }
}

thread_local! {
    /// The key event under way as macOS sent it, with its time, until the keymap hears it.
    static HEARD: Cell<Option<(f64, Press)>> = const { Cell::new(None) };
    /// The time of the last key event the keymap knew and left to the view.
    static LEFT: Cell<f64> = const { Cell::new(0.) };
}

/// The press being dispatched as `keystroke`.
pub fn current(keystroke: &Keystroke) -> Press {
    // Taken, so that a keystroke an action sends itself while this event lasts is read as what it is.
    HEARD.take().filter(|(time, _)| *time == event_time()).map_or_else(|| Press::of(keystroke), |(_, press)| press)
}

/// The time of the event the app is handling.
fn event_time() -> f64 {
    #[cfg(all(target_os = "macos", not(test)))]
    return mac::event_time();
    #[cfg(not(all(target_os = "macos", not(test))))]
    0.
}

/// The next keystroke of a test comes from this press.
#[cfg(test)]
pub fn next(press: Press) {
    HEARD.set(Some((0., press)));
}

/// `send` dispatches a keystroke of the end to end tests, which comes from this press.
#[cfg(feature = "driver")]
pub fn sent(press: Press, send: impl FnOnce()) {
    HEARD.set(Some((event_time(), press)));
    send();
    HEARD.take();
}

/// The keymap knows the key under way and left it to the view: the application menu, which macOS asks last and which
/// shows the same key, must not run it either.
pub fn leave() {
    LEFT.set(event_time());
}

/// Whether the menu's action comes from a key press that was `leave`d.
pub fn was_left() -> bool {
    LEFT.get() > 0. && LEFT.get() == event_time()
}

/// Listens for key events from now on, for as long as the app runs.
pub fn listen() {
    #[cfg(all(target_os = "macos", not(test)))]
    mac::listen();
}

#[cfg(target_os = "macos")]
#[cfg_attr(test, allow(dead_code))]
mod mac {
    use block2::RcBlock;

    use objc2::runtime::AnyObject;
    use objc2::{class, msg_send, sel};
    use objc2_app_kit::{NSApplication, NSEvent, NSEventModifierFlags};
    use objc2_foundation::MainThreadMarker;

    use super::{HEARD, Press};

    const KEY_DOWN: u64 = 1 << 10;

    pub fn event_time() -> f64 {
        let app = MainThreadMarker::new().map(NSApplication::sharedApplication);
        app.and_then(|app| app.currentEvent()).map_or(-1., |event| event.timestamp())
    }

    pub fn listen() {
        let monitor = RcBlock::new(|event: *mut AnyObject| -> *mut AnyObject {
            // SAFETY: the local monitor only receives NSEvent instances, of type keyDown.
            let key = unsafe { &*event.cast::<NSEvent>() };
            HEARD.set(press(key).map(|press| (key.timestamp(), press)));
            event
        });
        // SAFETY: installed once on the main thread. AppKit copies the block, keeping it for the process lifetime. The
        // unmodified event still reaches its original view.
        let _: *mut AnyObject = unsafe { msg_send![class!(NSEvent), addLocalMonitorForEventsMatchingMask: KEY_DOWN, handler: &*monitor] };
    }

    fn press(event: &NSEvent) -> Option<Press> {
        let place = place(event.keyCode())?;
        let flags = event.modifierFlags();
        let held = |flag| flags.contains(flag);
        let (ctrl, meta) = (held(NSEventModifierFlags::Control), held(NSEventModifierFlags::Command));
        // Control types a control character, and command another layout's letter.
        let typed = if ctrl || meta { event.charactersIgnoringModifiers() } else { event.characters() };
        let typed = typed.map(|typed| typed.to_string().to_lowercase()).filter(|typed| !typed.contains(|c: char| c.is_control() || ('\u{f700}'..='\u{f8ff}').contains(&c)));
        Some(Press {
            typed: typed.filter(|typed| !typed.trim().is_empty()).unwrap_or_else(|| place.into()),
            place: place.into(),
            ctrl,
            alt: held(NSEventModifierFlags::Option),
            shift: held(NSEventModifierFlags::Shift),
            meta,
            held: event.isARepeat(),
            composing: composing(),
        })
    }

    /// Whether the focused view has text an input method composes. Asked before gpui hears the event: its view answers
    /// through the app, which is not free while the event is dispatched.
    fn composing() -> bool {
        let window = MainThreadMarker::new().map(NSApplication::sharedApplication).and_then(|app| app.keyWindow());
        let Some(view) = window.and_then(|window| window.firstResponder()) else { return false };
        // SAFETY: a responder that has the selector is a text input client, whose answer is a BOOL.
        unsafe {
            let knows: bool = msg_send![&*view, respondsToSelector: sel!(hasMarkedText)];
            knows && msg_send![&*view, hasMarkedText]
        }
    }

    /// The key at a virtual key code (`Carbon/HIToolbox/Events.h`), which names a place whatever the layout.
    fn place(code: u16) -> Option<&'static str> {
        const MAIN: [&str; 54] = [
            "a",
            "s",
            "d",
            "f",
            "h",
            "g",
            "z",
            "x",
            "c",
            "v",
            "",
            "b",
            "q",
            "w",
            "e",
            "r",
            "y",
            "t",
            "1",
            "2",
            "3",
            "4",
            "6",
            "5",
            "=",
            "9",
            "7",
            "-",
            "8",
            "0",
            "]",
            "o",
            "u",
            "[",
            "i",
            "p",
            "enter",
            "l",
            "j",
            "'",
            "k",
            ";",
            "\\",
            ",",
            "/",
            "n",
            "m",
            ".",
            "tab",
            "space",
            "`",
            "backspace",
            "",
            "escape",
        ];
        let name = match code {
            0..=53 => MAIN[usize::from(code)],
            64 => "f17",
            69 => "numpadadd",
            76 => "enter",
            78 => "numpadsubtract",
            79 => "f18",
            80 => "f19",
            82 => "numpad0",
            83 => "numpad1",
            84 => "numpad2",
            85 => "numpad3",
            86 => "numpad4",
            87 => "numpad5",
            88 => "numpad6",
            89 => "numpad7",
            90 => "f20",
            91 => "numpad8",
            92 => "numpad9",
            96 => "f5",
            97 => "f6",
            98 => "f7",
            99 => "f3",
            100 => "f8",
            101 => "f9",
            103 => "f11",
            105 => "f13",
            106 => "f16",
            107 => "f14",
            109 => "f10",
            111 => "f12",
            113 => "f15",
            114 => "insert",
            115 => "home",
            116 => "pageup",
            117 => "delete",
            118 => "f4",
            119 => "end",
            120 => "f2",
            121 => "pagedown",
            122 => "f1",
            123 => "left",
            124 => "right",
            125 => "down",
            126 => "up",
            _ => "",
        };
        (!name.is_empty()).then_some(name)
    }

    #[cfg(test)]
    #[test]
    fn a_key_code_names_a_place_of_the_us_keyboard() {
        let named =
            [(0, "a"), (11, "b"), (24, "="), (27, "-"), (30, "]"), (33, "["), (42, "\\"), (43, ","), (47, "."), (48, "tab"), (50, "`"), (53, "escape"), (83, "numpad1"), (122, "f1"), (126, "up")];
        for (code, name) in named {
            assert_eq!(place(code), Some(name), "{code}");
        }
        assert_eq!((place(10), place(52), place(63)), (None, None, None));
    }
}

#[cfg(test)]
mod tests {
    use super::super::rules::parse_key;
    use super::*;

    /// A press by its place and what it types, with `ctrl alt shift meta` held as named.
    fn press(place: &str, typed: &str, held: &str) -> Press {
        let held: Vec<&str> = held.split(' ').collect();
        Press { place: place.into(), typed: typed.into(), ctrl: held.contains(&"ctrl"), alt: held.contains(&"alt"), shift: held.contains(&"shift"), meta: held.contains(&"meta"), ..Press::default() }
    }

    fn matches(press: &Press, key: &str) -> bool {
        press.matches(&parse_key(key, false).unwrap())
    }

    #[test]
    fn a_stroke_matches_the_key_under_the_finger_with_exactly_its_modifiers() {
        assert!(matches(&press("]", "}", "meta shift"), "cmd-shift-]"));
        assert!(!matches(&press("]", "]", "meta"), "cmd-shift-]"));
        assert!(!matches(&press("]", "}", "meta shift alt"), "cmd-shift-]"));
        // Option changes the typed character on macOS, not the key.
        assert!(matches(&press("b", "∫", "ctrl alt"), "ctrl-alt-b"));
        assert!(!matches(&press("b", "b", "ctrl alt"), "ctrl-b"));
        assert!(matches(&press("`", "~", "ctrl shift"), "ctrl-~"));
        assert!(matches(&press("]", "}", "ctrl shift"), "ctrl+}"));
        assert!(matches(&press("f6", "f6", "shift"), "shift-f6"));
        assert!(matches(&press("tab", "tab", "ctrl"), "ctrl-tab"));
        // A Polish or German layout types another letter on the place; the place still counts.
        assert!(matches(&press("y", "z", "ctrl"), "ctrl-y") && matches(&press("\\", "#", "ctrl"), "ctrl-\\"));
        // A letter with no place of its own goes by what it types, with its shift.
        assert!(matches(&press(";", "ł", "ctrl"), "ctrl-ł") && !matches(&press(";", "ł", "ctrl shift"), "ctrl-ł"));
    }

    #[test]
    fn the_numpads_digits_press_a_digits_key() {
        assert!(matches(&press("numpad1", "1", "ctrl"), "ctrl-1") && !matches(&press("numpad1", "1", ""), "ctrl-1"));
        assert!(matches(&press("numpad0", "0", "ctrl"), "ctrl-0") && matches(&press("numpad0", "0", "ctrl"), "ctrl-numpad0"));
        assert!(matches(&press("numpadadd", "+", "ctrl"), "ctrl-numpadadd") && matches(&press("numpadadd", "+", "ctrl"), "ctrl-+"));
    }

    #[test]
    fn a_keystroke_of_gpui_reads_as_a_press_of_a_us_keyboard() {
        let of = |text: &'static str| Press::of(&Keystroke::parse(text).unwrap());
        assert_eq!(of("ctrl-shift-]"), press("]", "}", "ctrl shift"));
        // How macOS and Linux send the same press.
        assert_eq!(of("ctrl-}"), press("]", "}", "ctrl shift"));
        assert_eq!(of("ctrl-shift-1"), press("1", "!", "ctrl shift"));
        assert_eq!(of("alt-up"), press("up", "up", "alt"));
        assert_eq!(of("ctrl--"), press("-", "-", "ctrl"));
    }

    #[test]
    fn the_recorder_writes_a_key_as_keybindings_json_does() {
        let platform = if cfg!(target_os = "macos") {
            "cmd"
        } else if cfg!(windows) {
            "win"
        } else {
            "super"
        };
        assert_eq!(press("u", "u", "ctrl shift").recorded(), "ctrl-shift-u");
        assert_eq!(press("]", "]", "meta").recorded(), format!("{platform}-]"));
        assert_eq!(press("u", "u", "ctrl alt shift meta").recorded(), format!("ctrl-alt-{platform}-shift-u"));
        assert_eq!(press("pagedown", "pagedown", "ctrl").recorded(), "ctrl-pagedown");
        assert_eq!(press("numpad1", "1", "ctrl").recorded(), "ctrl-1");
        assert_eq!(press("numpadadd", "+", "ctrl").recorded(), "ctrl-numpadadd");
        assert_eq!(press("-", "-", "ctrl").recorded(), "ctrl--");
    }
}
