//! The tab's keys, its zoom levels, and when a crashed page is started again (`browser-keys.ts`, `browser-recovery.ts`,
//! after T3 Code; license in web/public/licenses/t3-code-MIT.txt).

use std::time::{Duration, Instant};

use gpui_kit::Keystroke;
use serde::Deserialize;

/// Chromium's zoom levels.
pub const ZOOM_LEVELS: [f64; 17] = [0.25, 0.33, 0.5, 0.67, 0.75, 0.8, 0.9, 1., 1.1, 1.25, 1.5, 1.75, 2., 2.5, 3., 4., 5.];
/// How long the zoom shows after it changes.
pub const ZOOM_SHOWS: Duration = Duration::from_millis(1500);

/// The level one step in or out of `current`, which may sit between two.
pub fn step_zoom(current: f64, larger: bool) -> f64 {
    if larger { ZOOM_LEVELS.into_iter().find(|level| *level > current + 0.001).unwrap_or(5.) } else { ZOOM_LEVELS.into_iter().rev().find(|level| *level < current - 0.001).unwrap_or(0.25) }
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
