// Included by the main-thread AppKit regression executable. Resize must paint
// before returning to AppKit's nested tracking loop, without the outer pump.
typedef struct {
    GfxOwner *owner;
    unsigned resizes, paints;
    NSSize resized;
} ResizeProbe;
static void receive_resize(void *context, const GfxEvent *event) {
    ResizeProbe *probe = context;
    if (event->kind == 3) {
        ++probe->resizes;
        probe->resized = NSMakeSize(event->x, event->y);
    }
    if (event->kind == 2 && probe->owner) {
        ++probe->paints;
        NSSize size = [probe->owner.view convertSizeToBacking:probe->owner.view.bounds.size];
        assert(NSEqualSizes(probe->resized, size));
    }
}
static void check_resize_paints_before_returning(void) {
    ResizeProbe probe = {0};
    void *pointer = gfx_window_new("Live resize regression", &(GfxExtent){800, 600}, 0, 0,
                                   5, &probe, receive_resize, NULL);
    probe.owner = (__bridge GfxOwner *)pointer;
    probe.owner.view.layer = [CAMetalLayer layer];
    // Width-only, height-only, growth, shrink and alternating aspect ratios.
    NSSize sizes[] = {{420, 300}, {420, 340}, {380, 340}, {380, 260}, {460, 280}};
    for (unsigned i = 0; i < sizeof(sizes) / sizeof(sizes[0]); ++i) {
        probe.resizes = probe.paints = 0;
        [probe.owner.window setContentSize:sizes[i]];
        assert(probe.resizes > 0);
        assert(probe.paints > 0); // No drawRect or outer event-pump assistance.
        assert(!probe.owner.repaint);
    }
    gfx_window_drop(pointer);
}
