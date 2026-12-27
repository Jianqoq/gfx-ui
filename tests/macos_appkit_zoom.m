// The same deferred path serves framework maximize/restore and title-bar zoom.
static void pump_zoom(NSWindow *window, BOOL zoomed) {
    for (unsigned i = 0; i < 100 && window.zoomed != zoomed; ++i) gfx_app_pump(0.01);
    assert(window.zoomed == zoomed);
}
static void check_deferred_zoom_lifetime(void) {
    ResizeProbe probe = {0};
    void *p = gfx_window_new("Deferred zoom regression", &(GfxExtent){800, 600}, 0, 0,
                             5, &probe, receive_resize, NULL);
    probe.owner = (__bridge GfxOwner *)p;
    probe.owner.view.layer = [CAMetalLayer layer];
    gfx_window_action(p, 0, 0, 0);
    NSRect original = probe.owner.window.frame;
    probe.resizes = probe.paints = 0;
    gfx_window_action(p, 5, 1, 0);
    assert(NSEqualRects(probe.owner.window.frame, original));
    pump_zoom(probe.owner.window, YES);
    assert(probe.resizes > 0 && probe.paints >= probe.resizes);
    gfx_window_action(p, 5, 0, 0);
    assert(probe.owner.window.zoomed);
    pump_zoom(probe.owner.window, NO);
    assert(NSEqualRects(probe.owner.window.frame, original));

    gfx_window_action(p, 5, 1, 0);
    gfx_window_action(p, 5, 0, 0);
    for (unsigned i = 0; i < 10; ++i) gfx_app_pump(0.01);
    assert(NSEqualRects(probe.owner.window.frame, original));

    gfx_window_action(p, 5, 1, 0);
    gfx_window_drop(p);
    for (unsigned i = 0; i < 10; ++i) gfx_app_pump(0.01);
    assert(!probe.owner.window.visible);
    assert(NSEqualRects(probe.owner.window.frame, original));
}
