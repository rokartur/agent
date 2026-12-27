//! The tab's keys, its zoom levels, and when a crashed page is started again (`browser-keys.ts`, `browser-recovery.ts`,
//! after T3 Code; license in web/public/licenses/t3-code-MIT.txt).

use std::time::{Duration, Instant};

use gpui_kit::{Keystroke, MouseButton, NavigationDirection};
use serde::Deserialize;

/// Chromium's zoom levels.
pub const ZOOM_LEVELS: [f64; 17] = [0.25, 0.33, 0.5, 0.67, 0.75, 0.8, 0.9, 1., 1.1, 1.25, 1.5, 1.75, 2., 2.5, 3., 4., 5.];
/// How long the zoom shows after it changes.
pub const ZOOM_SHOWS: Duration = Duration::from_millis(1500);

/// The level one step in or out of `current`, which may sit between two.
pub fn step_zoom(current: f64, larger: bool) -> f64 {
    if larger {
        ZOOM_LEVELS.into_iter().find(|level| *level > current + 0.001).unwrap_or(5.)
    } else {
        ZOOM_LEVELS.into_iter().rev().find(|level| *level < current - 0.001).unwrap_or(0.25)
    }
}

pub fn zoom_label(zoom: f64) -> String {
    format!("{}%", (zoom * 100.).round())
}

/// A key the page reported while it had the keyboard: the tab's own commands, or one of the window's.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Key {
    Find,
    Address,
    Reload,
    HardReload,
    ZoomIn,
    ZoomOut,
    ZoomReset,
    Toggle,
    Back,
    Forward,
    FocusNext,
    FocusPrevious,
}

/// The tab's command of a key pressed on its controls: Command on macOS, Ctrl elsewhere.
pub fn key_of(stroke: &Keystroke, mac: bool) -> Option<Key> {
    let modifiers = stroke.modifiers;
    let command = if mac { modifiers.platform && !modifiers.control } else { modifiers.control && !modifiers.platform };
    if !command || modifiers.alt {
        return None;
    }
    match (stroke.key.as_str(), modifiers.shift) {
        ("r", true) => Some(Key::HardReload),
        ("r", false) => Some(Key::Reload),
        ("=" | "+", _) => Some(Key::ZoomIn),
        ("-" | "_", _) => Some(Key::ZoomOut),
        ("f", false) => Some(Key::Find),
        ("l", false) => Some(Key::Address),
        ("0", false) => Some(Key::ZoomReset),
        _ => None,
    }
}

/// Where a mouse's thumb button steps the page's history. Over the page the engine does it, over the tab's own controls
/// the window gets the press. True is back.
pub fn thumb(button: MouseButton) -> Option<bool> {
    match button {
        MouseButton::Navigate(NavigationDirection::Back) => Some(true),
        MouseButton::Navigate(NavigationDirection::Forward) => Some(false),
        _ => None,
    }
}

/// The window's key a page reported, as the user pressed it: the window never saw it, the page had the keyboard.
pub fn window_key(key: Key, mac: bool) -> Option<&'static str> {
    Some(match (key, mac) {
        (Key::Toggle, true) => "cmd-shift-j",
        (Key::Toggle, false) => "ctrl-shift-j",
        (Key::Back, true) => "cmd-[",
        (Key::Back, false) => "ctrl-[",
        (Key::Forward, true) => "cmd-]",
        (Key::Forward, false) => "ctrl-]",
        (Key::FocusNext, _) => "f6",
        (Key::FocusPrevious, _) => "shift-f6",
        _ => return None,
    })
}

const RECOVERY_WINDOW: Duration = Duration::from_secs(30);
const RECOVERY_ATTEMPTS: u32 = 3;
const RECOVERY_DELAY: Duration = Duration::from_millis(250);

/// The restarts of a page whose process ended: after a quarter of a second, then half, then one, at most three in thirty
/// seconds. After that the tab says what happened and waits for the user.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Recovery {
    attempts: u32,
    since: Option<Instant>,
}

impl Recovery {
    /// How long to wait before the page starts again, None once it crashed too often.
    pub fn crashed(&mut self, now: Instant) -> Option<Duration> {
        if self.since.is_none_or(|since| now - since >= RECOVERY_WINDOW) {
            *self = Recovery { attempts: 0, since: Some(now) };
        }
        if self.attempts >= RECOVERY_ATTEMPTS {
            return None;
        }
        self.attempts += 1;
        Some(RECOVERY_DELAY * 2u32.pow(self.attempts - 1))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_zoom_steps_through_chromiums_levels_and_stops_at_their_ends() {
        for (from, larger, to) in [(1., true, 1.1), (1., false, 0.9), (1.2, true, 1.25), (1.2, false, 1.1), (5., true, 5.), (0.25, false, 0.25)] {
            assert_eq!(step_zoom(from, larger), to);
        }
        assert_eq!((zoom_label(1.25).as_str(), zoom_label(0.33).as_str()), ("125%", "33%"));
    }

    #[test]
    fn the_tab_knows_its_keys_and_leaves_the_windows() {
        let of = |stroke: &'static str, mac| key_of(&Keystroke::parse(stroke).unwrap(), mac);
        for (stroke, key) in [
            ("cmd-f", Key::Find),
            ("cmd-l", Key::Address),
            ("cmd-r", Key::Reload),
            ("cmd-shift-r", Key::HardReload),
            ("cmd-=", Key::ZoomIn),
            ("cmd-shift-+", Key::ZoomIn),
            ("cmd--", Key::ZoomOut),
            ("cmd-0", Key::ZoomReset),
        ] {
            assert_eq!(of(stroke, true), Some(key), "{stroke}");
        }
        assert_eq!(of("ctrl-f", false), Some(Key::Find));
        for (stroke, mac) in [("cmd-f", false), ("ctrl-f", true), ("f", true), ("cmd-alt-f", true), ("cmd-shift-f", true), ("cmd-shift-j", true), ("cmd-[", true), ("cmd-q", true)] {
            assert_eq!(of(stroke, mac), None, "{stroke}");
        }
        let windows = [Key::Toggle, Key::Back, Key::Forward, Key::FocusNext, Key::FocusPrevious];
        assert!(windows.into_iter().all(|key| window_key(key, true).is_some_and(|stroke| Keystroke::parse(stroke).is_ok())));
        assert_eq!(window_key(Key::Reload, true), None);
    }

    #[test]
    fn a_crashed_page_starts_again_three_times_in_thirty_seconds() {
        let (start, mut recovery) = (Instant::now(), Recovery::default());
        let millis = |millis| Some(Duration::from_millis(millis));
        let delays: Vec<_> = (0..5).map(|crash| recovery.crashed(start + Duration::from_secs(crash * 2))).collect();
        assert_eq!(delays, [millis(250), millis(500), millis(1000), None, None]);
        assert_eq!(recovery.crashed(start + Duration::from_millis(29_999)), None);
        assert_eq!(recovery.crashed(start + RECOVERY_WINDOW), millis(250));
    }
}
