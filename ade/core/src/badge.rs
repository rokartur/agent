//! The unread count on the app's icon.

/// Asks for badges beside alerts and sounds: macOS hides the Dock badge of an app that posts notifications without
/// the badge permission.
#[cfg(target_os = "macos")]
pub fn allow() {
    use objc2_user_notifications::{UNAuthorizationOptions, UNUserNotificationCenter};
    static ONCE: std::sync::Once = std::sync::Once::new();
    ONCE.call_once(|| {
        // UserNotifications aborts outside an app bundle.
        if objc2_foundation::NSBundle::mainBundle().bundleIdentifier().is_none() {
            return;
        }
        // The notification service answers slowly, so the request waits off the main thread.
        std::thread::spawn(|| {
            let done = block2::RcBlock::new(|_: objc2::runtime::Bool, _: *mut objc2_foundation::NSError| {});
            let options = UNAuthorizationOptions::Alert | UNAuthorizationOptions::Sound | UNAuthorizationOptions::Badge;
            UNUserNotificationCenter::currentNotificationCenter().requestAuthorizationWithOptions_completionHandler(options, &done);
        });
    });
}
