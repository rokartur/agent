// The person's part of a macOS notification for system-notification.e2e.ts, which loads this into its own copy of the
// app. macOS keeps nothing an app posts until its user has allowed it, and no test may answer that question, nor put it
// on the screen of whoever works at this Mac. So this stands in for the system's center: it takes what the app gives
// UNUserNotificationCenter, and a click calls the delegate the app gave it, as the system does.
//
// Requests are files in ADE_TEST_NOTICES: `list` is answered in `titles`, and `click` holds the title to click.
#import <AppKit/AppKit.h>
#import <UserNotifications/UserNotifications.h>
#import <objc/runtime.h>

// The system alone makes these two, so the app gets one of each that answers what it asks them.
@interface TestNotification : UNNotification
@property(nonatomic, strong) UNNotificationRequest *posted;
@end
@implementation TestNotification
- (UNNotificationRequest *)request { return self.posted; }
- (NSDate *)date { return NSDate.date; }
@end

@interface TestResponse : UNNotificationResponse
@property(nonatomic, strong) UNNotification *clicked;
@end
@implementation TestResponse
- (UNNotification *)notification { return self.clicked; }
- (NSString *)actionIdentifier { return UNNotificationDefaultActionIdentifier; }
@end

/** What waits for a click, oldest first. The app posts from a thread of its own. */
static NSMutableArray<UNNotificationRequest *> *waiting;

static NSString *take(NSString *folder, NSString *name) {
    NSString *path = [folder stringByAppendingPathComponent:name];
    NSString *text = [NSString stringWithContentsOfFile:path encoding:NSUTF8StringEncoding error:nil];
    if (text) [NSFileManager.defaultManager removeItemAtPath:path error:nil];
    return text;
}

static void drop(NSArray<NSString *> *identifiers) {
    @synchronized(waiting) {
        [waiting filterUsingPredicate:[NSPredicate predicateWithBlock:^BOOL(UNNotificationRequest *request, id _) {
            return ![identifiers containsObject:request.identifier];
        }]];
    }
}

static void answer(NSString *folder) {
    NSString *wanted = take(folder, @"click");
    if (!wanted && !take(folder, @"list")) return;
    NSArray<UNNotificationRequest *> *posted;
    @synchronized(waiting) { posted = waiting.copy; }
    if (!wanted) {
        NSData *titles = [NSJSONSerialization dataWithJSONObject:[posted valueForKeyPath:@"content.title"] options:0 error:nil];
        [titles writeToFile:[folder stringByAppendingPathComponent:@"titles"] atomically:YES];
        return;
    }
    UNUserNotificationCenter *center = UNUserNotificationCenter.currentNotificationCenter;
    for (UNNotificationRequest *request in posted) {
        if (![request.content.title isEqualToString:wanted]) continue;
        // Their initializers are the system's.
        TestNotification *notification = class_createInstance(TestNotification.class, 0);
        notification.posted = request;
        TestResponse *response = class_createInstance(TestResponse.class, 0);
        response.clicked = notification;
        // A notification that was clicked leaves the center.
        drop(@[ request.identifier ]);
        [center.delegate userNotificationCenter:center didReceiveNotificationResponse:response withCompletionHandler:^{}];
    }
}

static void replace(SEL selector, id block) {
    Method method = class_getInstanceMethod(UNUserNotificationCenter.class, selector);
    if (!method) abort();
    method_setImplementation(method, imp_implementationWithBlock(block));
}

__attribute__((constructor)) static void start(void) {
    NSString *folder = NSProcessInfo.processInfo.environment[@"ADE_TEST_NOTICES"];
    // The app's helper processes inherit the environment.
    if (!folder || ![NSProcessInfo.processInfo.processName isEqualToString:@"ade-tauri"]) return;
    waiting = [NSMutableArray new];
    replace(@selector(requestAuthorizationWithOptions:completionHandler:),
            ^(id center, UNAuthorizationOptions options, void (^done)(BOOL, NSError *)) { done(YES, nil); });
    replace(@selector(addNotificationRequest:withCompletionHandler:),
            ^(id center, UNNotificationRequest *request, void (^done)(NSError *)) {
                // One with the identifier of another replaces it.
                drop(@[ request.identifier ]);
                @synchronized(waiting) { [waiting addObject:request]; }
                if (done) done(nil);
            });
    replace(@selector(removeDeliveredNotificationsWithIdentifiers:), ^(id center, NSArray<NSString *> *identifiers) { drop(identifiers); });
    static dispatch_source_t timer;
    timer = dispatch_source_create(DISPATCH_SOURCE_TYPE_TIMER, 0, 0, dispatch_get_main_queue());
    dispatch_source_set_timer(timer, DISPATCH_TIME_NOW, 100 * NSEC_PER_MSEC, 10 * NSEC_PER_MSEC);
    dispatch_source_set_event_handler(timer, ^{ @autoreleasepool { answer(folder); } });
    dispatch_resume(timer);
}
