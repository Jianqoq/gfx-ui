// AppKit frames and visibleFrame both use logical screen points. Resolve initial
// placement after the final content size, including the logical-size override.
static NSRect initialWindowFrame(NSRect requested, NSRect visible, BOOL center) {
    if (center) {
        requested.origin.x = NSMidX(visible) - requested.size.width / 2;
        requested.origin.y = NSMidY(visible) - requested.size.height / 2;
    }
    requested.origin.x = fmax(NSMinX(visible), fmin(requested.origin.x, NSMaxX(visible) - requested.size.width));
    // Preserve the requested size even when it exceeds the screen. Move only,
    // keeping the top edge accessible and letting excess height extend below.
    requested.origin.y = fmin(NSMaxY(visible) - requested.size.height, fmax(requested.origin.y, NSMinY(visible)));
    return requested;
}
static void placeInitialWindow(NSWindow *window, BOOL center) {
    NSScreen *screen = window.screen ?: NSScreen.mainScreen;
    if (!screen) return;
    NSRect frame = initialWindowFrame(window.frame, screen.visibleFrame, center);
    [window setFrameOrigin:frame.origin];
}
