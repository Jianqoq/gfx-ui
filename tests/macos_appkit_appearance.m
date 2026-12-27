// AppKit owns native control colors. Compare its current drawing in the same
// inactive state, rather than pinning a brightness that varies across OS styles.
static NSWindow *appearance_reference(NSWindowStyleMask style, NSString *appearance) {
    NSWindow *window = [[NSWindow alloc] initWithContentRect:NSMakeRect(0, 0, 400, 300)
        styleMask:style backing:NSBackingStoreBuffered defer:NO];
    window.releasedWhenClosed = NO;
    window.titleVisibility = NSWindowTitleHidden;
    window.titlebarAppearsTransparent = YES;
    window.appearance = [NSAppearance appearanceNamed:appearance];
    assert(!window.keyWindow && !window.mainWindow);
    return window;
}

static NSBitmapImageRep *button_pixels(NSWindow *window, NSWindowButton kind) {
    NSButton *button = [window standardWindowButton:kind];
    assert(button && !button.hidden && button.enabled && button.alphaValue == 1);
    NSBitmapImageRep *bitmap = [button bitmapImageRepForCachingDisplayInRect:button.bounds];
    assert(bitmap && bitmap.pixelsWide > 0 && bitmap.pixelsHigh > 0);
    [button cacheDisplayInRect:button.bounds toBitmapImageRep:bitmap];
    return bitmap;
}

static BOOL same_button_pixels(NSBitmapImageRep *actual, NSBitmapImageRep *expected) {
    if (actual.pixelsWide != expected.pixelsWide || actual.pixelsHigh != expected.pixelsHigh) return NO;
    for (NSInteger y = 0; y < actual.pixelsHigh; ++y) {
        for (NSInteger x = 0; x < actual.pixelsWide; ++x) {
            CGFloat a[4], b[4];
            NSColor *actualColor = [[actual colorAtX:x y:y] colorUsingColorSpace:NSColorSpace.sRGBColorSpace];
            NSColor *expectedColor = [[expected colorAtX:x y:y] colorUsingColorSpace:NSColorSpace.sRGBColorSpace];
            assert(actualColor && expectedColor);
            [actualColor getRed:&a[0] green:&a[1] blue:&a[2] alpha:&a[3]];
            [expectedColor getRed:&b[0] green:&b[1] blue:&b[2] alpha:&b[3]];
            // Allow only one 8-bit quantization step in the native bitmap.
            for (unsigned component = 0; component < 4; ++component) {
                if (fabs(a[component] - b[component]) > 1.0 / 255) return NO;
            }
        }
    }
    return YES;
}

static void check_inactive_appearance(void) {
    void *pointer = gfx_window_new("Appearance regression", &(GfxExtent){800, 600}, 0, 0, 5, NULL, NULL, NULL);
    GfxOwner *owner = (__bridge GfxOwner *)pointer;
    owner.window.appearance = [NSAppearance appearanceNamed:NSAppearanceNameDarkAqua];
    NSWindow *light = appearance_reference(owner.window.styleMask, NSAppearanceNameAqua);
    NSWindow *dark = appearance_reference(owner.window.styleMask, NSAppearanceNameDarkAqua);
    // Both directions and a repeated transition must replace the inherited OS theme.
    for (NSNumber *darkMode in @[@NO, @YES, @NO]) {
        gfx_window_action(pointer, 10, darkMode.boolValue, 0);
        assert(!owner.window.keyWindow && !owner.window.mainWindow);
        NSString *name = darkMode.boolValue ? NSAppearanceNameDarkAqua : NSAppearanceNameAqua;
        assert([owner.window.effectiveAppearance.name isEqualToString:name]);
        for (NSNumber *kind in @[@(NSWindowCloseButton), @(NSWindowMiniaturizeButton), @(NSWindowZoomButton)]) {
            NSButton *button = [owner.window standardWindowButton:kind.unsignedIntegerValue];
            assert([button.effectiveAppearance.name isEqualToString:name]);
            NSBitmapImageRep *lightPixels = button_pixels(light, kind.unsignedIntegerValue);
            NSBitmapImageRep *darkPixels = button_pixels(dark, kind.unsignedIntegerValue);
            // Negative control: a blank capture or ineffective theme must never pass.
            assert(!same_button_pixels(lightPixels, darkPixels));
            assert(same_button_pixels(button_pixels(owner.window, kind.unsignedIntegerValue),
                darkMode.boolValue ? darkPixels : lightPixels));
        }
    }
    [light close];
    [dark close];
    gfx_window_drop(pointer);
}
