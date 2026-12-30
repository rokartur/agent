// The Dock loads this plug-in for Agent's tile and shows the icon the user chose while Agent is closed. app_icon.rs
// writes the picture and says when it changed.
#import <AppKit/AppKit.h>

@interface AgentDockTile : NSObject <NSDockTilePlugIn>
@end

@implementation AgentDockTile {
    NSDockTile *_tile;
}

- (void)setDockTile:(NSDockTile *)tile {
    NSDistributedNotificationCenter *center = NSDistributedNotificationCenter.defaultCenter;
    [center removeObserver:self];
    _tile = tile;
    if (!tile) return;
    [center addObserver:self
               selector:@selector(show)
                   name:@"com.rokartur.agent.app-icon"
                 object:nil
     suspensionBehavior:NSNotificationSuspensionBehaviorDeliverImmediately];
    [self show];
}

- (void)show {
    NSString *file = [NSHomeDirectory() stringByAppendingPathComponent:@".agents/app/app-icon.png"];
    NSImage *image = [[NSImage alloc] initWithContentsOfFile:file];
    _tile.contentView = image ? [NSImageView imageViewWithImage:image] : nil;
    [_tile display];
}

@end
