// Standalone harness. Include the private bridge to inspect its real AppKit
// controls without exposing a test-only API to the Rust host.
#import "../Settings.m"

#define CHECK(condition) do { if (!(condition)) { \
    fprintf(stderr, "%s:%d: %s\n", __FILE__, __LINE__, #condition); exit(1); \
} } while (0)

// Only this test executable contains the category. Keep the real window
// invisible from its creation and model focus without taking it from the user.
static BOOL simulateFocus;
@implementation OrbitSettingsWindow (NonactivatingTest)
- (instancetype)initWithContentRect:(NSRect)rect styleMask:(NSWindowStyleMask)style
        backing:(NSBackingStoreType)backing defer:(BOOL)defer {
    if ((self = [super initWithContentRect:rect styleMask:style backing:backing defer:defer])) {
        self.alphaValue = 0;
        self.ignoresMouseEvents = YES;
        self.animationBehavior = NSWindowAnimationBehaviorNone;
    }
    return self;
}
- (BOOL)isKeyWindow { return simulateFocus && self.isVisible; }
@end

static NSEvent *command(NSString *character, unsigned short keyCode) {
    return [NSEvent keyEventWithType:NSEventTypeKeyDown location:NSZeroPoint
        modifierFlags:NSEventModifierFlagCommand timestamp:0 windowNumber:0 context:nil
        characters:character charactersIgnoringModifiers:character isARepeat:NO keyCode:keyCode];
}

static void checkLayout(OrbitSettings *owner) {
    NSView *content = owner.window.contentView;
    [content layoutSubtreeIfNeeded];
    NSMutableArray<NSValue *> *frames = [NSMutableArray array];
    for (NSControl *control in owner.controls.allValues) {
        CHECK(control.window == owner.window);
        CHECK(!control.hiddenOrHasHiddenAncestor && control.accessibilityLabel.length);
        NSRect frame = [control convertRect:control.bounds toView:content];
        CHECK(!NSIsEmptyRect(frame) && NSContainsRect(content.bounds, frame));
        CHECK(NSContainsRect(NSInsetRect(control.visibleRect, -1, -1), control.bounds));
        CHECK(frame.size.width + 1 >= control.intrinsicContentSize.width);
        CHECK(frame.size.height + 1 >= control.intrinsicContentSize.height);
        for (NSValue *other in frames) CHECK(!NSIntersectsRect(frame, other.rectValue));
        [frames addObject:[NSValue valueWithRect:frame]];
    }
    // Labels may compress even if every switch and button fits.
    NSMutableArray<NSView *> *queue = [NSMutableArray arrayWithObject:content];
    int labels = 0;
    while (queue.count) {
        NSView *view = queue.lastObject;
        [queue removeLastObject];
        if ([view isKindOfClass:NSTextField.class]) {
            NSRect frame = [view convertRect:view.bounds toView:content];
            CHECK(!view.hiddenOrHasHiddenAncestor && NSContainsRect(content.bounds, frame));
            CHECK(NSContainsRect(NSInsetRect(view.visibleRect, -1, -1), view.bounds));
            CHECK(frame.size.width + 1 >= view.intrinsicContentSize.width);
            CHECK(frame.size.height + 1 >= view.intrinsicContentSize.height);
            for (NSValue *other in frames) CHECK(!NSIntersectsRect(frame, other.rectValue));
            [frames addObject:[NSValue valueWithRect:frame]];
            labels++;
        } else if (![view isKindOfClass:NSControl.class]) {
            [queue addObjectsFromArray:view.subviews];
        }
    }
    CHECK(labels == (int)owner.controls.count + 1);
    printf("%lu controls, %d labels, %.0f x %.0f pt\n",
        (unsigned long)owner.controls.count, labels, NSWidth(content.bounds), NSHeight(content.bounds));
}

static void exercise(BOOL sparkle) {
    NSMenu *main = [[NSMenu alloc] initWithTitle:@"Main"];
    NSMenu *app = [[NSMenu alloc] initWithTitle:@"Orbit"];
    [main addItemWithTitle:@"Orbit" action:nil keyEquivalent:@""].submenu = app;
    [app addItemWithTitle:@"About Orbit" action:nil keyEquivalent:@""];
    if (sparkle) [app addItemWithTitle:@"Check for Updates…" action:nil keyEquivalent:@""];
    [app addItem:NSMenuItem.separatorItem];
    [app addItemWithTitle:@"Quit Orbit" action:nil keyEquivalent:@"q"];
    NSApp.mainMenu = main;
    NSArray *original = app.itemArray;
    __weak OrbitSettings *weakOwner;
    @autoreleasepool {
        __block int count = 0, key = -1, value = -1;
        void *handle = orbit_settings_create(^(int k, int v) { count++; key = k; value = v; });
        OrbitSettings *owner = (__bridge OrbitSettings *)handle;
        weakOwner = owner;
        CHECK(owner && !owner.isWindowLoaded && app.numberOfItems == (NSInteger)original.count + 2);
        NSMenuItem *item = [app itemWithTitle:@"Settings…"];
        CHECK(item.target == owner && [item.keyEquivalent isEqualToString:@","]);
        CHECK(item.keyEquivalentModifierMask == NSEventModifierFlagCommand);
        OrbitPreferences prefs = {0, 1, 1, 0, 1, 0, sparkle ? 1 : -1, 0, 1};
        orbit_settings_sync(handle, prefs);
        CHECK(!owner.isWindowLoaded && owner.controls.count == 0);
        // Dispatch locally to the menu, without posting any system input.
        CHECK([main performKeyEquivalent:command(@",", 43)]);
        CHECK(owner.isWindowLoaded);
        NSWindow *window = owner.window;
        CHECK(window.isVisible && window.alphaValue == 0 && !NSApp.isActive);
        CHECK([main performKeyEquivalent:command(@",", 43)]);
        CHECK(owner.window == window && window.isVisible);
        simulateFocus = YES;
        CHECK([main performKeyEquivalent:command(@",", 43)] && !window.isVisible);
        simulateFocus = NO;
        CHECK([main performKeyEquivalent:command(@",", 43)] && window.isVisible);
        CHECK(owner.controls.count == (sparkle ? 9 : 8));
        CHECK((owner.controls[@(Updates)] != nil) == sparkle);
        CHECK(!owner.controls[@(Cover)].enabled);
        CHECK(!owner.controls[@(Choose)].enabled && !owner.controls[@(Reset)].enabled);
        CHECK(((NSSwitch *)owner.controls[@(Artwork)]).state == NSControlStateValueOn);
        CHECK(((NSSwitch *)owner.controls[@(Mount)]).state == NSControlStateValueOff);
        CHECK([((NSPopUpButton *)owner.controls[@(Lighting)]).title isEqualToString:@"Twilight"]);
        checkLayout(owner);
        prefs.switch2 = 1;
        prefs.loading = 0;
        prefs.lighting = 3;
        orbit_settings_sync(handle, prefs);
        CHECK(count == 0 && owner.controls[@(Cover)].enabled);
        CHECK(owner.controls[@(Choose)].enabled && owner.controls[@(Reset)].enabled);
        CHECK([((NSPopUpButton *)owner.controls[@(Lighting)]).title isEqualToString:@"Graphite"]);
        for (NSNumber *index in owner.controls) {
            NSControl *control = owner.controls[index];
            int expected = 0;
            if (index.intValue == Lighting) {
                expected = 2;
                CHECK([(NSPopUpButton *)control selectItemWithTag:expected]);
            } else if ([control isKindOfClass:NSSwitch.class]) {
                NSSwitch *toggle = (NSSwitch *)control;
                expected = toggle.state == NSControlStateValueOff;
                toggle.state = expected;
            }
            int before = count;
            CHECK([control sendAction:control.action to:control.target]);
            CHECK(count == before + 1 && key == index.intValue && value == expected);
        }
        CHECK([window performKeyEquivalent:command(@"w", 13)] && !window.isVisible);
        [app performActionForItemAtIndex:[app indexOfItem:item]];
        CHECK(owner.window == window && window.isVisible);
        orbit_settings_release(handle);
        CHECK(!window.isVisible);
    }
    CHECK(!weakOwner && [app.itemArray isEqualToArray:original]);
}

int main(void) {
    @autoreleasepool {
        [NSApplication sharedApplication];
        if (NSApp.activationPolicy != NSApplicationActivationPolicyProhibited)
            [NSApp setActivationPolicy:NSApplicationActivationPolicyProhibited];
        CHECK(NSApp.activationPolicy == NSApplicationActivationPolicyProhibited);
        exercise(NO);
        exercise(YES);
        puts("Orbit Settings smoke test passed");
    }
    return 0;
}
