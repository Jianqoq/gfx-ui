// Native menu items emit IDs; Rust command routing still enforces focus, modal and enabled state.
static void removeHelpMenu(GfxOwner *owner) {
    if (NSApp.helpMenu == owner.helpMenu) NSApp.helpMenu = nil;
    if (owner.helpMenuItem.menu) [owner.helpMenuItem.menu removeItem:owner.helpMenuItem];
}
static void publishHelpMenu(GfxOwner *owner) {
    if (!owner.helpMenu) return;
    NSMenu *main = NSApp.mainMenu;
    if (!main) {
        main = [[NSMenu alloc] initWithTitle:@""];
        NSMenuItem *app = [[NSMenuItem alloc] initWithTitle:@"" action:nil keyEquivalent:@""];
        app.submenu = [[NSMenu alloc] initWithTitle:NSProcessInfo.processInfo.processName];
        [main addItem:app];
        NSApp.mainMenu = main;
    }
    NSMenu *previous = NSApp.helpMenu;
    if (previous != owner.helpMenu) {
        for (NSMenuItem *item in main.itemArray) {
            if (item.submenu == previous && previous) [main removeItem:item];
        }
    }
    if (!owner.helpMenuItem.menu) [main addItem:owner.helpMenuItem];
    NSApp.helpMenu = owner.helpMenu;
}
@interface GfxOwner (HelpMenu)
- (void)invokeHelpCommand:(NSMenuItem *)sender;
@end
@implementation GfxOwner (HelpMenu)
- (void)invokeHelpCommand:(NSMenuItem *)sender {
    NSString *command = sender.representedObject;
    if (sender.enabled && command) [self emit:withText((GfxEvent){.kind=14},command)];
}
@end
void gfx_help_menu_begin(void *p, const char *title, size_t title_len) { onMain(^{
    GfxOwner *owner = (__bridge GfxOwner *)p;
    if (!owner.helpMenu) {
        owner.helpMenu = [[NSMenu alloc] initWithTitle:@""];
        owner.helpMenu.autoenablesItems = NO;
        owner.helpMenuItem = [[NSMenuItem alloc] initWithTitle:@"" action:nil keyEquivalent:@""];
        owner.helpMenuItem.submenu = owner.helpMenu;
    }
    owner.helpMenu.title = [[NSString alloc] initWithBytes:title length:title_len encoding:NSUTF8StringEncoding];
    owner.helpMenuItem.title = owner.helpMenu.title;
    [owner.helpMenu removeAllItems];
}); }
void gfx_help_menu_add(void *p, const char *id, size_t id_len, const char *label, size_t label_len, bool enabled, bool checked) { onMain(^{
    GfxOwner *owner = (__bridge GfxOwner *)p;
    NSString *title = [[NSString alloc] initWithBytes:label length:label_len encoding:NSUTF8StringEncoding];
    NSMenuItem *item = [[NSMenuItem alloc] initWithTitle:title action:@selector(invokeHelpCommand:) keyEquivalent:@""];
    item.target = owner;
    item.representedObject = [[NSString alloc] initWithBytes:id length:id_len encoding:NSUTF8StringEncoding];
    item.enabled = enabled;
    item.state = checked ? NSControlStateValueOn : NSControlStateValueOff;
    [owner.helpMenu addItem:item];
}); }
void gfx_help_menu_publish(void *p) { onMain(^{
    GfxOwner *owner = (__bridge GfxOwner *)p;
    // Inactive updates must not replace the active window's menu.
    if (owner.window.isKeyWindow || !NSApp.helpMenu || NSApp.helpMenu == owner.helpMenu)
        publishHelpMenu(owner);
}); }
