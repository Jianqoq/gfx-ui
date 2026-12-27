// Exercise AppKit's real hit testing and coordinate conversion on the process
// main thread, rather than injecting already-translated framework input events.
#import "../src/window/macos/appkit.m"
#import <QuartzCore/CAMetalLayer.h>
#include <assert.h>

#include "macos_appkit_resize.m"
#include "macos_appkit_zoom.m"
#include "macos_appkit_appearance.m"

static GfxEvent received[3];
static unsigned count;
static BOOL recordPointer;
static unsigned closes;
static BOOL recordIME;
static GfxEvent imeEvent;
static NSString *imePayload;
static void receive(void *context, const GfxEvent *event) {
    if (event->kind == 1) ++closes;
    if (recordIME && (event->kind == 12 || event->kind == 13 || event->kind == 15)) {
        imeEvent = *event;
        imePayload = [[NSString alloc] initWithBytes:event->text length:event->text_len encoding:NSUTF8StringEncoding];
    }
    if (recordPointer && (event->kind == 7 || event->kind == 8)) {
        assert(count < 3);
        received[count++] = *event;
    }
}
static void check_pointer(GfxOwner *owner, NSPoint local) {
    count = 0;
    recordPointer = YES;
    NSPoint location = [owner.view convertPoint:local toView:nil];
    for (NSNumber *type in @[@(NSEventTypeMouseMoved), @(NSEventTypeLeftMouseDown), @(NSEventTypeLeftMouseUp)]) {
        NSEvent *event = [NSEvent mouseEventWithType:type.unsignedIntegerValue
            location:location modifierFlags:0 timestamp:0 windowNumber:owner.window.windowNumber
            context:nil eventNumber:1 clickCount:1 pressure:0];
        [owner.window sendEvent:event];
    }
    recordPointer = NO;
    assert(count == 3);
    assert(received[0].kind == 7 && received[1].kind == 8 && received[2].kind == 8);
    assert(received[1].a == 1 && received[2].a == 0);
    double scale = owner.window.backingScaleFactor;
    for (unsigned i = 0; i < count; ++i) {
        if (fabs(received[i].x - local.x * scale) > 0.01 ||
            fabs(received[i].y - local.y * scale) > 0.01) {
            fprintf(stderr, "input %u: got (%g, %g), expected (%g, %g)\n",
                i, received[i].x, received[i].y, local.x * scale, local.y * scale);
            abort();
        }
    }
}
static void check_pointer_exit(GfxOwner *owner) {
    NSPoint local = NSMakePoint(-4.5, owner.view.bounds.size.height * 0.5);
    NSEvent *event = [NSEvent enterExitEventWithType:NSEventTypeMouseExited
        location:[owner.view convertPoint:local toView:nil] modifierFlags:0 timestamp:0
        windowNumber:owner.window.windowNumber context:nil eventNumber:3 trackingNumber:0 userData:NULL];
    assert(event);
    count = 0;
    recordPointer = YES;
    [(GfxView *)owner.view mouseExited:event];
    recordPointer = NO;
    assert(count == 1 && received[0].kind == 7);
    double scale = owner.window.backingScaleFactor;
    assert(fabs(received[0].x - local.x * scale) < 0.01);
    assert(fabs(received[0].y - local.y * scale) < 0.01);
}

static void check_marked_selection(GfxOwner *owner) {
    GfxView *view = (GfxView *)owner.view;
    NSString *text = @"a😀中";
    NSRange accepted = NSMakeRange(1, 2);
    recordIME = YES;
    [view setMarkedText:text selectedRange:accepted replacementRange:NSMakeRange(NSNotFound, 0)];
    assert(imeEvent.kind == 12 && imeEvent.a == 1 && imeEvent.b == 5);
    assert([imePayload isEqualToString:text]);
    // Invalid UTF-16 boundaries must fail before replacing the accepted native composition.
    for (NSValue *invalid in @[[NSValue valueWithRange:NSMakeRange(2, 0)],
                               [NSValue valueWithRange:NSMakeRange(1, 1)],
                               [NSValue valueWithRange:NSMakeRange(5, 0)],
                               [NSValue valueWithRange:NSMakeRange(NSNotFound, 0)],
                               [NSValue valueWithRange:NSMakeRange(1, NSUIntegerMax)]]) {
        [view setMarkedText:text selectedRange:invalid.rangeValue replacementRange:NSMakeRange(NSNotFound, 0)];
        assert(imeEvent.kind == 15 && [imePayload containsString:@"UTF-16"]);
        assert(NSEqualRanges(view.selection, accepted));
        assert([view.marked.string isEqualToString:text]);
    }
    [view setMarkedText:@"" selectedRange:NSMakeRange(0, 0) replacementRange:NSMakeRange(NSNotFound, 0)];
    assert(imeEvent.kind == 12 && !view.hasMarkedText && !imePayload.length);
    [view setMarkedText:[[NSAttributedString alloc] initWithString:text] selectedRange:accepted replacementRange:NSMakeRange(NSNotFound, 0)];
    [view unmarkText];
    assert(!view.hasMarkedText && NSEqualRanges(view.selectedRange, NSMakeRange(0, 0)));
    [view setMarkedText:text selectedRange:accepted replacementRange:NSMakeRange(NSNotFound, 0)];
    [view insertText:@"commit" replacementRange:NSMakeRange(NSNotFound, 0)];
    assert(imeEvent.kind == 13 && [imePayload isEqualToString:@"commit"]);
    assert(!view.hasMarkedText && NSEqualRanges(view.selectedRange, NSMakeRange(0, 0)));
    recordIME = NO;
}

static void check_initial_placement(void) {
    void *pointer = gfx_window_new("Initial placement regression", NULL, 0, 0,
        1 | 4, NULL, receive, NULL);
    GfxOwner *owner = (__bridge GfxOwner *)pointer;
    double scale = owner.window.backingScaleFactor;
    // Match WindowState: resolve the logical size after native creation, then
    // finalize placement before the renderer reads the viewport and shows it.
    gfx_window_action(pointer, 1, 1440 * scale, 1024 * scale);
    NSSize requested = owner.window.frame.size;
    NSSize content = owner.view.bounds.size;
    gfx_window_action(pointer, 9, 1, 0);
    gfx_window_action(pointer, 0, 0, 0);
    NSRect visible = owner.window.screen.visibleFrame;
    assert(NSEqualSizes(owner.window.frame.size, requested));
    assert(NSEqualSizes(owner.view.bounds.size, content));
    assert(content.width == 1440 && content.height == 1024);
    assert(NSMinX(owner.window.frame) >= NSMinX(visible));
    assert(NSMaxY(owner.window.frame) <= NSMaxY(visible));
    gfx_window_drop(pointer);
}
// A tall window may extend below the desktop while its title bar stays reachable.
static void check_drag_position(void) {
    void *p = gfx_window_new("Drag regression", &(GfxExtent){800, 600}, 0, 0, 5, NULL, receive, NULL);
    GfxOwner *o = (__bridge GfxOwner *)p;
    NSRect visible = o.window.screen.visibleFrame;
    NSRect frame = NSMakeRect(NSMinX(visible) + 120, NSMinY(visible) - 290,
                             600, visible.size.height + 200);
    assert(NSEqualRects([o.window constrainFrameRect:frame toScreen:o.window.screen], frame));
    [o.window setFrame:frame display:NO];
    gfx_window_action(p, 0, 0, 0);
    assert(NSEqualRects(o.window.frame, frame));
    gfx_window_drop(p);
}
static void check_native_chrome(void) {
    void *pointer = gfx_window_new("Native chrome regression", &(GfxExtent){800, 600}, 0, 0,
        1 | 4, NULL, receive, NULL);
    GfxOwner *owner = (__bridge GfxOwner *)pointer;
    assert(owner.window.styleMask & NSWindowStyleMaskTitled);
    assert(owner.window.styleMask & NSWindowStyleMaskFullSizeContentView);
    assert(owner.window.titlebarAppearsTransparent);
    for (NSNumber *kind in @[@(NSWindowCloseButton), @(NSWindowMiniaturizeButton), @(NSWindowZoomButton)]) {
        NSButton *button = [owner.window standardWindowButton:kind.unsignedIntegerValue];
        assert(button && !button.hidden && button.enabled);
        NSRect frame = [button convertRect:button.bounds toView:owner.view];
        assert(NSMinX(frame) >= 0 && NSMaxX(frame) < 80);
        assert(NSMinY(frame) >= 0 && NSMaxY(frame) <= 32);
    }
    gfx_window_action(pointer, 0, 0, 0);
    NSRect original = owner.window.frame;
    NSPoint location = [owner.view convertPoint:NSMakePoint(120, 28) toView:nil];
    NSEvent *doubleClick = [NSEvent mouseEventWithType:NSEventTypeLeftMouseDown
        location:location modifierFlags:0 timestamp:0 windowNumber:owner.window.windowNumber
        context:nil eventNumber:2 clickCount:2 pressure:0];
    count = 0;
    [(GfxView *)owner.view mouseDown:doubleClick];
    assert(NSEqualRects(owner.window.frame, original)); // Content input alone never zooms.
    gfx_window_action(pointer, 8, 0, 0); // Framework identifies the title-bar drag region.
    // Zoom must leave the framework input transaction before starting AppKit's
    // nested animation loop; otherwise its resize paints are queued until the end.
    assert(NSEqualRects(owner.window.frame, original));
    for (unsigned i = 0; i < 100 && !owner.window.zoomed; ++i) gfx_app_pump(0.01);
    assert(owner.window.zoomed);
    assert(!NSEqualRects(owner.window.frame, original));
    count = 0;
    [(GfxView *)owner.view mouseDown:doubleClick];
    gfx_window_action(pointer, 8, 0, 0);
    assert(owner.window.zoomed);
    for (unsigned i = 0; i < 100 && owner.window.zoomed; ++i) gfx_app_pump(0.01);
    assert(NSEqualRects(owner.window.frame, original));
    closes = 0;
    [[owner.window standardWindowButton:NSWindowCloseButton] performClick:nil];
    assert(closes == 1); // AppKit close still follows the framework's close policy.
    gfx_window_drop(pointer);
}
int main(void) {
    @autoreleasepool {
        check_resize_paints_before_returning();
        check_deferred_zoom_lifetime();
        check_drag_position();
        check_inactive_appearance();
        check_native_chrome();
        check_initial_placement();
        // Offset screens, saved positions, and oversized requested dimensions.
        NSRect visible = NSMakeRect(-1600, 80, 1440, 800);
        NSRect centered = initialWindowFrame(NSMakeRect(400, 350, 900, 600), visible, YES);
        assert(NSContainsRect(visible, centered));
        assert(NSMidX(centered) == NSMidX(visible) && NSMidY(centered) == NSMidY(visible));
        NSRect saved = NSMakeRect(-1500, 100, 900, 600);
        assert(NSEqualRects(initialWindowFrame(saved, visible, NO), saved));
        NSRect recovered = initialWindowFrame(NSMakeRect(8000, 8000, 900, 600), visible, NO);
        assert(NSContainsRect(visible, recovered));
        NSRect oversized = initialWindowFrame(NSMakeRect(400, 350, 1800, 1000), visible, YES);
        assert(oversized.size.width == 1800 && oversized.size.height == 1000);
        assert(NSMinX(oversized) == NSMinX(visible) && NSMaxY(oversized) == NSMaxY(visible));
        // Standard window, resizable custom window, floating Devtools, and fixed-size custom window.
        for (NSNumber *flags in @[@1, @5, @13, @4]) {
            void *pointer = gfx_window_new("Native input regression", &(GfxExtent){1000, 700}, 0, 0,
                flags.unsignedIntValue, NULL, receive, NULL);
            GfxOwner *owner = (__bridge GfxOwner *)pointer;
            gfx_window_action(pointer, 0, 0, 0);
            owner.view.layer = [CAMetalLayer layer];
            check_pointer(owner, NSMakePoint(owner.view.bounds.size.width - 16, 48));
            check_pointer(owner, NSMakePoint(owner.view.bounds.size.width / 2, owner.view.bounds.size.height / 2));
            gfx_window_action(pointer, 1, 640, 480);
            check_pointer(owner, NSMakePoint(24, owner.view.bounds.size.height - 24));
            check_pointer_exit(owner);
            check_marked_selection(owner);
            assert(owner.window.canBecomeKeyWindow);
            assert(owner.window.canBecomeMainWindow);
            assert(owner.window.firstResponder == owner.view);
            gfx_window_drop(pointer);
        }
    }
    return 0;
}
