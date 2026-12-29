//! The unread count on the app's icon: the Dock badge on macOS, the launcher's count on Linux desktops that show one
//! (the Unity launcher API), a dot over the taskbar button on Windows.

use gpui_kit::App;

/// The count shown, which only the Dock tells back to the end to end tests.
#[cfg(all(feature = "driver", not(target_os = "macos")))]
pub static SHOWN: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);

/// None and 0 clear it.
#[cfg(target_os = "macos")]
pub fn set(count: Option<u32>, _: &mut App) {
    // A test's process is no app with an icon.
    if cfg!(test) {
        return;
    }
    let app = objc2_app_kit::NSApplication::sharedApplication(objc2_foundation::MainThreadMarker::new().expect("gpui runs on the main thread"));
    let label = count.filter(|count| *count > 0).map(|count| objc2_foundation::NSString::from_str(&count.to_string()));
    app.dockTile().setBadgeLabel(label.as_deref());
}

#[cfg(target_os = "linux")]
pub fn set(count: Option<u32>, _: &mut App) {
    use std::collections::HashMap;
    use std::sync::Mutex;
    use std::sync::atomic::{AtomicU32, Ordering};

    use gtk::gio::{BusType, Cancellable, DBusConnection, bus_get_sync};
    use gtk::glib::prelude::ToVariant as _;

    static COUNT: AtomicU32 = AtomicU32::new(0);
    static BUS: Mutex<Option<DBusConnection>> = Mutex::new(None);
    #[cfg(feature = "driver")]
    SHOWN.store(count.unwrap_or(0), Ordering::SeqCst);
    COUNT.store(count.unwrap_or(0), Ordering::SeqCst);
    // The bus may be slow to answer. Threads that pass each other all say the newest count.
    std::thread::spawn(|| {
        let mut bus = BUS.lock().unwrap();
        if bus.is_none() {
            *bus = bus_get_sync(BusType::Session, Cancellable::NONE).ok();
        }
        let Some(bus) = bus.as_ref() else { return };
        let count = COUNT.load(Ordering::SeqCst);
        let shown = HashMap::from([("count", i64::from(count).to_variant()), ("count-visible", (count > 0).to_variant())]);
        // The name of the desktop entry a launcher knows Agent by.
        let update = (format!("application://{}.desktop", ade_host::shell::PRODUCT), shown).to_variant();
        let _ = bus.emit_signal(None, "/com/rokartur/agent", "com.canonical.Unity.LauncherEntry", "Update", Some(&update));
        let _ = bus.flush_sync(Cancellable::NONE);
    });
}

// shortcut: no digits, Windows draws the overlay at 16 px where a count barely reads; draw one if users ask.
#[cfg(windows)]
pub fn set(count: Option<u32>, cx: &mut App) {
    use windows::Win32::Foundation::HWND;
    use windows::Win32::System::Com::{CLSCTX_INPROC_SERVER, CoCreateInstance};
    use windows::Win32::UI::Shell::{ITaskbarList3, TaskbarList};
    use windows::Win32::UI::WindowsAndMessaging::{CreateIcon, DestroyIcon, HICON};
    use windows::core::w;
    use wry::raw_window_handle::{HasWindowHandle, RawWindowHandle};

    #[cfg(feature = "driver")]
    SHOWN.store(count.unwrap_or(0), std::sync::atomic::Ordering::SeqCst);
    let unread = count.is_some_and(|count| count > 0);
    let Some(main) = crate::host::window("main", cx) else { return };
    // In the next turn: the window may be the one that asked.
    cx.defer(move |cx| {
        let _ = main.update(cx, |_, window, _| {
            let Ok(RawWindowHandle::Win32(own)) = HasWindowHandle::window_handle(window).map(|handle| handle.as_raw()) else { return };
            // SAFETY: the window is open, the main thread has COM, and the taskbar copies the icon.
            let set = unsafe {
                CoCreateInstance::<_, ITaskbarList3>(&TaskbarList, None, CLSCTX_INPROC_SERVER).and_then(|taskbar| {
                    let dot = if unread { CreateIcon(None, SIZE as i32, SIZE as i32, 1, 32, [0; SIZE * SIZE / 8].as_ptr(), dot().as_ptr().cast())? } else { HICON::default() };
                    let set = taskbar.SetOverlayIcon(HWND(own.hwnd.get() as *mut _), dot, w!(""));
                    let _ = DestroyIcon(dot);
                    set
                })
            };
            if let Err(error) = set {
                eprintln!("ade: the taskbar shows no unread messages: {error}");
            }
        });
    });

    const SIZE: usize = 16;

    /// A red dot, in blue, green, red and alpha.
    fn dot() -> Vec<[u8; 4]> {
        let place = |at: usize| (at as f32 - 7.5) * (at as f32 - 7.5);
        (0..SIZE * SIZE).map(|at| if place(at % SIZE) + place(at / SIZE) <= 7.5 * 7.5 { [0x4d, 0x48, 0xe5, 0xff] } else { [0; 4] }).collect()
    }
}
