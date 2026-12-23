//! An opt-in pair of physical modifiers, only when another app has focus.
//! The monitor never subscribes to key presses or reads typed characters.
use ade_core::snap::Window;
use std::sync::Mutex;
use std::time::{Duration, Instant};
use tauri::{AppHandle, Emitter};

use super::{Permission, Tools, permissions};

static PENDING: Mutex<Option<(Instant, Result<Window, String>)>> = Mutex::new(None);

/// A physical modifier key: its virtual key code, and its bit in an event's flags (IOKit's IOLLEvent.h).
type Key = (u16, usize);

fn keys(pair: &[String]) -> Result<[Key; 2], String> {
    let key = |name: &str| match name {
        "ShiftLeft" => Some((56, 2)),
        "ShiftRight" => Some((60, 4)),
        "ControlLeft" => Some((59, 1)),
        "ControlRight" => Some((62, 0x2000)),
        "MetaLeft" => Some((55, 8)),
        "MetaRight" => Some((54, 16)),
        "AltLeft" => Some((58, 32)),
        "AltRight" => Some((61, 64)),
        _ => None,
    };
    let [first, second] = pair else { return Err("Choose two modifier keys.".into()) };
    match (key(first), key(second)) {
        (Some(first), Some(second)) if first != second => Ok([first, second]),
        _ => Err("Choose two different modifier keys.".into()),
    }
}

/// Whether the change of the key `changed` completed the pair, with no other modifier held. It keeps nothing between
/// events: a capture brings Agent to the front, and the monitor never hears of the keys released there.
#[cfg(any(test, target_os = "macos"))]
fn triggered(pair: [Key; 2], flags: usize, changed: u16) -> bool {
    flags & 0x207f == pair[0].1 | pair[1].1 && pair.iter().any(|(code, _)| *code == changed)
}

/// The front window of the app `pid`, which macOS names as the active one. A floating utility or a window in a different
/// app must not become the target. The keys went to another app; when macOS names none or Agent all the same, the person
/// hears why no capture comes.
#[cfg(any(test, target_os = "macos"))]
fn target(pid: i32, windows: Vec<Window>) -> Result<Window, String> {
    if pid <= 0 || pid as u32 == std::process::id() {
        return Err("No other application is active. Bring its window to the front and press the shortcut again.".into());
    }
    windows.into_iter().find(|window| window.pid == pid).ok_or_else(|| "No visible window in the active application.".to_string())
}

fn publish(app: &AppHandle, result: Result<Window, String>) {
    *PENDING.lock().unwrap() = Some((Instant::now(), result));
    if app.emit_to("main", "snapshot-ready", ()).is_err() {
        PENDING.lock().unwrap().take();
    }
}

pub(super) fn take() -> Result<Window, String> {
    let (t, window) = PENDING.lock().unwrap().take().ok_or("No pending snapshot.")?;
    if t.elapsed() > Duration::from_secs(5) {
        return Err("The snapshot request expired.".into());
    }
    window
}

pub(super) fn configure(app: AppHandle, pair: Vec<String>) -> Result<(), String> {
    #[cfg(target_os = "macos")]
    mac::remove();
    PENDING.lock().unwrap().take();
    if pair.is_empty() {
        return Ok(());
    }
    let wanted = keys(&pair)?;
    let tools = Tools::read();
    // Tests install no system-wide monitor and never consult the actual desktop, except for one that presses the keys
    // itself: its folder holds `native-shortcut`, and its windows name the process they belong to.
    if let Some(dir) = tools.fake.as_ref().filter(|dir| !dir.join("native-shortcut").exists()) {
        if std::env::args().any(|a| a.starts_with("--remote-debugging-port=")) && std::fs::remove_file(dir.join("snapshot-trigger")).is_ok() {
            publish(&app, tools.windows().into_iter().next().ok_or_else(|| "The window has closed.".to_string()));
        }
        return Ok(());
    }
    let permission = permissions(&tools);
    if permission.screen_recording != Permission::Granted {
        return Err("Allow Screen Recording for Agent before enabling SnapShots.".into());
    }
    if permission.accessibility != Permission::Granted {
        return Err("Allow Accessibility for the global SnapShot shortcut.".into());
    }
    #[cfg(target_os = "macos")]
    return mac::install(app, wanted);
    #[cfg(not(target_os = "macos"))]
    {
        let _ = wanted;
        Err("The global SnapShot shortcut requires macOS.".into())
    }
}

#[cfg(target_os = "macos")]
mod mac {
    use super::*;
    use block2::RcBlock;
    use objc2::{class, msg_send, rc::Retained, runtime::AnyObject};
    use std::cell::RefCell;
    thread_local! {static MONITOR:RefCell<Option<Retained<AnyObject>>>=const{RefCell::new(None)};}

    pub(super) fn remove() {
        MONITOR.with(|monitor| {
            if let Some(token) = monitor.borrow_mut().take() {
                // SAFETY: token was returned by NSEvent in install on this same main thread.
                unsafe {
                    let _: () = msg_send![class!(NSEvent),removeMonitor:&*token];
                }
            }
        });
    }
    pub(super) fn install(app: AppHandle, wanted: [Key; 2]) -> Result<(), String> {
        const FLAGS_CHANGED: u64 = 1 << 12;
        let handler = RcBlock::new(move |event: *mut AnyObject| {
            // SAFETY: AppKit only delivers NSEvent modifier changes on this monitor.
            let (flags, changed): (usize, u16) = unsafe { (msg_send![event, modifierFlags], msg_send![event, keyCode]) };
            if !triggered(wanted, flags, changed) {
                return;
            }
            // SAFETY: NSWorkspace and NSRunningApplication are queried synchronously on the main thread.
            let pid: i32 = unsafe {
                let ws: *mut AnyObject = msg_send![class!(NSWorkspace), sharedWorkspace];
                let current: *mut AnyObject = msg_send![ws, frontmostApplication];
                if current.is_null() { 0 } else { msg_send![current, processIdentifier] }
            };
            publish(&app, target(pid, Tools::read().windows()));
        });
        // SAFETY: addGlobalMonitor accepts a void handler taking a single NSEvent.
        // AppKit copies it. Retain the returned token to remove it on any reconfiguration.
        let token = unsafe {
            let token: *mut AnyObject = msg_send![class!(NSEvent),addGlobalMonitorForEventsMatchingMask: FLAGS_CHANGED, handler: &*handler];
            Retained::retain(token)
        }
        .ok_or("Could not register the SnapShot shortcut.")?;
        MONITOR.with(|monitor| monitor.replace(Some(token)));
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn a_modifier_pair_is_physical_and_fires_once_per_chord() {
        let (left, right, control) = (56, 60, 59);
        let pair = keys(&["ShiftLeft".into(), "ShiftRight".into()]).unwrap();
        assert!(!triggered(pair, 2, left));
        assert!(triggered(pair, 6, right));
        assert!(!triggered(pair, 4, left), "a release");
        assert!(!triggered(pair, 7, control), "another modifier joins");
        assert!(!triggered(pair, 6, control), "and leaves");
        assert!(!triggered(pair, 7, right), "another modifier was held first");
        assert!(!triggered(pair, 0, right));
        // The first key may go down, or the last pair go up, while Agent is in front.
        assert!(triggered(pair, 6, right) && triggered(pair, 6, left));
        assert!(keys(&["ShiftLeft".into(), "ShiftLeft".into()]).is_err());
        assert!(keys(&["KeyA".into(), "ShiftLeft".into()]).is_err());
        assert!(keys(&["ShiftLeft".into()]).is_err());
    }

    #[test]
    fn the_target_is_the_active_apps_front_window_or_a_reason() {
        let window = |id, pid| Window { id, pid, owner: "App".into(), title: String::new() };
        let own = std::process::id() as i32;
        let windows = || vec![window(1, own + 1), window(2, own + 2), window(3, own + 2)];
        assert_eq!(target(own + 2, windows()), Ok(window(2, own + 2)));
        assert_eq!(target(own + 3, windows()), Err("No visible window in the active application.".into()));
        for unknown in [0, -1, own] {
            assert!(target(unknown, windows()).unwrap_err().starts_with("No other application is active."));
        }
    }
}
