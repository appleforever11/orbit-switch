// Run in a standalone fixture bundle. Keep the launch request local to this
// test and never activate a UI on the developer's desktop.
#import <Cocoa/Cocoa.h>
#define CHECK(x) do { if (!(x)) { fprintf(stderr,"Failed at %d: %s\n",__LINE__,#x); exit(1); } } while(0)

static NSInteger launches;
static void (^pending)(NSRunningApplication *,NSError *);
@interface TestWorkspace : NSObject
+ (instancetype)sharedWorkspace;
- (void)openApplicationAtURL:(NSURL *)url configuration:(NSWorkspaceOpenConfiguration *)configuration
           completionHandler:(void (^)(NSRunningApplication *, NSError *))callback;
@end
@implementation TestWorkspace
+ (instancetype)sharedWorkspace { return [self new]; }
- (void)openApplicationAtURL:(NSURL *)url configuration:(NSWorkspaceOpenConfiguration *)configuration
           completionHandler:(void (^)(NSRunningApplication *, NSError *))callback {
    CHECK([url isEqual:NSBundle.mainBundle.bundleURL]);
    CHECK(configuration.createsNewApplicationInstance);
    CHECK(configuration.arguments.count == 0);
    launches++;
    pending = callback;
}
@end
#define NSWorkspace TestWorkspace
#import "../AgentBar.m"
#undef NSWorkspace

char *orbit_snapshot(void *ctx, const char *action) {
    CHECK(!ctx && !action);
    return strdup("{\"summary\":\"Test\",\"input\":\"Idle\",\"clients\":[]}");
}
void orbit_free_snapshot(char *p) { free(p); }

static void settle(void) {
    NSDate *until = [NSDate dateWithTimeIntervalSinceNow:0.12];
    while ([until timeIntervalSinceNow] > 0)
        [NSRunLoop.mainRunLoop runMode:NSDefaultRunLoopMode beforeDate:until];
}

int main(void) {
    @autoreleasepool {
        [NSApplication sharedApplication];
        [NSApp setActivationPolicy:NSApplicationActivationPolicyAccessory];
        OrbitBar *bar = [OrbitBar new];
        NSApp.delegate = bar;
        [NSApp finishLaunching];
        NSMenu *menu = [NSMenu new];
        [bar menuNeedsUpdate:menu];
        NSMenuItem *item = [menu itemWithTitle:@"Open Orbit"];
        CHECK(item.target == bar && item.action == @selector(openOrbit:));
        CHECK(launches == 0);

        NSAppleEventDescriptor *event = [NSAppleEventDescriptor
            appleEventWithEventClass:kCoreEventClass eventID:kAEReopenApplication
            targetDescriptor:[NSAppleEventDescriptor descriptorWithProcessIdentifier:getpid()]
            returnID:kAutoGenerateReturnID transactionID:kAnyTransactionID];
        [event sendEventWithOptions:NSAppleEventSendNoReply timeout:1 error:NULL];
        settle();
        CHECK(launches == 1 && bar.openingWindow);
        [bar applicationShouldHandleReopen:NSApp hasVisibleWindows:YES];
        [bar openOrbit:item];
        CHECK(launches == 1);
        pending(nil, [NSError errorWithDomain:@"Expected test error" code:1 userInfo:nil]);
        settle();
        CHECK(!bar.openingWindow);
        [bar openOrbit:item];
        CHECK(launches == 2);
        pending(nil,nil);
        settle();
        CHECK(!bar.openingWindow);
        NSApp.delegate = nil;
        puts("PASS: idle receiver, macOS reopen event, coalesced clicks, retry from Open Orbit");
    }
}
