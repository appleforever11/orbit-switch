// Offline storage scan, controller telemetry and optional /Orbit exchange.
// Wire format: 128-byte header + 31 folder records per 4096-byte USB page.
#include <switch.h>
#include <switch/runtime/util/utf.h>
#include <stdio.h>
#include <string.h>
#include <strings.h>
#include <stdlib.h>

typedef struct {
    u32 parent, files;
    u64 bytes, rounded[5];
    char name[72];
} Totals;
_Static_assert(sizeof(Totals) == 128, "USB record size");
static Totals rows[16384];
static u32 count = 1, skipped, folders, files;
static u64 total, upper_bytes;
static u32 large_files;
// libnx passes a full FS_MAX_PATH buffer to the file service for each call.
static char directory_path[FS_MAX_PATH];
static const char root_path[FS_MAX_PATH] = "/";
static u32 open_errors, read_errors, excluded, queue_errors, last_error, recovered;
static PadState pad;
static FsFileSystem *sd;
static FsDirectoryEntry entries[64];
static u8 page[4096] __attribute__((aligned(4096)));
#include "dashboard.h"
#include "themes.h"
#include "bridge.h"
static bool running(void) {
    padUpdate(&pad);
    return appletMainLoop() && !(padGetButtons(&pad) & HidNpadButton_Plus);
}
#if ORBIT_MODEL == 1
#include "storage_titles.h"
#endif
typedef struct Pending {
    struct Pending *next;
    u32 row, depth;
    bool aggregate;
    char path[];
} Pending;
static Pending *queue;
static bool push(const char *prefix, const char *name, u32 parent, u32 depth, bool aggregate) {
    size_t size = strlen(prefix) + strlen(name) + 2;
    if (size > FS_MAX_PATH || depth > 64)
        return false;
    Pending *node = malloc(sizeof(*node) + size);
    if (!node)
        return false;
    size_t len = strlen(prefix);
    memcpy(node->path, prefix, len);
    node->path[len] = 47;
    memcpy(node->path + len + 1, name, strlen(name) + 1);
    node->depth = depth;
    node->row = parent;
    if (depth && !aggregate && count < 16384 && depth <= 8) {
        node->row = count++;
        rows[node->row].parent = parent;
        snprintf(rows[node->row].name, sizeof(rows[0].name), "%.71s", name);
    }
    // Keep the map navigable down to the Nintendo content category, never
    // transmit individual archive, save, backup or system image names.
    node->aggregate = aggregate || !strcasecmp(name, "backup") || !strcasecmp(name, "eMMC") ||
                      name[0] == '.' || !strcasecmp(name, "registered") || !strcasecmp(name, "save");
    node->next = queue;
    queue = node;
    return true;
}
static bool scan(bool *cancelled) {
    if (!push("", "", 0, 0, false))
        return false;
    u64 tick = 0;
    while (queue) {
        Pending *node = queue;
        queue = node->next;
        FsDir dir;
        memset(directory_path, 0, sizeof(directory_path));
        memcpy(directory_path, node->path, strlen(node->path) + 1);
        const u32 mode = FsDirOpenMode_ReadDirs | FsDirOpenMode_ReadFiles;
        Result rc = fsFsOpenDirectory(sd, directory_path, mode, &dir);
        if (R_FAILED(rc)) {
            svcSleepThread(1000000);
            rc = fsFsOpenDirectory(sd, directory_path, mode, &dir);
            if (R_FAILED(rc)) {
                bool root = node->depth == 0;
                last_error = rc;
                open_errors++;
                skipped++;
                free(node);
                if (root)
                    return false;
                continue;
            }
            recovered++;
        }
        folders++;
        Totals *r = &rows[node->row];
        for (;;) {
            if (armGetSystemTick() - tick > armGetSystemTickFreq() / 5) {
                if (!running()) {
                    *cancelled = true;
                    fsDirClose(&dir);
                    free(node);
                    return false;
                }
                display(FOLDERS, false);
                tick = armGetSystemTick();
            }
            s64 n = 0;
            rc = fsDirRead(&dir, &n, 64, entries);
            if (R_FAILED(rc)) {
                last_error = rc;
                read_errors++;
                skipped++;
                break;
            }
            if (n <= 0)
                break;
            for (s64 i = 0; i < n; i++) {
                FsDirectoryEntry *e = &entries[i];
                if (e->type == FsDirEntryType_Dir) {
                    if (!strcmp(e->name, ".") || !strcmp(e->name, ".."))
                        continue;
                    if (!strcasecmp(e->name, "keys") || !strcasecmp(e->name, "prodinfo") ||
                        !strcasecmp(e->name, "nand")) {
                        excluded++;
                        skipped++;
                        continue;
                    }
                    if (!push(node->depth ? node->path : "", e->name, node->row, node->depth + 1,
                              node->aggregate)) {
                        queue_errors++;
                        skipped++;
                    }
                } else if (e->type == FsDirEntryType_File && e->file_size >= 0) {
                    u64 size = e->file_size;
#if ORBIT_MODEL == 1
                    if (!strcasecmp(directory_path, "/nxdt_rw_poc/nsp") && title_count < 4096) {
                        TitleRow *t = &titles[title_count++];
                        t->kind = 0xf0;
                        t->bytes = size;
                        snprintf(t->name, sizeof(t->name), "%.95s", e->name);
                    }
#endif
                    if (size > UINT32_MAX) {
                        large_files++;
                        upper_bytes += size & ~((u64)UINT32_MAX);
                    }
                    files++;
                    r->files++;
                    r->bytes += size;
                    total += size;
                    for (int b = 0; b < 5; b++) {
                        u64 mask = (32768ULL << b) - 1;
                        r->rounded[b] += (size + mask) & ~mask;
                    }
                }
            }
        }
        fsDirClose(&dir);
        free(node);
    }
    return true;
}
typedef struct {
    Transfer usb;
    u32 index;
} MapStream;

// Snapshot metadata and rows are immutable once the USB device appears.
static void map_tick(MapStream *map, u32 records) {
    Transfer *t = &map->usb;
    if (t->pending) {
        if (R_FAILED(eventWait(usbCommsGetWriteCompletionEvent(MAP), 0)))
            return;
        u32 n = 0;
        if (R_SUCCEEDED(usbCommsGetWriteResult(t->id, &n, MAP)) && n == sizeof(page)) {
            map->index += 31;
            if (map->index >= records) {
                map->index = 0;
                view.sent = 1;
            }
        }
        t->pending = false;
    }
    memset(page, 0, sizeof(page));
    u32 header[] = {map->index, records, skipped, folders, files};
    memcpy(page, "ORBS", 4);
    memcpy(page + 4, header, sizeof(header));
    memcpy(page + 24, &view.capacity, 8);
    memcpy(page + 32, &view.free, 8);
    memcpy(page + 40, "OS02", 4);
    page[44] = ORBIT_MODEL;
    memcpy(page + 112, "ORBF", 4);
    memcpy(page + 48, &large_files, 4);
    memcpy(page + 56, &upper_bytes, 8);
    u32 diagnostic[] = {open_errors, read_errors, excluded, queue_errors, last_error, recovered};
    memcpy(page + 64, diagnostic, sizeof(diagnostic));
#if ORBIT_MODEL == 1
    memcpy(page + 88, "OG01", 4);
    u32 meta[] = {count, title_error, unavailable, shared, ns_error};
    memcpy(page + 92, meta, sizeof(meta));
#endif
    for (u32 j = 0; j < 31 && map->index + j < records; j++) {
        u32 id = map->index + j;
        if (id < count)
            memcpy(page + 128 * (j + 1), &rows[id], 128);
#if ORBIT_MODEL == 1
        else
            memcpy(page + 128 * (j + 1), &titles[id - count], 128);
#endif
    }
    t->pending = R_SUCCEEDED(usbCommsWriteAsync(page, sizeof(page), &t->id, MAP));
}

static void failure(u32 phase) {
    while (running()) {
        update_screen(phase, padGetButtonsDown(&pad));
        svcSleepThread(25000000);
    }
}

static bool start_usb(void) {
    const UsbCommsInterfaceInfo info[] = {{0xff, 0x52, 0x53}, {0xff, 0x52, 0x42}, {0xff, 0x52, 0x46}};
    return R_SUCCEEDED(usbCommsInitializeEx(3, info, 0x1209, 1));
}

static void serve(u32 records) {
    if (!start_usb()) {
        failure(USB_FAILED);
        return;
    }
    MapStream map = {0};
    Link link = {0};
    FilePipe pipe = {0};
    u64 next_input = 0;
    bool connected = false;
    bool suspended = false;
    while (true) {
        u64 now = armGetSystemTick();
        if (now >= next_input) {
            next_input = now + armGetSystemTickFreq() / 60;
            if (!running())
                break;
            u64 down = padGetButtonsDown(&pad);
            UsbState state = UsbState_Detached;
            bool state_ok = R_SUCCEEDED(usbDsGetState(&state));
            suspended = state_ok && state == UsbState_Suspended;
            bool configured = state_ok && (state == UsbState_Configured || (connected && suspended));
            if (connected && !configured) {
                // Never carry a partial ID, DMA reply or permission to the
                // next host. Close the device before reusing its buffers.
                if (enabled)
                    notify(DISCONNECTED);
                disable_exchange();
                usbCommsExit();
                map = (MapStream){0};
                link = (Link){0};
                pipe = (FilePipe){0};
                view.sent = 0;
                if (!start_usb()) {
                    view.exchange = 0;
                    failure(USB_FAILED);
                    return;
                }
            }
            connected = configured;
            if (down & HidNpadButton_X) {
                if (enabled)
                    disable_exchange();
                else if (!preview.image) {
                    // Only the dashboard advertises and grants access. A
                    // preview may always revoke an existing grant with X.
                    if (!connected || suspended)
                        notify(NEED_CABLE);
                    else if (!enable_exchange())
                        notify(FOLDER_ERROR);
                }
            }
            if (staging && now - activity > 30 * armGetSystemTickFreq())
                cancel_upload();
            view.exchange = enabled;
            update_screen(connected ? CONNECTED : READY, down);
        }
        if (!connected || suspended) {
            svcSleepThread(17000000);
            continue;
        }
        link_tick(&link);
        map_tick(&map, records);
        file_tick(&pipe);
        // Wake immediately for transfers, checking controls at most 17 ms
        // later. All three SDK completion events are manual-clear.
        Waiter waiters[3];
        s32 n = 0, index = 0;
        if (map.usb.pending)
            waiters[n++] = waiterForEvent(usbCommsGetWriteCompletionEvent(MAP));
        if (link.usb.pending)
            waiters[n++] = waiterForEvent(usbCommsGetWriteCompletionEvent(LINK));
        if (pipe.usb.pending)
            waiters[n++] = waiterForEvent(file_event(&pipe));
        if (n)
            waitObjects(&index, waiters, n, 17000000);
        else
            svcSleepThread(17000000);
    }
    disable_exchange();
    usbCommsExit();
}

static void run(void) {
    sd = fsdevGetDeviceFileSystem("sdmc");
    s64 cap = 0, freebytes = 0;
    if (!sd || R_FAILED(fsFsGetTotalSpace(sd, root_path, &cap)) ||
        R_FAILED(fsFsGetFreeSpace(sd, root_path, &freebytes)) || cap <= 0 || freebytes < 0 ||
        freebytes > cap) {
        failure(CARD_FAILED);
        return;
    }
    view.capacity = cap;
    view.free = freebytes;
    display(FOLDERS, false);
    bool cancelled = false;
    if (!scan(&cancelled)) {
        if (!cancelled) {
            view.capacity = 0;
            failure(CARD_FAILED);
        }
        return;
    }
    u32 records = count;
#if ORBIT_MODEL == 1
    if (!scan_titles())
        return;
    records += title_count;
#endif
    serve(records);
}

int main(void) {
#if ORBIT_MODEL == 2
    extern int orbit_setup(void);
    if(!orbit_setup())return 0;
#endif
    if (!init_dashboard())
        return 1;
    padConfigureInput(1, HidNpadStyleSet_NpadStandard);
    padInitializeDefault(&pad);
    battery = R_SUCCEEDED(psmInitialize());
    run();
    while (queue) {
        Pending *next = queue->next;
        free(queue);
        queue = next;
    }
#if ORBIT_MODEL == 1
    if (has_ns)
        nsExit();
#endif
    if (battery)
        psmExit();
    close_theme();
    framebufferClose(&framebuffer);
    return 0;
}
