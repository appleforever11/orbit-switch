// AppKit owns the menu and controls. Rust owns all preferences and persistence.
// Each control sends just its own change, never a stale copy of the other fields.
#import <Cocoa/Cocoa.h>

typedef void (^OrbitChange)(int, int);
enum { Lighting, Artwork, Cover, Mount, Daily, Notifications, Updates, Choose, Reset };
typedef struct {
    int lighting, artwork, cover, mount, daily, notifications, updates, switch2, loading;
} OrbitPreferences;

@interface OrbitSettingsWindow : NSWindow
@end
@implementation OrbitSettingsWindow
- (BOOL)performKeyEquivalent:(NSEvent *)event {
    if ((event.modifierFlags & NSEventModifierFlagDeviceIndependentFlagsMask) == NSEventModifierFlagCommand &&
        [event.charactersIgnoringModifiers isEqualToString:@"w"]) {
        [self performClose:nil];
        return YES;
    }
    return [super performKeyEquivalent:event];
}
@end

@interface OrbitSettings : NSWindowController
@property (copy) OrbitChange change;
@property (strong) NSMenuItem *item, *separator;
@property (strong) NSMutableDictionary<NSNumber *, NSControl *> *controls;
@property OrbitPreferences state;
- (void)refresh;
@end

@implementation OrbitSettings
- (instancetype)initWithChange:(OrbitChange)change {
    // A named controller defers construction until its window is requested.
    // loadWindow below supplies the view tree programmatically.
    if (!(self = [super initWithWindowNibName:@"OrbitSettings"])) return nil;
    _change = [change copy];
    _controls = [NSMutableDictionary dictionary];
    NSMenu *menu = NSApp.mainMenu.itemArray.firstObject.submenu;
    if (!menu) return nil;
    NSInteger index = -1;
    // winit inserts a separator after About. Sparkle may also have added an item.
    for (NSMenuItem *entry in menu.itemArray) {
        if (entry.isSeparatorItem) { index = [menu indexOfItem:entry] + 1; break; }
    }
    if (index < 0) index = menu.numberOfItems;
    _item = [[NSMenuItem alloc] initWithTitle:@"Settings…" action:@selector(toggle:) keyEquivalent:@","];
    _item.keyEquivalentModifierMask = NSEventModifierFlagCommand;
    _item.target = self;
    [menu insertItem:_item atIndex:index];
    _separator = NSMenuItem.separatorItem;
    [menu insertItem:_separator atIndex:index+1];
    return self;
}
- (void)dealloc {
    [_item.menu removeItem:_item];
    [_separator.menu removeItem:_separator];
}
- (void)toggle:(id)sender {
    if (self.isWindowLoaded && self.window.isKeyWindow) {
        [self close];
    } else {
        [self showWindow:sender];
        [self.window makeKeyAndOrderFront:sender];
    }
}
- (void)changed:(NSControl *)sender {
    int value = 0;
    if ([sender isKindOfClass:NSSwitch.class]) value = ((NSSwitch *)sender).state == NSControlStateValueOn;
    if ([sender isKindOfClass:NSPopUpButton.class]) value = (int)((NSPopUpButton *)sender).selectedTag;
    self.change((int)sender.tag, value);
}
- (void)wire:(NSControl *)control key:(int)key label:(NSString *)label {
    control.tag = key;
    control.target = self;
    control.action = @selector(changed:);
    [control setAccessibilityLabel:label];
    self.controls[@(key)] = control;
}
- (NSView *)row:(NSString *)label key:(int)key {
    NSTextField *text = [NSTextField labelWithString:label];
    NSControl *control;
    if (key == Lighting) {
        NSPopUpButton *popup = [[NSPopUpButton alloc] initWithFrame:NSZeroRect pullsDown:NO];
        [popup addItemsWithTitles:@[@"Graphite", @"Twilight", @"Lagoon", @"Silver"]];
        for (NSInteger i=0; i<4; ++i) [popup itemAtIndex:i].tag = (i + 3) % 4;
        control = popup;
    } else {
        control = [[NSSwitch alloc] initWithFrame:NSZeroRect];
    }
    [self wire:control key:key label:label];
    NSStackView *row = [NSStackView stackViewWithViews:@[text, [NSView new], control]];
    row.alignment = NSLayoutAttributeCenterY;
    [row.widthAnchor constraintEqualToConstant:404].active = YES;
    [row.heightAnchor constraintGreaterThanOrEqualToConstant:26].active = YES;
    return row;
}
- (NSView *)section:(NSString *)title rows:(NSArray<NSView *> *)rows {
    NSStackView *stack = [NSStackView stackViewWithViews:rows];
    stack.orientation = NSUserInterfaceLayoutOrientationVertical;
    stack.spacing = 10;
    stack.edgeInsets = NSEdgeInsetsMake(12, 14, 12, 14);
    NSBox *box = [NSBox new];
    box.titlePosition = NSNoTitle;
    box.contentViewMargins = NSZeroSize;
    box.contentView = stack;
    [box.widthAnchor constraintEqualToConstant:436].active = YES;
    [box.heightAnchor constraintEqualToConstant:stack.fittingSize.height + 4].active = YES;
    NSTextField *header = [NSTextField labelWithString:title];
    header.font = [NSFont boldSystemFontOfSize:NSFont.systemFontSize];
    NSStackView *section = [NSStackView stackViewWithViews:@[header, box]];
    section.orientation = NSUserInterfaceLayoutOrientationVertical;
    section.alignment = NSLayoutAttributeLeading;
    section.spacing = 7;
    return section;
}
- (void)loadWindow {
    NSButton *choose = [NSButton buttonWithTitle:@"Choose…" target:nil action:nil];
    NSButton *reset = [NSButton buttonWithTitle:@"Reset" target:nil action:nil];
    [self wire:choose key:Choose label:@"Choose wallpaper"];
    [self wire:reset key:Reset label:@"Reset wallpaper"];
    NSTextField *title = [NSTextField labelWithString:@"Wallpaper for this session"];
    NSStackView *photo = [NSStackView stackViewWithViews:@[title, [NSView new], choose, reset]];
    [photo.widthAnchor constraintEqualToConstant:404].active = YES;
    photo.alignment = NSLayoutAttributeCenterY;
    NSView *studio = [self section:@"Gallery" rows:@[
        [self row:@"Studio lighting" key:Lighting],
        [self row:@"Show screen artwork" key:Artwork],
        [self row:@"Raise Switch 2 game card cover" key:Cover], photo]];
    NSMutableArray *rows = [@[
        [self row:@"Mount microSD in Finder on connection" key:Mount],
        [self row:@"Check homebrew daily while Orbit is open" key:Daily],
        [self row:@"Send completion notifications" key:Notifications]] mutableCopy];
    if (_state.updates >= 0) [rows addObject:[self row:@"Automatically check for Orbit updates" key:Updates]];
    NSView *general = [self section:@"Connections and updates" rows:rows];
    NSStackView *content = [NSStackView stackViewWithViews:@[studio, general]];
    content.orientation = NSUserInterfaceLayoutOrientationVertical;
    content.spacing = 20;
    content.edgeInsets = NSEdgeInsetsMake(18, 24, 24, 24);
    NSSize size = content.fittingSize;
    NSWindow *window = [[OrbitSettingsWindow alloc]
        initWithContentRect:NSMakeRect(0, 0, size.width, size.height)
        styleMask:NSWindowStyleMaskTitled | NSWindowStyleMaskClosable
        backing:NSBackingStoreBuffered defer:NO];
    window.title = @"Orbit Settings";
    window.releasedWhenClosed = NO;
    window.contentView = content;
    [window center];
    self.window = window;
    [self refresh];
}
- (void)refresh {
    if (!self.isWindowLoaded) return;
    [(NSPopUpButton *)self.controls[@(Lighting)] selectItemWithTag:_state.lighting];
    int values[] = {0, _state.artwork, _state.cover, _state.mount, _state.daily, _state.notifications, _state.updates};
    for (int key=Artwork; key<=Updates; key++)
        ((NSSwitch *)self.controls[@(key)]).state = values[key] > 0 ? NSControlStateValueOn : NSControlStateValueOff;
    self.controls[@(Cover)].enabled = _state.switch2;
    self.controls[@(Choose)].enabled = self.controls[@(Reset)].enabled = !_state.loading;
}
@end

void *orbit_settings_create(OrbitChange change) {
    return (__bridge_retained void *)[[OrbitSettings alloc] initWithChange:change];
}
void orbit_settings_sync(void *ptr, OrbitPreferences prefs) {
    OrbitSettings *owner = (__bridge OrbitSettings *)ptr;
    owner.state = prefs;
    [owner refresh];
}
void orbit_settings_release(void *ptr) {
    OrbitSettings *owner = (__bridge_transfer OrbitSettings *)ptr;
    if (owner.isWindowLoaded) [owner close];
}
