//! System notifications on macOS and Linux; a click on one goes to the host with the key it was posted with. On Windows
//! the host posts toasts itself.

use tauri::AppHandle;

pub use imp::{show, start};

#[cfg(target_os = "macos")]
mod imp {
    use std::sync::OnceLock;

    use block2::DynBlock;
    use objc2::rc::Retained;
    use objc2::runtime::{NSObject, NSObjectProtocol, ProtocolObject};
    use objc2::{AllocAnyThread as _, define_class, msg_send};
    use objc2_foundation::{NSBundle, NSError, NSString};
    use objc2_user_notifications::{
        UNMutableNotificationContent, UNNotification, UNNotificationDefaultActionIdentifier, UNNotificationPresentationOptions, UNNotificationRequest, UNNotificationResponse,
        UNUserNotificationCenter, UNUserNotificationCenterDelegate,
    };

    use super::AppHandle;

    static APP: OnceLock<AppHandle> = OnceLock::new();

    define_class!(
        #[unsafe(super(NSObject))]
        struct Clicks;

        unsafe impl NSObjectProtocol for Clicks {}

        unsafe impl UNUserNotificationCenterDelegate for Clicks {
            #[unsafe(method(userNotificationCenter:willPresentNotification:withCompletionHandler:))]
            fn shows(&self, _center: &UNUserNotificationCenter, _notice: &UNNotification, done: &DynBlock<dyn Fn(UNNotificationPresentationOptions)>) {
                // Without this macOS shows none while Agent is in front.
                done.call((UNNotificationPresentationOptions::Banner | UNNotificationPresentationOptions::List,));
            }

            #[unsafe(method(userNotificationCenter:didReceiveNotificationResponse:withCompletionHandler:))]
            fn clicked(&self, _center: &UNUserNotificationCenter, response: &UNNotificationResponse, done: &DynBlock<dyn Fn()>) {
                // SAFETY: a constant of the framework.
                if *response.actionIdentifier() == *unsafe { UNNotificationDefaultActionIdentifier }
                    && let Some(app) = APP.get()
                {
                    ade_host::notice::clicked(&crate::shell::host(app), &response.notification().request().identifier().to_string());
                }
                done.call(());
            }
        }
    );

    /// UserNotifications ends a program that is in no app bundle.
    fn bundled() -> bool {
        NSBundle::mainBundle().bundleIdentifier().is_some() && std::env::current_exe().is_ok_and(|exe| exe.to_string_lossy().contains(".app/Contents/"))
    }

    pub fn start(app: &AppHandle) {
        if !bundled() || APP.set(app.clone()).is_err() {
            return;
        }
        // SAFETY: a plain object without fields.
        let clicks: Retained<Clicks> = unsafe { msg_send![Clicks::alloc(), init] };
        UNUserNotificationCenter::currentNotificationCenter().setDelegate(Some(ProtocolObject::from_ref(&*clicks)));
        // The center holds its delegate weakly, and wants it for as long as the app runs.
        std::mem::forget(clicks);
    }

    pub fn show(_: &AppHandle, key: String, title: &str, body: &str) {
        if !bundled() {
            return;
        }
        ade_core::badge::allow();
        let content = UNMutableNotificationContent::new();
        content.setTitle(&NSString::from_str(title));
        content.setBody(&NSString::from_str(body));
        let request = UNNotificationRequest::requestWithIdentifier_content_trigger(&NSString::from_str(&key), &content, None);
        let done = block2::RcBlock::new(|error: *mut NSError| {
            // SAFETY: the center passes an error or null.
            if let Some(error) = unsafe { error.as_ref() } {
                eprintln!("ade: a notification was not shown: {}", error.localizedDescription());
            }
        });
        UNUserNotificationCenter::currentNotificationCenter().addNotificationRequest_withCompletionHandler(&request, Some(&done));
    }
}

#[cfg(target_os = "linux")]
mod imp {
    use std::cell::RefCell;
    use std::collections::HashMap;

    use gtk::gio::{BusType, Cancellable, DBusCallFlags, DBusConnection, DBusSignalFlags, bus_get_sync};
    use gtk::glib::Variant;
    use gtk::glib::prelude::ToVariant as _;

    use super::AppHandle;

    const NAME: &str = "org.freedesktop.Notifications";
    const PATH: &str = "/org/freedesktop/Notifications";

    thread_local! {
        static BUS: RefCell<Option<DBusConnection>> = const { RefCell::new(None) };
        /// The key of each notification on screen, by the number the desktop gave it.
        static SHOWN: RefCell<HashMap<u32, String>> = RefCell::default();
    }

    pub fn start(app: &AppHandle) {
        let bus = match bus_get_sync(BusType::Session, Cancellable::NONE) {
            Ok(bus) => bus,
            Err(error) => return eprintln!("ade: no notifications without a session bus: {error}"),
        };
        let app = app.clone();
        #[expect(deprecated, reason = "its successor drops the subscription with its value, and this one lasts as long as the app")]
        bus.signal_subscribe(Some(NAME), Some(NAME), Some("ActionInvoked"), Some(PATH), None, DBusSignalFlags::NONE, move |_, _, _, _, _, said| {
            let key = said.child_value(0).get::<u32>().and_then(|number| SHOWN.with_borrow_mut(|shown| shown.remove(&number)));
            if let Some(key) = key {
                ade_host::notice::clicked(&crate::shell::host(&app), &key);
            }
        });
        BUS.set(Some(bus));
    }

    pub fn show(_: &AppHandle, key: String, title: &str, body: &str) {
        let Some(bus) = BUS.with_borrow(Clone::clone) else { return };
        // A newer notice of a session takes the place of its last one.
        let before = SHOWN.with_borrow(|shown| shown.iter().find(|(_, kept)| **kept == key).map_or(0, |(number, _)| *number));
        let asked = (ade_host::shell::PRODUCT, before, "", title, body, vec!["default", "Open"], HashMap::<String, Variant>::new(), -1i32).to_variant();
        bus.call(Some(NAME), PATH, NAME, "Notify", Some(&asked), None, DBusCallFlags::NONE, -1, Cancellable::NONE, move |answer| match answer {
            Ok(answer) => {
                if let Some(number) = answer.child_value(0).get::<u32>() {
                    SHOWN.with_borrow_mut(|shown| shown.insert(number, key));
                }
            }
            Err(error) => eprintln!("ade: a notification was not shown: {error}"),
        });
    }
}
