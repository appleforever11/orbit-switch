#import <Cocoa/Cocoa.h>
#import <libproc.h>
#import <sys/socket.h>
#import <sys/sysctl.h>
#import <sys/un.h>
extern int csops(pid_t,unsigned int,void*,size_t);
extern int csops_audittoken(pid_t,unsigned int,void*,size_t,audit_token_t *);
extern char *orbit_snapshot(void *, const char *);
extern void orbit_free_snapshot(char *);

// Pin the actual bridge and host process code directory hashes, never the MCP label.
int orbit_parent(int pid,char *path,unsigned char *hash) {
    struct proc_bsdinfo info={0};
    if(proc_pidinfo(pid,PROC_PIDTBSDINFO,0,&info,sizeof(info))!=sizeof(info))return 0;
    if(proc_pidpath(pid,path,PROC_PIDPATHINFO_MAXSIZE)<=0 || csops(pid,5,hash,20))return 0;
    return info.pbi_ppid;
}
@interface OrbitBar:NSObject<NSMenuDelegate, NSApplicationDelegate>
@property void *ctx;
@property BOOL openingWindow;
@property(strong) NSRunningApplication *windowApp;
@property(strong) NSStatusItem *item;
@property(strong) NSDictionary *snapshot;
@property(strong) NSMenuItem *headline;
@property(strong) NSMenuItem *pad;
@property(strong) NSMutableDictionary *rows;
@end
@implementation OrbitBar
// LaunchServices can send a Dock or Finder reopen to this windowless receiver.
// Only an explicit reopen or menu click should ever bring up the desktop UI.
- (BOOL)applicationShouldHandleReopen:(NSApplication *)sender hasVisibleWindows:(BOOL)visible {
    [self openOrbit:sender];
    return NO;
}
- (void)openOrbit:(id)sender {
    if (self.openingWindow) return;
    NSBundle *bundle = NSBundle.mainBundle;
    NSURL *url = bundle.bundleURL;
    if (!bundle.bundleIdentifier || ![url.pathExtension isEqualToString:@"app"]) return;
    NSRunningApplication *gui = self.windowApp;
    if (!gui || gui.terminated) {
        gui = nil;
        for (NSRunningApplication *candidate in
             [NSRunningApplication runningApplicationsWithBundleIdentifier:bundle.bundleIdentifier]) {
            if (candidate.processIdentifier == NSProcessInfo.processInfo.processIdentifier ||
                candidate.terminated || candidate.activationPolicy != NSApplicationActivationPolicyRegular ||
                ![candidate.bundleURL.URLByResolvingSymlinksInPath isEqual:url.URLByResolvingSymlinksInPath]) continue;
            gui = candidate;
            break;
        }
    }
    if (gui) {
        self.windowApp = gui;
        if (@available(macOS 14.0, *)) [NSApp yieldActivationToApplication:gui];
        [gui activateWithOptions:NSApplicationActivateAllWindows];
        return;
    }
    self.openingWindow = YES;
    NSWorkspaceOpenConfiguration *config = NSWorkspaceOpenConfiguration.configuration;
    config.createsNewApplicationInstance = YES;
    [NSWorkspace.sharedWorkspace openApplicationAtURL:url configuration:config
        completionHandler:^(NSRunningApplication *app, NSError *error) {
            dispatch_async(dispatch_get_main_queue(), ^{
                self.openingWindow = NO;
                self.windowApp = app;
                if (error) NSLog(@"Orbit window launch failed (%@ %ld)", error.domain, (long)error.code);
            });
        }];
}
-(void)refresh:(NSString *)action {
    char *raw=orbit_snapshot(self.ctx,action.UTF8String);
    if(!raw)return;
    NSData *d=[NSData dataWithBytes:raw length:strlen(raw)];
    orbit_free_snapshot(raw);
    NSDictionary *s=[NSJSONSerialization JSONObjectWithData:d options:0 error:nil];
    if(!s)return;
    self.snapshot=s;
    self.item.button.title=s[@"title"];
    self.item.button.toolTip=s[@"summary"];
    self.headline.title=s[@"summary"];
    self.pad.title=s[@"input"];
    for(NSString *key in self.rows) [self.rows[key] setTitle:s[@"live"][key]?:@"Disconnected"];
}
-(void)choose:(NSMenuItem*)sender {
    [self refresh:sender.representedObject];
    if([sender.representedObject isEqual:@"quit"] && [self.snapshot[@"quit"] boolValue]) {
        [NSApp stop:nil];
        [NSApp postEvent:[NSEvent otherEventWithType:NSEventTypeApplicationDefined location:NSZeroPoint modifierFlags:0 timestamp:0 windowNumber:0 context:nil subtype:0 data1:0 data2:0] atStart:NO];
    }
}
-(NSMenuItem *)add:(NSMenu *)m title:(NSString *)t cmd:(NSString *)cmd checked:(BOOL)on {
    NSMenuItem *i=[m addItemWithTitle:t action:cmd?@selector(choose:):NULL keyEquivalent:@""];
    i.target=self;i.representedObject=cmd;i.state=on?NSControlStateValueOn:NSControlStateValueOff;
    return i;
}
-(void)menuNeedsUpdate:(NSMenu*)m {
    [self refresh:nil];
    [m removeAllItems];self.rows=[NSMutableDictionary dictionary];
    NSDictionary *s=self.snapshot;
    NSMenuItem *open=[m addItemWithTitle:@"Open Orbit" action:@selector(openOrbit:) keyEquivalent:@""];
    open.target=self;
    [m addItem:NSMenuItem.separatorItem];
    self.headline=[self add:m title:s[@"summary"] cmd:nil checked:NO];
    self.pad=[self add:m title:s[@"input"] cmd:nil checked:NO];
    [self add:m title:@"Emergency Stop — Block All & Forget Access" cmd:@"stop" checked:NO];
    [self add:m title:@"Allow USB input this connection" cmd:[s[@"ready"] boolValue]?@"arm":nil checked:[s[@"armed"] boolValue]];
    [m addItem:NSMenuItem.separatorItem];
    if(![s[@"clients"] count])[self add:m title:@"No agents registered" cmd:nil checked:NO];
    for(NSDictionary *c in s[@"clients"]){
        NSString *key=c[@"key"];
        NSMenuItem *row=[self add:m title:s[@"live"][key] cmd:nil checked:NO];
        self.rows[key]=row;
        NSMenu *sub=[[NSMenu alloc]initWithTitle:@"Access"];
        row.submenu=sub;
        [self add:sub title:c[@"host"] cmd:nil checked:NO];
        [self add:sub title:@"This connection only" cmd:nil checked:NO];
        for(NSArray *p in c[@"choices"]){
            [self add:sub title:p[0] cmd:[s[@"connected"] boolValue]?[key stringByAppendingString:p[1]]:nil checked:[p[2] boolValue]];
        }
        [sub addItem:NSMenuItem.separatorItem];
        if([c[@"trustedHost"] boolValue]){
            if ([c[@"full"] boolValue]) {
                [self add:sub title:@"Full access saved · input only while in control" cmd:nil checked:YES];
            }else{
                [self add:sub title:@"Remember full access including files and controller" cmd:[key stringByAppendingString:@"full"] checked:NO];
            }
        }
        if([c[@"full"] boolValue]) {
            [self add:sub title:@"Includes recording and extended SD writes" cmd:nil checked:NO];
        } else if([c[@"profile"] boolValue]){
            [self add:sub title:@"Custom permissions saved" cmd:nil checked:YES];
        } else if([c[@"trustedHost"] boolValue]){
            [self add:sub title:@"Remember viewing for this app" cmd:[key stringByAppendingString:@"view"] checked:[c[@"remember"] intValue]>=1];
            [self add:sub title:@"Remember viewing + eligibility to request control" cmd:[key stringByAppendingString:@"operator"] checked:[c[@"remember"] intValue]==2];
        }
        [self add:sub title:@"Revoke access and forget this app" cmd:[key stringByAppendingString:@"revoke"] checked:NO];
        [self add:m title:c[@"rights"] cmd:nil checked:NO].indentationLevel=1;
    }
    [m addItem:NSMenuItem.separatorItem];
    if([s[@"error"] length])[self add:m title:s[@"error"] cmd:nil checked:NO];
    [self add:m title:@"Start at login" cmd:@"login" checked:[s[@"login"] boolValue]];
    [self add:m title:@"Quit USB Receiver and Pause Auto-Start" cmd:@"quit" checked:NO];
}
@end
void orbit_bar(void *ctx){
    @autoreleasepool {
        [NSApplication sharedApplication];
        [NSApp setActivationPolicy:NSApplicationActivationPolicyAccessory];
        OrbitBar *bar=[OrbitBar new];bar.ctx=ctx;
        NSApp.delegate=bar;
        bar.item=[NSStatusBar.systemStatusBar statusItemWithLength:NSVariableStatusItemLength];
        NSMenu *menu=[NSMenu new];menu.delegate=bar;bar.item.menu=menu;
        [bar refresh:nil];
        NSTimer *t=[NSTimer timerWithTimeInterval:0.35 repeats:YES block:^(NSTimer *timer){(void)timer;[bar refresh:nil];}];
        [NSRunLoop.mainRunLoop addTimer:t forMode:NSRunLoopCommonModes];
        [NSApp run];[t invalidate];NSApp.delegate=nil;
    }
}

#import <Security/Security.h>

// KERN_PROCARGS2 contains argc, the executable path, NUL padding, argv and
// environment. Never interpret an environment string as a mode argument.
static bool orbit_desktop_args(const char *buf, size_t size, bool receiver) {
    int argc;
    if (size <= sizeof(argc)) return false;
    memcpy(&argc, buf, sizeof(argc));
    if (argc != 2 && (receiver || argc != 1)) return false;
    const char *end = buf + size;
    const char *p = memchr(buf + sizeof(argc), 0, size - sizeof(argc));
    if (!p) return false;
    while (p < end && !*p) p++;
    // An empty argv[0] can cause the mode flag to be mistaken for argv[0].
    if (p == end || *p == '-') return false;
    p = memchr(p, 0, end - p);
    if (!p) return false;
    if (argc == 1) return !receiver;
    p++;
    if (p == end || !memchr(p, 0, end - p)) return false;
    if (receiver) return strcmp(p, "--background-agent") == 0;
    // Older LaunchServices may append -psn_<high>_<low>.
    if (strncmp(p, "-psn_", 5)) return false;
    p += 5;
    size_t high = strspn(p, "0123456789");
    if (!high || p[high] != '_') return false;
    p += high + 1;
    size_t low = strspn(p, "0123456789");
    return low && !p[low];
}

static bool orbit_desktop_role(pid_t pid, bool receiver) {
    int mib[] = { CTL_KERN, KERN_PROCARGS2, pid };
    size_t size = ARG_MAX;
    char *buf = malloc(size);
    if (!buf) return false;
    bool valid = false;
    if (sysctl(mib, 3, buf, &size, NULL, 0) == 0 && size <= ARG_MAX) {
        valid = orbit_desktop_args(buf, size, receiver);
        memset_s(buf, ARG_MAX, 0, size);
    }
    free(buf);
    return valid;
}

// The GUI, receiver and MCP bridges share an executable. Require a live
// same-build peer in the opposite role, including on GUI-initiated sockets.
// Pin the audit token across the PID-based path and argument reads.
bool orbit_desktop_peer(int fd, bool expect_receiver) {
    @autoreleasepool {
        pid_t pid = 0;
        uid_t uid;
        gid_t gid;
        audit_token_t token;
        socklen_t pidLen = sizeof(pid), tokenLen = sizeof(token);
        if (getsockopt(fd, SOL_LOCAL, LOCAL_PEERPID, &pid, &pidLen) ||
            pidLen != sizeof(pid) || pid <= 0 || pid == getpid() ||
            getsockopt(fd, SOL_LOCAL, LOCAL_PEERTOKEN, &token, &tokenLen) ||
            tokenLen != sizeof(token) || getpeereid(fd, &uid, &gid) || uid != geteuid())
            return false;

        char ours[PROC_PIDPATHINFO_MAXSIZE], theirs[PROC_PIDPATHINFO_MAXSIZE];
        unsigned char localHash[20], peerHash[20];
        if (proc_pidpath(getpid(), ours, sizeof(ours)) <= 0 ||
            proc_pidpath(pid, theirs, sizeof(theirs)) <= 0 || strcmp(ours, theirs) ||
            csops(getpid(), 5 /* CS_OPS_CDHASH */, localHash, sizeof(localHash)) ||
            csops_audittoken(pid, 5, peerHash, sizeof(peerHash), &token) ||
            memcmp(localHash, peerHash, sizeof(localHash)) ||
            !orbit_desktop_role(pid, expect_receiver)) return false;

        NSDictionary *attributes = @{(__bridge NSString *)kSecGuestAttributeAudit:
            [NSData dataWithBytes:&token length:sizeof(token)]};
        SecCodeRef guest = NULL;
        SecRequirementRef requirement = NULL;
        bool valid =
            SecCodeCopyGuestWithAttributes(NULL, (__bridge CFDictionaryRef)attributes,
                                           kSecCSDefaultFlags, &guest) == errSecSuccess &&
            SecRequirementCreateWithString(CFSTR("anchor apple generic and identifier \"io.github.appleforever11.orbit-switch\""),
                                           kSecCSDefaultFlags, &requirement) == errSecSuccess &&
            SecCodeCheckValidity(guest, kSecCSDefaultFlags, requirement) == errSecSuccess;
        if (guest) CFRelease(guest);
        if (requirement) CFRelease(requirement);
        return valid;
    }
}

bool orbit_signed_droppy(int pid) {
    @autoreleasepool {
        NSDictionary *attributes = @{(__bridge NSString *)kSecGuestAttributePid: @(pid)};
        SecCodeRef guest = NULL;
        SecRequirementRef requirement = NULL;
        if (SecCodeCopyGuestWithAttributes(NULL, (__bridge CFDictionaryRef)attributes, kSecCSDefaultFlags, &guest) != errSecSuccess) return false;
        bool valid = SecRequirementCreateWithString(CFSTR("anchor apple generic and identifier \"iordv.Droppy\" and certificate leaf[subject.OU] = \"NARHG44L48\""), kSecCSDefaultFlags, &requirement) == errSecSuccess && SecCodeCheckValidity(guest,kSecCSDefaultFlags,requirement)==errSecSuccess;
        if (requirement) CFRelease(requirement);
        CFRelease(guest);
        return valid;
    }
}

// Updates may switch certificate classes within a single Apple team.
// Require independently valid, Apple-anchored Orbit code on both sides,
// plus exact running-to-disk identity for the older, signed rollback bundle.
// The Rust caller also pins its location, process, host and saved approval.
static bool orbit_team_transition(SecCodeRef own,SecCodeRef peer,int pid,SecRequirementRef orbit) {
    CFDictionaryRef selfInfo=NULL,peerInfo=NULL,diskInfo=NULL;
    SecStaticCodeRef disk=NULL;
    char path[PROC_PIDPATHINFO_MAXSIZE];
    bool match=false;
    if(proc_pidpath(pid,path,sizeof(path))<=0)return false;
    NSString *file=[NSString stringWithUTF8String:path];
    if(!file || ![file hasSuffix:@".bundle/Contents/MacOS/Orbit"] ||
       ![file isEqualToString:file.stringByResolvingSymlinksInPath])return false;
    if(SecStaticCodeCreateWithPath((__bridge CFURLRef)[NSURL fileURLWithPath:file],kSecCSDefaultFlags,&disk)==errSecSuccess &&
       SecStaticCodeCheckValidity(disk,kSecCSStrictValidate,orbit)==errSecSuccess &&
       SecCodeCopySigningInformation(own,kSecCSSigningInformation,&selfInfo)==errSecSuccess &&
       SecCodeCopySigningInformation(peer,kSecCSSigningInformation,&peerInfo)==errSecSuccess &&
       SecCodeCopySigningInformation(disk,kSecCSSigningInformation,&diskInfo)==errSecSuccess) {
        NSString *team=((__bridge NSDictionary *)selfInfo)[(__bridge NSString *)kSecCodeInfoTeamIdentifier];
        NSString *previous=((__bridge NSDictionary *)peerInfo)[(__bridge NSString *)kSecCodeInfoTeamIdentifier];
        NSData *running=((__bridge NSDictionary *)peerInfo)[(__bridge NSString *)kSecCodeInfoUnique];
        NSData *stored=((__bridge NSDictionary *)diskInfo)[(__bridge NSString *)kSecCodeInfoUnique];
        match=team.length>0 && [team isEqualToString:previous] && running.length==20 && [running isEqualToData:stored];
    }
    if(selfInfo)CFRelease(selfInfo);
    if(peerInfo)CFRelease(peerInfo);
    if(diskInfo)CFRelease(diskInfo);
    if(disk)CFRelease(disk);
    return match;
}

// Validate an already-running bridge after an Orbit upgrade. The receiver
// requires an explicit full profile for automatic cross-version restoration.
bool orbit_previous_bridge(int pid) {
    @autoreleasepool {
        SecCodeRef own = NULL, peer = NULL;
        SecStaticCodeRef executable = NULL;
        SecRequirementRef ownRequirement = NULL, anchor = NULL;
        struct proc_bsdinfo a = {0}, b = {0};
        if (proc_pidinfo(pid,PROC_PIDTBSDINFO,0,&a,sizeof(a)) != sizeof(a) ||
            proc_pidinfo(getpid(),PROC_PIDTBSDINFO,0,&b,sizeof(b)) != sizeof(b) ||
            a.pbi_uid != b.pbi_uid || a.pbi_start_tvsec >= b.pbi_start_tvsec) return false;
        NSDictionary *attributes = @{(__bridge NSString *)kSecGuestAttributePid:@(pid)};
        bool valid =
            SecCodeCopySelf(kSecCSDefaultFlags,&own) == errSecSuccess &&
            SecCodeCopyStaticCode(own,kSecCSDefaultFlags,&executable) == errSecSuccess &&
            SecCodeCopyDesignatedRequirement(executable,kSecCSDefaultFlags,&ownRequirement) == errSecSuccess &&
            SecRequirementCreateWithString(CFSTR("anchor apple generic and identifier \"io.github.appleforever11.orbit-switch\""),kSecCSDefaultFlags,&anchor) == errSecSuccess &&
            SecCodeCheckValidity(own,kSecCSDefaultFlags,anchor) == errSecSuccess &&
            SecCodeCopyGuestWithAttributes(NULL,(__bridge CFDictionaryRef)attributes,kSecCSDefaultFlags,&peer) == errSecSuccess &&
            SecCodeCheckValidity(peer,kSecCSDefaultFlags,anchor) == errSecSuccess &&
            (SecCodeCheckValidity(peer,kSecCSDefaultFlags,ownRequirement) == errSecSuccess ||
             orbit_team_transition(own,peer,pid,anchor));
        if (anchor) CFRelease(anchor);
        if (ownRequirement) CFRelease(ownRequirement);
        if (peer) CFRelease(peer);
        if (executable) CFRelease(executable);
        if (own) CFRelease(own);
        return valid;
    }
}

// Persist only identities that pass the Security framework's Apple-anchor
// requirement. kSecCodeInfoStatus is a flags word, not an OSStatus result.
static SecRequirementRef orbit_apple_anchor(void) {
    SecRequirementRef requirement = NULL;
    if (SecRequirementCreateWithString(CFSTR("anchor apple generic"), kSecCSDefaultFlags, &requirement) != errSecSuccess) return NULL;
    return requirement;
}
static bool orbit_copy_team(CFDictionaryRef info, char *team, int size) {
    NSString *identifier = ((__bridge NSDictionary *)info)[(__bridge NSString *)kSecCodeInfoTeamIdentifier];
    if (![identifier isKindOfClass:NSString.class] || !identifier.length || size <= 1) return false;
    return [identifier getCString:team maxLength:(NSUInteger)size encoding:NSASCIIStringEncoding];
}

// The Apple signing team of a running host process. False unless its code
// validates and carries a team, so remembered access follows a signed update.
int orbit_team(int pid, char *team, int size, char *identifier, int capacity) {
    @autoreleasepool {
        if (size < 1) return 0;
        NSDictionary *attributes = @{(__bridge NSString *)kSecGuestAttributePid: @(pid)};
        SecCodeRef guest = NULL;
        CFDictionaryRef info = NULL;
        if (SecCodeCopyGuestWithAttributes(NULL, (__bridge CFDictionaryRef)attributes, kSecCSDefaultFlags, &guest) != errSecSuccess) return 0;
        int valid = 0;
        SecRequirementRef requirement = orbit_apple_anchor();
        if (requirement && SecCodeCheckValidity(guest, kSecCSDefaultFlags, requirement) == errSecSuccess &&
            SecCodeCopySigningInformation(guest, kSecCSSigningInformation, &info) == errSecSuccess) {
            valid = orbit_copy_team(info, team, size);
            NSString *codeID = ((__bridge NSDictionary *)info)[(__bridge NSString *)kSecCodeInfoIdentifier];
            if (valid && [codeID isKindOfClass:NSString.class] && capacity > 1 &&
                ![codeID getCString:identifier maxLength:(NSUInteger)capacity encoding:NSUTF8StringEncoding])
                identifier[0] = 0;
            CFRelease(info);
        }
        if (requirement) CFRelease(requirement);
        CFRelease(guest);
        return valid;
    }
}

// Whether the validly signed binary on disk carries this exact code directory
// hash under an Apple signing team, which is written to team.
int orbit_disk_identity(const char *path, const unsigned char *hash, char *team, int size) {
    @autoreleasepool {
        if (size < 1 || !path || !hash) return 0;
        SecStaticCodeRef code = NULL;
        CFDictionaryRef info = NULL;
        if (SecStaticCodeCreateWithPath((__bridge CFURLRef)[NSURL fileURLWithPath:[NSString stringWithUTF8String:path]], kSecCSDefaultFlags, &code) != errSecSuccess) return 0;
        int valid = 0;
        SecRequirementRef requirement = orbit_apple_anchor();
        if (requirement && SecStaticCodeCheckValidity(code, kSecCSDefaultFlags, requirement) == errSecSuccess &&
            SecCodeCopySigningInformation(code, kSecCSSigningInformation, &info) == errSecSuccess) {
            NSData *unique = ((__bridge NSDictionary *)info)[(__bridge NSString *)kSecCodeInfoUnique];
            if (unique.length == 20 && memcmp(unique.bytes, hash, 20) == 0)
                valid = orbit_copy_team(info, team, size);
            CFRelease(info);
        }
        if (requirement) CFRelease(requirement);
        CFRelease(code);
        return valid;
    }
}

// Validate the live process, including the launcher used by Claude Desktop.
int orbit_claude_signed(int pid, int launcher) {
    @autoreleasepool {
        struct proc_bsdinfo info = {0};
        if (proc_pidinfo(pid, PROC_PIDTBSDINFO, 0, &info, sizeof(info)) != sizeof(info) ||
            info.pbi_uid != geteuid()) return 0;
        NSString *identifier = launcher ? @"disclaimer" : @"com.anthropic.claudefordesktop";
        NSString *rule = [NSString stringWithFormat:
            @"anchor apple generic and certificate leaf[subject.OU] = \"Q6L2SF6YDW\" and identifier \"%@\"", identifier];
        NSDictionary *attributes = @{(__bridge NSString *)kSecGuestAttributePid: @(pid)};
        SecCodeRef guest = NULL;
        SecRequirementRef requirement = NULL;
        int valid = SecRequirementCreateWithString((__bridge CFStringRef)rule, kSecCSDefaultFlags, &requirement) == errSecSuccess &&
            SecCodeCopyGuestWithAttributes(NULL, (__bridge CFDictionaryRef)attributes, kSecCSDefaultFlags, &guest) == errSecSuccess &&
            SecCodeCheckValidity(guest, kSecCSDefaultFlags, requirement) == errSecSuccess;
        if (guest) CFRelease(guest);
        if (requirement) CFRelease(requirement);
        return valid;
    }
}
