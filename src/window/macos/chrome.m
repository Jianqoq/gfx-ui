// Initial placement is handled explicitly after resolving the requested size.
// AppKit's default constraint shrinks tall windows and snaps their top back to
// the screen on drag release. Preserve the proposed runtime frame in both axes.
@interface GfxWindow : NSWindow
@end
@implementation GfxWindow
- (NSRect)constrainFrameRect:(NSRect)frame toScreen:(NSScreen *)screen {
    (void)screen;
    return frame;
}
@end

// Native drag/zoom can enter nested AppKit loops. Exit the Rust input transaction
// first so resize paint callbacks can borrow the UI and render intermediate frames.
// A queued operation must not resurrect or mutate a window closed in the meantime.
static void deferWindowAction(GfxOwner *owner, void (^action)(NSWindow *)) {
    __weak GfxOwner *weakOwner = owner;
    dispatch_async(dispatch_get_main_queue(), ^{
        GfxOwner *live = weakOwner;
        if (live && live.window.delegate == live) action(live.window);
    });
}

// The framework identifies the draggable region. Keep native controls and normal
// content double clicks out of this path; AppKit owns their own hit testing.
static void performTitlebarDrag(GfxOwner *owner) {
    NSEvent *event = owner.lastMouseDown;
    owner.lastMouseDown = nil;
    if (!event || event.type != NSEventTypeLeftMouseDown) return;
    if (event.clickCount == 2) {
        deferWindowAction(owner, ^(NSWindow *window) {
            if (window.styleMask & NSWindowStyleMaskResizable) [window performZoom:nil];
        });
    } else if (event.clickCount == 1) {
        // Retain the originating event; NSApp.currentEvent may already be a wakeup.
        deferWindowAction(owner, ^(NSWindow *window) { [window performWindowDragWithEvent:event]; });
    }
}
