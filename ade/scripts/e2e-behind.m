// Loaded into the app under test: winit activates every app as it starts, which takes the keyboard from whoever works
// at this Mac; a test of the app in front sets ADE_TEST_FRONT. The Mac's own pointer, which stands where it was left,
// does not reach it either: the tests move a pointer of theirs, and a window that opens under the real one would lose
// what they point at. The app also gets a clipboard of its own: what a test copies is neither the user's nor another
// test's. The library validation of a release signature
// refuses this file, so such a build still comes to the front.
#import <AppKit/AppKit.h>
#import <objc/runtime.h>

@interface StayBehind : NSObject
@end

@implementation StayBehind
+ (void)load {
  // The shells and agents the app starts must not load AppKit.
  unsetenv("DYLD_INSERT_LIBRARIES");
  if (!getenv("ADE_TEST_FRONT")) {
    IMP nothing = imp_implementationWithBlock(^(id app) {});
    method_setImplementation(class_getInstanceMethod(NSApplication.class, @selector(activate)), nothing);
    method_setImplementation(class_getInstanceMethod(NSApplication.class, @selector(activateIgnoringOtherApps:)), nothing);
  }
  Method send = class_getInstanceMethod(NSApplication.class, @selector(sendEvent:));
  void (*sent)(id, SEL, NSEvent *) = (void (*)(id, SEL, NSEvent *))method_getImplementation(send);
  method_setImplementation(send, imp_implementationWithBlock(^(id app, NSEvent *event) {
    NSEventMask pointer = NSEventMaskMouseMoved | NSEventMaskMouseEntered | NSEventMaskMouseExited;
    if (!(NSEventMaskFromType(event.type) & pointer)) sent(app, @selector(sendEvent:), event);
  }));
  // A window is as large as the test asks, whatever screen this Mac has now.
  method_setImplementation(class_getInstanceMethod(NSWindow.class, @selector(constrainFrameRect:toScreen:)), imp_implementationWithBlock(^NSRect(id window, NSRect frame, NSScreen *screen) { return frame; }));
  // GitHub's Macs have a screen of 1x, where half a point is no pixel and thin lines are paler.
  IMP retina = imp_implementationWithBlock(^CGFloat(id where) { return 2; });
  method_setImplementation(class_getInstanceMethod(NSWindow.class, @selector(backingScaleFactor)), retina);
  method_setImplementation(class_getInstanceMethod(NSScreen.class, @selector(backingScaleFactor)), retina);
  NSPasteboard *own = [NSPasteboard pasteboardWithUniqueName];
  method_setImplementation(class_getClassMethod(NSPasteboard.class, @selector(generalPasteboard)),
                           imp_implementationWithBlock(^(id type) { return own; }));
}
@end
