// Loaded into the app under test: winit activates every app as it starts, which takes the keyboard from whoever works
// at this Mac. The library validation of a release signature refuses it, so such a build still comes to the front.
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
}
@end
