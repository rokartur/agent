//! Whether the user of an attached terminal asked their computer to hold animations still.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc;
use std::time::Duration;

/// Attaching waits at most this long for the system's answer.
const SYSTEM_TIMEOUT: Duration = Duration::from_millis(100);
/// Whether a read of the system's setting has not ended yet.
static READING: AtomicBool = AtomicBool::new(false);

/// The preference of the computer this terminal runs on: `REDUCE_MOTION`, then `PREFERS_REDUCED_MOTION`, then the
/// system's own setting. Over ssh this computer's setting is not the one of the person watching, so it does not count.
pub fn preferred() -> bool {
    preferred_by(|name| std::env::var(name).ok(), || within(SYSTEM_TIMEOUT, &READING, system))
}

fn preferred_by(env: impl Fn(&str) -> Option<String>, system: impl FnOnce() -> bool) -> bool {
    let asked = [env("REDUCE_MOTION"), env("PREFERS_REDUCED_MOTION")];
    asked.iter().flatten().find_map(|value| flag(value)).unwrap_or_else(|| env("SSH_CONNECTION").is_none() && env("SSH_TTY").is_none() && system())
}

/// A switch in an environment variable; None for an empty or unknown value. Trimmed, since `set X=1 && agent` in cmd
/// leaves the space in the value.
pub fn flag(value: &str) -> Option<bool> {
    match value.trim().to_ascii_lowercase().as_str() {
        "1" | "true" | "yes" | "on" | "reduce" => Some(true),
        "0" | "false" | "no" | "off" | "no-preference" => Some(false),
        _ => None,
    }
}

/// What `read` answers, or false once `limit` passes: a home on a dead network mount must not hold up the session.
/// While such a read hangs in `reading`, a reconnect starts no second one.
fn within(limit: Duration, reading: &'static AtomicBool, read: impl FnOnce() -> bool + Send + 'static) -> bool {
    if reading.swap(true, Ordering::Relaxed) {
        return false;
    }
    let (answer, answered) = mpsc::channel();
    let reader = std::thread::Builder::new().spawn(move || {
        let still = read();
        reading.store(false, Ordering::Relaxed);
        answer.send(still)
    });
    if reader.is_err() {
        reading.store(false, Ordering::Relaxed);
    }
    reader.is_ok() && answered.recv_timeout(limit).unwrap_or(false)
}

/// System Settings → Accessibility → Display → Reduce motion.
#[cfg(target_os = "macos")]
fn system() -> bool {
    use std::ffi::{c_char, c_void};
    const UTF8: u32 = 0x0800_0100;
    #[link(name = "CoreFoundation", kind = "framework")]
    unsafe extern "C" {
        fn CFStringCreateWithCString(allocator: *const c_void, text: *const c_char, encoding: u32) -> *const c_void;
        fn CFPreferencesGetAppBooleanValue(key: *const c_void, app: *const c_void, exists: *mut u8) -> u8;
        fn CFRelease(object: *const c_void);
    }
    let mut exists = 0;
    // SAFETY: both names are NUL-terminated, checked for null and released once after their last use; `exists` outlives the call.
    unsafe {
        let key = CFStringCreateWithCString(std::ptr::null(), c"reduceMotion".as_ptr(), UTF8);
        let app = CFStringCreateWithCString(std::ptr::null(), c"com.apple.universalaccess".as_ptr(), UTF8);
        let reduced = !key.is_null() && !app.is_null() && CFPreferencesGetAppBooleanValue(key, app, &mut exists) != 0;
        for name in [key, app] {
            if !name.is_null() {
                CFRelease(name);
            }
        }
        reduced
    }
}

/// Settings → Accessibility → Visual effects → Animation effects.
#[cfg(windows)]
fn system() -> bool {
    const SPI_GETCLIENTAREAANIMATION: u32 = 0x1042;
    #[link(name = "user32")]
    unsafe extern "system" {
        fn SystemParametersInfoW(action: u32, param: u32, value: *mut std::ffi::c_void, flags: u32) -> i32;
    }
    let mut animated: i32 = 1;
    // SAFETY: this action writes one BOOL to `value`, which outlives the call.
    let read = unsafe { SystemParametersInfoW(SPI_GETCLIENTAREAANIMATION, 0, (&raw mut animated).cast(), 0) };
    read != 0 && animated == 0
}

/// GNOME, GTK and KDE keep the switch in files, so no D-Bus is needed, which a headless machine does not run.
#[cfg(all(unix, not(target_os = "macos")))]
fn system() -> bool {
    let config = std::env::var_os("XDG_CONFIG_HOME").map(std::path::PathBuf::from).filter(|dir| dir.is_absolute());
    let Some(config) = config.or_else(|| crate::home().ok().map(|home| home.join(".config"))) else { return false };
    still_desktop(|file| std::fs::read(config.join(file)).unwrap_or_default())
}

/// `read` returns a file of the desktop's config directory, empty when there is none.
#[cfg(any(test, all(unix, not(target_os = "macos"))))]
fn still_desktop(read: impl Fn(&str) -> Vec<u8>) -> bool {
    let value = |file: &str, section: &str, key: &str| ini_value(&String::from_utf8_lossy(&read(file)), section, key);
    dconf_bool(&read("dconf/user"), "/org/gnome/desktop/interface/enable-animations") == Some(false)
        || ["gtk-4.0/settings.ini", "gtk-3.0/settings.ini"].iter().any(|file| value(file, "Settings", "gtk-enable-animations").and_then(|on| flag(&on)) == Some(false))
        || value("kdeglobals", "KDE", "AnimationDurationFactor").and_then(|factor| factor.parse::<f64>().ok()) == Some(0.0)
}

#[cfg(any(test, all(unix, not(target_os = "macos"))))]
fn ini_value(text: &str, section: &str, key: &str) -> Option<String> {
    let lines = text.lines().map(str::trim).skip_while(|line| line.strip_prefix('[').and_then(|line| line.strip_suffix(']')) != Some(section)).skip(1);
    lines.take_while(|line| !line.starts_with('[')).filter_map(|line| line.split_once('=')).find(|(name, _)| name.trim() == key).map(|(_, value)| value.trim().to_string())
}

/// The boolean at `path` in a dconf database, which is a GVDB file: a header pointing at a hash table, whose items
/// each hold the last part of their path and the index of the item with the part before it.
#[cfg(any(test, all(unix, not(target_os = "macos"))))]
fn dconf_bool(file: &[u8], path: &str) -> Option<bool> {
    const ITEM: usize = 24;
    let word = |at: usize| Some(u32::from_le_bytes(file.get(at..at.checked_add(4)?)?.try_into().ok()?) as usize);
    if !file.starts_with(b"GVariant") {
        return None;
    }
    let (table, end) = (word(16)?, word(20)?.min(file.len()));
    // Between the table's two counts and its items: the bloom filter, with its shift in the count's top bits, and the buckets.
    let items = table + 8 + 4 * ((word(table)? & 0x07ff_ffff) + word(table + 4)?);
    let named = |mut item: usize| {
        let mut rest = path.as_bytes();
        loop {
            let at = items + item * ITEM;
            let (key, length) = (word(at + 8)?, word(at + 12)? & 0xffff);
            // An empty key would let a broken file loop here.
            rest = rest.strip_suffix(file.get(key..key + length).filter(|key| !key.is_empty())?)?;
            item = word(at + 4)?;
            if item == u32::MAX as usize {
                return rest.is_empty().then_some(());
            }
        }
    };
    let found = (0..end.saturating_sub(items) / ITEM).find(|item| file[items + item * ITEM + 14] == b'v' && named(*item).is_some())?;
    let value = items + found * ITEM + 16;
    // A boxed boolean: the value, a zero, then its type.
    match file.get(word(value)?..word(value + 4)?)? {
        [on, 0, b'b'] => Some(*on != 0),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A `~/.config/dconf/user` of Ubuntu 24.04 with `enable-animations` false among other keys.
    const DCONF_STILL: &str = "R1ZhcmlhbnQAAAAAAAAAABgAAABwAQAAAAAAKAwAAAAAAAAAAAAAAAAAAAABAAAAAQAAAAEAAAACAAAABAAAAAcAAAALAAAADAAAAAwAAACaNUbiBwAAAHABAAANAEwAgAEAAIQBAAA5xTtPCwAAAIQBAAAKAEwAkAEAAJgBAACaR7eWAQAAAJgBAAAMAHYAqAEAALYBAAAyUoPcAAAAALYBAAAVAHYA0AEAANMBAAA3LHCcCgAAANMBAAAGAEwA3AEAAOABAABLUJALCQAAAOABAAAEAEwA5AEAAOgBAACPs3UqBAAAAOgBAAABAHYA8AEAAPsBAAAE7DM1CwAAAPsBAAAFAEwAAAIAAAQCAADAf18+AQAAAAQCAAARAHYAGAIAABsCAADUtQIA/////xsCAAABAEwAHAIAACACAACwtyQwBQAAACACAAAGAEwAKAIAADACAAC5iP3aCgAAADACAAAIAEwAOAIAAEACAABhcHBsaWNhdGlvbnMvAAAAAwAAAGludGVyZmFjZS8AAAIAAAAIAAAAY29sb3Itc2NoZW1lAAAAAHByZWZlci1kYXJrAABzc2NyZWVuLXJlYWRlci1lbmFibGVkAAAAAAABAGJzaGVsbC8AAAAGAAAAb3JnLwoAAAB4AAAAAAAAAAEAAAACAAAAAGFpYTExeS8AAAAAZW5hYmxlLWFuaW1hdGlvbnMAAAAAAGIvBQAAAGdub21lLwAACwAAAAQAAABkZXNrdG9wLwcAAAABAAAA";
    const ANIMATIONS: &str = "/org/gnome/desktop/interface/enable-animations";

    #[test]
    fn a_variable_decides_before_the_system_and_ssh_leaves_the_system_out() {
        let asked = |vars: &[(&str, &str)], system: bool| {
            let vars: Vec<(String, String)> = vars.iter().map(|(name, value)| (name.to_string(), value.to_string())).collect();
            preferred_by(|name| vars.iter().find(|(known, _)| known == name).map(|(_, value)| value.clone()), || system)
        };
        assert!(asked(&[], true) && !asked(&[], false));
        assert!(asked(&[("REDUCE_MOTION", "1")], false));
        assert!(asked(&[("PREFERS_REDUCED_MOTION", "reduce")], false));
        assert!(!asked(&[("REDUCE_MOTION", "0"), ("PREFERS_REDUCED_MOTION", "1")], true));
        assert!(asked(&[("REDUCE_MOTION", "")], true), "an empty variable says nothing");
        assert!(!asked(&[("SSH_CONNECTION", "1 2 3 4")], true));
        assert!(asked(&[("SSH_TTY", "/dev/pts/0"), ("REDUCE_MOTION", "1")], false));
    }

    #[test]
    fn a_flag_reads_the_same_from_every_shell() {
        assert_eq!(["1", "1 ", "TRUE", "on"].map(flag), [Some(true); 4]);
        assert_eq!(["0", "false", " off", "no"].map(flag), [Some(false); 4]);
        assert_eq!(["", " ", "2", "auto"].map(flag), [None; 4]);
    }

    #[test]
    fn a_system_that_does_not_answer_in_time_asks_for_nothing() {
        static READING: AtomicBool = AtomicBool::new(false);
        assert!(within(Duration::from_secs(5), &READING, || true));
        let (hold, held) = mpsc::channel::<()>();
        assert!(!within(Duration::from_millis(10), &READING, move || held.recv().is_err()));
        assert!(!within(Duration::from_secs(5), &READING, || true), "the first read still hangs");
        drop(hold);
    }

    #[test]
    fn a_dconf_database_answers_for_the_animations_key() {
        let mut file = crate::image::unbase64(DCONF_STILL).unwrap();
        assert_eq!(dconf_bool(&file, ANIMATIONS), Some(false));
        assert_eq!(dconf_bool(&file, "/org/gnome/desktop/a11y/applications/screen-reader-enabled"), Some(true));
        assert_eq!(dconf_bool(&file, "/org/gnome/desktop/interface/color-scheme"), None, "not a boolean");
        assert_eq!(dconf_bool(&file, "/gnome/desktop/interface/enable-animations"), None);
        assert!(still_desktop(|name| if name == "dconf/user" { file.clone() } else { Vec::new() }));
        file[0x218] = 1;
        assert_eq!(dconf_bool(&file, ANIMATIONS), Some(true));
        assert!(!still_desktop(|name| if name == "dconf/user" { file.clone() } else { Vec::new() }));
    }

    #[test]
    fn a_broken_dconf_database_neither_panics_nor_hangs() {
        let file = crate::image::unbase64(DCONF_STILL).unwrap();
        for length in 0..file.len() {
            dconf_bool(&file[..length], ANIMATIONS);
        }
        for at in 0..file.len() {
            for byte in [0, 0x7f, 0xff] {
                let mut broken = file.clone();
                broken[at] = byte;
                dconf_bool(&broken, ANIMATIONS);
            }
        }
    }

    #[test]
    fn gtk_and_kde_files_turn_animations_off() {
        let still = |file: &str, text: &str| still_desktop(|name| if name == file { text.as_bytes().to_vec() } else { Vec::new() });
        assert!(still("gtk-3.0/settings.ini", "[Settings]\ngtk-theme-name=Adwaita\ngtk-enable-animations=0\n"));
        assert!(still("gtk-4.0/settings.ini", "[Settings]\r\ngtk-enable-animations = false\r\n"));
        assert!(!still("gtk-3.0/settings.ini", "[Settings]\ngtk-enable-animations=1\n"));
        assert!(!still("gtk-3.0/settings.ini", "[Other]\ngtk-enable-animations=0\n[Settings]\n"));
        assert!(still("kdeglobals", "[General]\nx=1\n\n[KDE]\nAnimationDurationFactor=0\n[Icons]\n"));
        assert!(!still("kdeglobals", "[KDE]\nAnimationDurationFactor=0.5\n[Icons]\nAnimationDurationFactor=0\n"));
        assert!(!still("none", ""));
    }
}
