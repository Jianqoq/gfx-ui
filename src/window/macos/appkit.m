// Native AppKit owns windows, delegates, input and the application event queue.
// All object access is marshalled to main. ARC balances the one opaque owner retain.
#import "appkit.h"
#import <dispatch/dispatch.h>
#include <math.h>
#include <stdatomic.h>
static void onMain(dispatch_block_t work) {
    dispatch_block_t pooled=^{ @autoreleasepool {work();} };
    if (NSThread.isMainThread) pooled(); else dispatch_sync(dispatch_get_main_queue(), pooled);
}
static atomic_bool initialized;
#include "menu.m"
@implementation GfxOwner
- (void)emit:(GfxEvent)e { if (self.callback) self.callback(self.context, &e); }
- (void)dealloc { if (_releaseContext) _releaseContext(_context); }
- (BOOL)windowShouldClose:(NSWindow *)sender { [self emit:(GfxEvent){.kind=1}]; return NO; }
- (void)windowDidResize:(NSNotification *)n {
    NSSize s = [self.view convertSizeToBacking:self.view.bounds.size];
    [self emit:(GfxEvent){.kind=3,.x=s.width,.y=s.height}];
    // A supplied CAMetalLayer is layer-hosted: AppKit can stretch its old contents
    // without invoking drawRect during native tracking. Drain resize then render
    // synchronously in this callback, before the geometry transaction commits.
    [(GfxView *)self.view paint];
}
- (void)updateMinimumSize {
    double scale=self.window.backingScaleFactor;
    NSSize minimum=NSMakeSize(self.minimumPhysicalSize.width/scale,self.minimumPhysicalSize.height/scale);
    self.window.contentMinSize=minimum;
    NSSize current=self.view.bounds.size;
    if(current.width < minimum.width || current.height < minimum.height)
        [self.window setContentSize:NSMakeSize(fmax(current.width,minimum.width),fmax(current.height,minimum.height))];
}
- (void)windowDidChangeBackingProperties:(NSNotification *)n { self.repaint=YES; [self emit:(GfxEvent){.kind=4}]; [self updateMinimumSize]; [self.view setNeedsDisplay:YES]; }
- (void)windowDidMove:(NSNotification *)n { [self emit:(GfxEvent){.kind=5}]; }
- (void)windowDidBecomeKey:(NSNotification *)n { publishHelpMenu(self); [self emit:(GfxEvent){.kind=6,.a=1}]; }
- (void)windowDidResignKey:(NSNotification *)n { [self emit:(GfxEvent){.kind=6}]; }
- (void)windowDidDeminiaturize:(NSNotification *)n { self.repaint=YES; [self.view setNeedsDisplay:YES]; }
@end
#include "view.m"
#include "placement.m"
#include "chrome.m"
bool gfx_is_main(void) { return NSThread.isMainThread; }
void gfx_app_init(void) { onMain(^{
    if (initialized) return;
    [NSApplication sharedApplication];
    [NSApp setActivationPolicy:NSApplicationActivationPolicyRegular];
    [NSApp finishLaunching]; [NSApp activateIgnoringOtherApps:YES]; initialized=YES;
}); }
void gfx_app_wake(void) { @autoreleasepool {
    // CFRunLoopWakeUp alone cannot release nextEventMatchingMask. Post a native
    // application event; posting is thread-safe and coexists with modal tracking.
    if (!initialized) return;
    NSEvent *e=[NSEvent otherEventWithType:NSEventTypeApplicationDefined location:NSZeroPoint modifierFlags:0 timestamp:0 windowNumber:0 context:nil subtype:0 data1:0 data2:0];
    [NSApp postEvent:e atStart:NO];
} }
void gfx_app_pump(double seconds) { @autoreleasepool {
    NSDate *until=seconds < 0 ? NSDate.distantFuture : [NSDate dateWithTimeIntervalSinceNow:seconds];
    NSEvent *e=[NSApp nextEventMatchingMask:NSEventMaskAny untilDate:until inMode:NSDefaultRunLoopMode dequeue:YES];
    if (e) [NSApp sendEvent:e];
    [NSApp updateWindows];
    // CAMetalLayer presents independently of AppKit's bitmap display pass. Drain
    // explicit paints here too; windowDidResize paints inside native tracking.
    for(NSWindow *window in NSApp.windows) {
        if([window.contentView isKindOfClass:GfxView.class]) {
            GfxView *view=(GfxView *)window.contentView;
            if(view.owner.repaint && !window.miniaturized) [view paint];
        }
    }
} }
void *gfx_window_new(const char *title,const GfxExtent *initialSize,double minw,double minh,uint32_t flags,void *ctx,GfxCallback callback,void (*releaseContext)(void *)) {
    NSCAssert(NSThread.isMainThread,@"window creation requires main"); gfx_app_init();
    GfxOwner *owner=[GfxOwner new]; owner.context=ctx; owner.callback=callback; owner.releaseContext=releaseContext;
    NSWindowStyleMask style=NSWindowStyleMaskTitled|NSWindowStyleMaskClosable|NSWindowStyleMaskMiniaturizable;
    if (flags&4) style|=NSWindowStyleMaskFullSizeContentView;
    if (flags&1) style|=NSWindowStyleMaskResizable;
    NSWindow *w=[[GfxWindow alloc] initWithContentRect:NSMakeRect(0,0,640,480) styleMask:style backing:NSBackingStoreBuffered defer:NO];
    if(!w) return NULL;
    w.releasedWhenClosed=NO; w.title=[NSString stringWithUTF8String:title];
    w.opaque=!(flags&2); w.backgroundColor=(flags&2)?NSColor.clearColor:NSColor.windowBackgroundColor;
    if(flags&4) {
        w.titleVisibility=NSWindowTitleHidden;
        w.titlebarAppearsTransparent=YES;
    }
    if(flags&8) w.level=NSFloatingWindowLevel;
    GfxView *v=[[GfxView alloc] initWithFrame:NSMakeRect(0,0,640,480)]; v.owner=owner; v.marked=[NSMutableAttributedString new];
    v.wantsLayer=YES; w.contentView=v; w.acceptsMouseMovedEvents=YES; [w makeFirstResponder:v];
    owner.window=w; owner.view=v;
    owner.minimumPhysicalSize=NSMakeSize(minw,minh);
    // Install callbacks only after their native owner and authoritative minimum are complete.
    w.delegate=owner;
    [owner updateMinimumSize];
    double scale=w.backingScaleFactor;
    // Presence crosses the ABI explicitly; Rust rejects an authored zero extent before creation.
    if(initialSize) [w setContentSize:NSMakeSize(fmax(initialSize->width,minw)/scale,fmax(initialSize->height,minh)/scale)];
    [w center];
    return (__bridge_retained void *)owner;
}
void gfx_window_set_accessibility_release(void *p, uint64_t windowId, void (*releaseAccessibility)(uint64_t)) {
    GfxOwner *owner=(__bridge GfxOwner *)p;
    owner.accessibilityId=windowId;
    owner.releaseAccessibility=releaseAccessibility;
}
void gfx_window_drop(void *p) {
    // Transfer the opaque retain into a main-thread block; clear delegates before close.
    GfxOwner *owner=(__bridge_transfer GfxOwner *)p;
    dispatch_block_t work=^{ removeHelpMenu(owner); owner.callback=NULL; if(owner.releaseAccessibility) owner.releaseAccessibility(owner.accessibilityId); owner.window.delegate=nil; [(GfxView *)owner.view setOwner:nil]; [owner.window close]; };
    if(NSThread.isMainThread) work(); else dispatch_async(dispatch_get_main_queue(),work);
}
void *gfx_window_view(void *p) { return (__bridge void *)((__bridge GfxOwner *)p).view; }
void gfx_window_query(void *p,double *out) { onMain(^{
    GfxOwner *o=(__bridge GfxOwner *)p; NSWindow *w=o.window; NSSize s=[o.view convertSizeToBacking:o.view.bounds.size];
    NSScreen *screen=w.screen; double scale=w.backingScaleFactor;
    out[0]=s.width; out[1]=s.height; out[2]=scale;
    out[3]=w.frame.origin.x*scale; out[4]=(NSMaxY(NSScreen.screens.firstObject.frame)-NSMaxY(w.frame))*scale;
    // A missing screen/rate remains unavailable and is rejected by Rust's scheduling boundary.
    out[5]=w.zoomed; out[6]=w.miniaturized; out[7]=screen.maximumFramesPerSecond;
}); }
void gfx_window_action(void *p,uint32_t action,double x,double y) { onMain(^{
    GfxOwner *o=(__bridge GfxOwner *)p; NSWindow *w=o.window; GfxView *v=(GfxView *)o.view; double scale=w.backingScaleFactor;
    switch(action) {
    case 0: o.repaint=YES; [w makeKeyAndOrderFront:nil]; [NSApp activateIgnoringOtherApps:YES]; [v setNeedsDisplay:YES]; break;
    case 1: [w setContentSize:NSMakeSize(fmax(x/scale,w.contentMinSize.width),fmax(y/scale,w.contentMinSize.height))]; [v setNeedsDisplay:YES]; break;
    case 2: o.repaint=YES; [v setNeedsDisplay:YES]; break;
    case 3: [w setFrameTopLeftPoint:NSMakePoint(x/scale,NSMaxY(NSScreen.screens.firstObject.frame)-y/scale)]; break;
    case 4: if(x) [w miniaturize:nil]; else [w deminiaturize:nil]; break;
    case 5: deferWindowAction(o, ^(NSWindow *window) {
        // Compare at execution time so queued maximize/restore requests stay ordered.
        if ((window.styleMask & NSWindowStyleMaskResizable) && (BOOL)x != window.zoomed) [window zoom:nil];
    }); break;
    case 6: v.imeAllowed=x!=0; if(!v.imeAllowed) [v cancelComposition]; break;
    case 7: [v cancelComposition]; break;
    case 9: placeInitialWindow(w, x != 0); break;
    // The custom title bar supplies its theme; system dark mode may disagree
    // with the application's painted background, hiding inactive controls.
    case 10: w.appearance=[NSAppearance appearanceNamed:x ? NSAppearanceNameDarkAqua : NSAppearanceNameAqua]; break;
    case 8: performTitlebarDrag(o); break;
    }
}); }
void gfx_window_caret(void *p,double x,double y,double width,double height) { onMain(^{
    GfxOwner *o=(__bridge GfxOwner *)p; double s=o.window.backingScaleFactor;
    ((GfxView *)o.view).caret=NSMakeRect(x/s,y/s,width/s,height/s); [o.view.inputContext invalidateCharacterCoordinates];
}); }
// AppKit gained public diagonal frame cursors in macOS 15. Older releases use
// the same directional affordance drawn as a resolution-independent double arrow.
// Root fix: diagonal CSS resize cursors previously fell through to the arrow cursor.
static NSCursor *diagonalResizeCursor(BOOL northwest) {
    if (@available(macOS 15.0, *)) {
        return [NSCursor frameResizeCursorFromPosition:northwest ? NSCursorFrameResizePositionTopLeft : NSCursorFrameResizePositionTopRight inDirections:NSCursorFrameResizeDirectionsAll];
    }
    static NSCursor *nwse, *nesw;
    NSCursor *cached = northwest ? nwse : nesw;
    if (cached) return cached;
    NSImage *image = [NSImage imageWithSize:NSMakeSize(24, 24) flipped:NO drawingHandler:^BOOL(NSRect bounds) {
        (void)bounds;
        [NSGraphicsContext saveGraphicsState];
        NSAffineTransform *transform = [NSAffineTransform transform];
        [transform translateXBy:12 yBy:12];
        [transform rotateByDegrees:northwest ? -45 : 45];
        [transform concat];
        NSBezierPath *path = [NSBezierPath bezierPath];
        [path moveToPoint:NSMakePoint(-8, 0)]; [path lineToPoint:NSMakePoint(8, 0)];
        [path moveToPoint:NSMakePoint(-4, -4)]; [path lineToPoint:NSMakePoint(-8, 0)]; [path lineToPoint:NSMakePoint(-4, 4)];
        [path moveToPoint:NSMakePoint(4, -4)]; [path lineToPoint:NSMakePoint(8, 0)]; [path lineToPoint:NSMakePoint(4, 4)];
        path.lineJoinStyle = NSLineJoinStyleRound; path.lineCapStyle = NSLineCapStyleRound;
        [NSColor.whiteColor setStroke]; path.lineWidth = 4; [path stroke];
        [NSColor.blackColor setStroke]; path.lineWidth = 2; [path stroke];
        [NSGraphicsContext restoreGraphicsState];
        return YES;
    }];
    cached = [[NSCursor alloc] initWithImage:image hotSpot:NSMakePoint(12, 12)];
    if (northwest) nwse = cached; else nesw = cached;
    return cached;
}
void gfx_window_cursor(void *p,uint32_t code) { (void)p; onMain(^{
    NSCursor *c=NSCursor.arrowCursor;
    switch(code) {
    case 1:c=NSCursor.IBeamCursor;break; case 2:c=NSCursor.pointingHandCursor;break;
    case 3:c=NSCursor.crosshairCursor;break; case 4:c=NSCursor.openHandCursor;break;
    case 5:c=NSCursor.closedHandCursor;break;case 6:c=NSCursor.resizeLeftRightCursor;break;
    case 7:c=NSCursor.resizeUpDownCursor;break;case 8:c=NSCursor.operationNotAllowedCursor;break;
    case 9:c=diagonalResizeCursor(YES);break; case 10:c=diagonalResizeCursor(NO);break;
    }
    [c set];
}); }
