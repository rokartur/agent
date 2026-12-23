// The person's part of a macOS notification for system-notification.e2e.ts, which loads this into its own copy of the
// app. macOS puts nothing on screen for an app whose user has not allowed it, and no test may answer that question. The
// app still posts to the system's center and the center still keeps what it was given: from there the test reads the
// titles, and hands one back to the app with the same delegate call a click makes.
//
// Requests are files in ADE_TEST_NOTICES: `list` is answered in `titles`, and `click` holds the title to click.
#import <AppKit/AppKit.h>

#pragma clang diagnostic ignored "-Wdeprecated-declarations"

static NSString *take(NSString *folder, NSString *name) {
    NSString *path = [folder stringByAppendingPathComponent:name];
    NSString *text = [NSString stringWithContentsOfFile:path encoding:NSUTF8StringEncoding error:nil];
    if (text) [NSFileManager.defaultManager removeItemAtPath:path error:nil];
    return text;
}

static void answer(NSString *folder) {
    NSString *wanted = take(folder, @"click");
    if (!wanted && !take(folder, @"list")) return;
    NSUserNotificationCenter *center = NSUserNotificationCenter.defaultUserNotificationCenter;
    NSArray<NSUserNotification *> *delivered = center.deliveredNotifications;
    if (!wanted) {
        NSData *titles = [NSJSONSerialization dataWithJSONObject:[delivered valueForKey:@"title"] options:0 error:nil];
        [titles writeToFile:[folder stringByAppendingPathComponent:@"titles"] atomically:YES];
        return;
    }
    for (NSUserNotification *notice in delivered) {
        if (![notice.title isEqualToString:wanted]) continue;
        [notice setValue:@(NSUserNotificationActivationTypeContentsClicked) forKey:@"_activationType"];
        [center.delegate userNotificationCenter:center didActivateNotification:notice];
    }
}

__attribute__((constructor)) static void start(void) {
    NSString *folder = NSProcessInfo.processInfo.environment[@"ADE_TEST_NOTICES"];
    // The app's helper processes inherit the environment.
    if (!folder || ![NSProcessInfo.processInfo.processName isEqualToString:@"ade-tauri"]) return;
    static dispatch_source_t timer;
    timer = dispatch_source_create(DISPATCH_SOURCE_TYPE_TIMER, 0, 0, dispatch_get_main_queue());
    dispatch_source_set_timer(timer, DISPATCH_TIME_NOW, 100 * NSEC_PER_MSEC, 10 * NSEC_PER_MSEC);
    dispatch_source_set_event_handler(timer, ^{ @autoreleasepool { answer(folder); } });
    dispatch_resume(timer);
}
