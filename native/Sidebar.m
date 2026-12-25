// FSKit generic URL volumes aren't automatically included in Finder Locations.
// Use the per-user shared volume list, never edit Finder's preferences or sfl files.
#import <Foundation/Foundation.h>
#import <CoreServices/CoreServices.h>
#import <sys/mount.h>

static BOOL matches(LSSharedFileListItemRef item, NSURL *url) {
    NSURL *existing = CFBridgingRelease(LSSharedFileListItemCopyResolvedURL(
        item, kLSSharedFileListNoUserInteraction | kLSSharedFileListDoNotMountVolumes, NULL));
    return [existing.path isEqualToString:url.path];
}

// Return a retained handle only for an item we added ourselves.
void *orbit_sidebar_add(const char *path) {
    @autoreleasepool {
        NSURL *url = [NSURL fileURLWithPath:@(path) isDirectory:YES];
        LSSharedFileListRef list = LSSharedFileListCreate(NULL, kLSSharedFileListFavoriteVolumes, NULL);
        if (!list) return NULL;
        NSArray *entries = CFBridgingRelease(LSSharedFileListCopySnapshot(list,NULL));
        for (id entry in entries) {
            LSSharedFileListItemRef item = (__bridge LSSharedFileListItemRef)entry;
            NSString *name = CFBridgingRelease(LSSharedFileListItemCopyDisplayName(item));
            if ([name isEqualToString:url.lastPathComponent] && matches(item,url)) {
                CFRelease(list);
                return NULL;
            }
        }
        LSSharedFileListItemRef added = LSSharedFileListInsertItemURL(list,
            kLSSharedFileListItemLast, (__bridge CFStringRef)url.lastPathComponent,
            NULL, (__bridge CFURLRef)url, NULL, NULL);
        CFRelease(list);
        return (void *)added;
    }
}
void orbit_sidebar_remove(void *handle) {
    @autoreleasepool {
        if (!handle) return;
        LSSharedFileListRef list = LSSharedFileListCreate(NULL, kLSSharedFileListFavoriteVolumes, NULL);
        if (list) {
            LSSharedFileListItemRemove(list, (LSSharedFileListItemRef)handle);
            CFRelease(list);
        }
        CFRelease(handle);
    }
}
// Check the kernel mount table without making a request to a disconnected card.
bool orbit_volume_present(const char *path) {
    int count = getfsstat(NULL,0,MNT_NOWAIT);
    if (count < 0) return true;
    size_t size = (count+8)*sizeof(struct statfs);
    struct statfs *mounts = malloc(size);
    if (!mounts) return true;
    count = getfsstat(mounts,(int)size,MNT_NOWAIT);
    bool found = count < 0;
    for (int i=0;i<count;i++) {
        if (!strcmp(path,mounts[i].f_mntonname)) {found=true;break;}
    }
    free(mounts);
    return found;
}
