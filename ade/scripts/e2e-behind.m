// Loaded into the app under test: winit activates every app as it starts, which takes the keyboard from whoever works
// at this Mac. The Mac's own pointer, which stands where it was left, does not reach it either: the tests move a pointer
// of theirs, and a window that opens under the real one would lose what they point at. The app also gets a clipboard of
// its own: what a test copies is neither the user's nor another test's. The library validation of a release signature
// refuses this file, so such a build still comes to the front.
#import <AppKit/AppKit.h>
#import <objc/runtime.h>

@interface StayBehind : NSObject
@end

@implementation StayBehind
+ (void)load {
  // The shells and agents the app starts must not load AppKit.
  unsetenv("DYLD_INSERT_LIBRARIES");
  IMP nothing = imp_implementationWithBlock(^(id app) {});
  method_setImplementation(class_getInstanceMethod(NSApplication.class, @selector(activate)), nothing);
  method_setImplementation(class_getInstanceMethod(NSApplication.class, @selector(activateIgnoringOtherApps:)), nothing);
  Method send = class_getInstanceMethod(NSApplication.class, @selector(sendEvent:));
  void (*sent)(id, SEL, NSEvent *) = (void (*)(id, SEL, NSEvent *))method_getImplementation(send);
  method_setImplementation(send, imp_implementationWithBlock(^(id app, NSEvent *event) {
    NSEventMask pointer = NSEventMaskMouseMoved | NSEventMaskMouseEntered | NSEventMaskMouseExited;
    if (!(NSEventMaskFromType(event.type) & pointer)) sent(app, @selector(sendEvent:), event);
  }));
  // For pictures: a window behind the others looks as the one in front does, and the screen is as large as any scene.
  if (getenv("ADE_TEST_FRONT")) {
    method_setImplementation(class_getInstanceMethod(NSWindow.class, @selector(isKeyWindow)), imp_implementationWithBlock(^BOOL(id window) { return YES; }));
    Method visible = class_getInstanceMethod(NSScreen.class, @selector(visibleFrame));
    NSRect (*seen)(id, SEL) = (NSRect (*)(id, SEL))method_getImplementation(visible);
    method_setImplementation(visible, imp_implementationWithBlock(^NSRect(id screen) {
      NSRect frame = seen(screen, @selector(visibleFrame));
      // Larger to every side: a new window opens in the middle, and one that is off the screen gets no frames.
      return NSInsetRect(frame, -1500, -1500);
    }));
  }
  // A window is as large as the test asks, whatever screen this Mac has now.
  method_setImplementation(class_getInstanceMethod(NSWindow.class, @selector(constrainFrameRect:toScreen:)), imp_implementationWithBlock(^NSRect(id window, NSRect frame, NSScreen *screen) { return frame; }));
  NSPasteboard *own = [NSPasteboard pasteboardWithUniqueName];
  method_setImplementation(class_getClassMethod(NSPasteboard.class, @selector(generalPasteboard)),
                           imp_implementationWithBlock(^(id type) { return own; }));
}
@end
