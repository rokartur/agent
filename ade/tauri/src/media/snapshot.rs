//! An opt-in pair of physical modifiers, only when another app has focus.
//! The monitor never subscribes to key presses or reads typed characters.
use ade_core::snap::Window;
use std::sync::Mutex;
use std::time::{Duration, Instant};
use tauri::{AppHandle, Emitter};

use super::{Permission, Tools, permissions};

static PENDING: Mutex<Option<(Instant, Result<Window, String>)>> = Mutex::new(None);

fn mask(pair: &[String]) -> Result<usize, String> {
    // Device-specific modifier masks from IOKit's IOLLEvent.h.
    let bit = |name: &str| match name {
        "ShiftLeft" => 2,
        "ShiftRight" => 4,
        "ControlLeft" => 1,
        "ControlRight" => 0x2000,
        "MetaLeft" => 8,
        "MetaRight" => 16,
        "AltLeft" => 32,
        "AltRight" => 64,
        _ => 0,
    };
    let [first, second] = pair else { return Err("Choose two modifier keys.".into()) };
    let bits = bit(first) | bit(second);
    if (bits as usize).count_ones() != 2 {
        return Err("Choose two different modifier keys.".into());
    }
    Ok(bits as usize)
}

#[cfg(any(test, target_os = "macos"))]
fn triggered(mask: usize, flags: usize, down: &mut bool) -> bool {
    let held = flags & mask == mask;
    let capture = held && !*down && flags & 0x207f == mask;
    *down = held;
    capture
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
    let wanted = mask(&pair)?;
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
    use std::cell::{Cell, RefCell};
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
    pub(super) fn install(app: AppHandle, wanted: usize) -> Result<(), String> {
        const FLAGS_CHANGED: u64 = 1 << 12;
        let down = Cell::new(false);
        let handler = RcBlock::new(move |event: *mut AnyObject| {
            // SAFETY: AppKit only delivers NSEvent modifier changes on this monitor.
            let flags: usize = unsafe { msg_send![event, modifierFlags] };
            let mut pressed = down.get();
            let take = triggered(wanted, flags, &mut pressed);
            down.set(pressed);
            if !take {
                return;
            }
            // SAFETY: NSWorkspace and NSRunningApplication are queried synchronously on the main thread.
            let pid: i32 = unsafe {
                let ws: *mut AnyObject = msg_send![class!(NSWorkspace), sharedWorkspace];
                let current: *mut AnyObject = msg_send![ws, frontmostApplication];
                if current.is_null() {
                    return;
                }
                msg_send![current, processIdentifier]
            };
            if pid <= 0 || pid as u32 == std::process::id() {
                return;
            }
            // A floating utility or a window in a different app must not become the target.
            let target = Tools::read().windows().into_iter().find(|w| w.pid == pid);
            publish(&app, target.ok_or_else(|| "No visible window in the active application.".to_string()));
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
        let pair = mask(&["ShiftLeft".into(), "ShiftRight".into()]).unwrap();
        let mut down = false;
        assert!(!triggered(pair, 2, &mut down));
        assert!(triggered(pair, 6, &mut down));
        assert!(!triggered(pair, 6, &mut down));
        assert!(!triggered(pair, 4, &mut down));
        assert!(!triggered(pair, 7, &mut down));
        assert!(!triggered(pair, 6, &mut down));
        assert!(!triggered(pair, 0, &mut down));
        assert!(triggered(pair, 6, &mut down));
        assert!(mask(&["ShiftLeft".into(), "ShiftLeft".into()]).is_err());
        assert!(mask(&["KeyA".into(), "ShiftLeft".into()]).is_err());
    }
}
