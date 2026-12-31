//! The unread count on the app's icon: the Dock badge on macOS, the launcher's count on Linux desktops that show one
//! (the Unity launcher API), a dot over the taskbar button on Windows.

use tauri::AppHandle;

/// None and 0 clear it.
#[cfg(target_os = "macos")]
pub fn set(count: Option<u32>, _: &AppHandle) {
    let app = objc2_app_kit::NSApplication::sharedApplication(objc2_foundation::MainThreadMarker::new().expect("requests are served on the main thread"));
    let label = count.filter(|count| *count > 0).map(|count| objc2_foundation::NSString::from_str(&count.to_string()));
    app.dockTile().setBadgeLabel(label.as_deref());
}

#[cfg(target_os = "linux")]
pub fn set(count: Option<u32>, _: &AppHandle) {
    use std::collections::HashMap;
    use std::sync::Mutex;
    use std::sync::atomic::{AtomicU32, Ordering};

    use gtk::gio::{BusType, Cancellable, DBusConnection, bus_get_sync};
    use gtk::glib::prelude::ToVariant as _;

    static COUNT: AtomicU32 = AtomicU32::new(0);
    static BUS: Mutex<Option<DBusConnection>> = Mutex::new(None);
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
pub fn set(count: Option<u32>, app: &AppHandle) {
    use tauri::Manager as _;
    use tauri::image::Image;

    const SIZE: usize = 16;

    let unread = count.is_some_and(|count| count > 0);
    let Some(main) = app.get_webview_window("main") else { return };
    let place = |at: usize| (at as f32 - 7.5) * (at as f32 - 7.5);
    let dot = (0..SIZE * SIZE).flat_map(|at| if place(at % SIZE) + place(at / SIZE) <= 7.5 * 7.5 { [0xe5, 0x48, 0x4d, 0xff] } else { [0; 4] }).collect();
    if let Err(error) = main.set_overlay_icon(unread.then(|| Image::new_owned(dot, SIZE as u32, SIZE as u32))) {
        eprintln!("ade: the taskbar shows no unread messages: {error}");
    }
}
