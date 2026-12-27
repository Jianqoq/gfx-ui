#import <AppKit/AppKit.h>
#include <stdint.h>
typedef struct { uint32_t width, height; } GfxExtent;
// Borrowed UTF-8 data is copied by the Rust callback before returning.
typedef struct { uint32_t kind, code; uint64_t flags; double x,y; uint64_t a,b; const char *text; size_t text_len; } GfxEvent;
// Preserve full UTF-8 payloads, including NUL, while the synchronous callback borrows NSString.
static inline GfxEvent withText(GfxEvent event, NSString *text) {
    event.text = text.UTF8String;
    event.text_len = [text lengthOfBytesUsingEncoding:NSUTF8StringEncoding];
    return event;
}
typedef void (*GfxCallback)(void *, const GfxEvent *);
@interface GfxOwner : NSObject <NSWindowDelegate>
@property NSWindow *window;
@property NSMenu *helpMenu;
@property NSMenuItem *helpMenuItem;
@property NSView *view;
@property NSSize minimumPhysicalSize;
@property BOOL repaint;
@property NSEvent *lastMouseDown;
@property void *context;
@property GfxCallback callback;
@property void (*releaseContext)(void *);
@property uint64_t accessibilityId;
@property void (*releaseAccessibility)(uint64_t);
- (void)emit:(GfxEvent)event;
- (void)updateMinimumSize;
@end
@interface GfxView : NSView <NSTextInputClient>
@property(weak) GfxOwner *owner;
@property NSMutableAttributedString *marked;
@property NSRange selection;
@property NSRect caret;
@property BOOL imeAllowed;
@property NSTrackingArea *tracking;
- (void)cancelComposition;
- (void)paint;
@end
