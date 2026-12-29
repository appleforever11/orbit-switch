// Minimal in-memory card and DMA events for the foreground companion.
#include <assert.h>
#include <stdbool.h>
#include <stdint.h>
#include <locale.h>
#include <stdio.h>
#include <string.h>
#include <sys/types.h>
#include <wchar.h>
#include <stdlib.h>
#include <unistd.h>

typedef uint8_t u8;
typedef uint32_t u32;
typedef uint64_t u64;
typedef int64_t s64;
typedef int Result, Event, FsDirEntryType, FsFile, FsDir;
#define FS_MAX_PATH 769
#define R_SUCCEEDED(v) ((v) == 0)
#define R_FAILED(v) ((v) != 0)
#define armGetSystemTickFreq() 1000
#define armGetSystemTick() 6000
#define FsDirEntryType_Dir 1
#define FsDirOpenMode_ReadFiles 1
#define FsOpenMode_Read 1
#define FsOpenMode_Write 2
#define FsWriteOption_Flush 1
#define fsFileClose(f) ((void)(f))
#define fsDirClose(f) ((void)(f))

static int sd;
static struct {
    char name[FS_MAX_PATH];
    s64 file_size;
} entries[64];
static struct {
    u32 charge, colors[4];
} view;
static bool directory, denied, visible, hidden;
static u64 size;
static u8 contents[262144];
static ssize_t decode_utf8(u32 *out, const u8 *bytes) {
    wchar_t c = 0;
    mbstate_t state = {0};
    size_t n = mbrtowc(&c, (const char *)bytes, 4, &state);
    *out = c;
    return (ssize_t)n;
}
static int fsFsCreateDirectory(int disk, const char *path) {
    assert(!disk && !strcmp(path, "/Orbit"));
    if (denied || directory)
        return -1;
    directory = true;
    return 0;
}
static int fsFsGetEntryType(int disk, const char *path, int *type) {
    assert(!disk);
    if (!strcmp(path, "/Orbit") && directory) {
        *type = FsDirEntryType_Dir;
        return 0;
    }
    return visible && !strcmp(path, "/Orbit/test.bin") ? 0 : -1;
}
static int fsFsOpenDirectory(int disk, const char *path, int mode, FsDir *dir) {
    assert(!disk && !strcmp(path, "/Orbit") && mode == FsDirOpenMode_ReadFiles);
    *dir = 0;
    return directory && !denied ? 0 : -1;
}
static int fsDirRead(FsDir *dir, s64 *n, int limit, void *e) {
    assert(limit == 64 && e == entries);
    *n = visible && (*dir)++ == 0;
    if (*n) {
        strcpy(entries[0].name, "test.bin");
        entries[0].file_size = size;
    }
    return 0;
}
static int fsFsCreateFile(int disk, const char *path, u64 n, int mode) {
    assert(!disk && strstr(path, "/Orbit/.incoming-") == path && mode == 0);
    if (n > sizeof(contents) || hidden || visible)
        return -1;
    size = n;
    hidden = true;
    return 0;
}
static int fsFsDeleteFile(int disk, const char *path) {
    assert(!disk && strstr(path, "/Orbit/.incoming-") == path && hidden);
    hidden = false;
    return 0;
}
static int fsFsOpenFile(int disk, const char *path, int mode, FsFile *f) {
    assert(!disk);
    *f = mode;
    if (mode == FsOpenMode_Read)
        return visible && !strcmp(path, "/Orbit/test.bin") ? 0 : -1;
    return hidden && strstr(path, "/Orbit/.incoming-") == path ? 0 : -1;
}
static int fsFileWrite(FsFile *f, u64 offset, const void *bytes, u32 n, int mode) {
    assert(*f == FsOpenMode_Write && hidden && mode == FsWriteOption_Flush && offset + n <= size);
    memcpy(contents + offset, bytes, n);
    return 0;
}
static int fsFileGetSize(FsFile *f, s64 *out) {
    assert(*f == FsOpenMode_Read);
    *out = size;
    return 0;
}
static int fsFileRead(FsFile *f, u64 offset, void *bytes, u32 n, int mode, u64 *used) {
    assert(*f == FsOpenMode_Read && visible && mode == 0 && offset <= size);
    *used = size - offset < n ? size - offset : n;
    memcpy(bytes, contents + offset, *used);
    return 0;
}
static int fsFsRenameFile(int disk, const char *from, const char *to) {
    assert(!disk && hidden && strstr(from, "/Orbit/.incoming-") == from && !strcmp(to, "/Orbit/test.bin"));
    if (visible)
        return -1;
    hidden = false;
    visible = true;
    return 0;
}

static int read_event, write_event;
static u8 *queued;
static u32 requested;
static u8 input[262144], output[262144];
static size_t sent, received;
static Event *usbCommsGetReadCompletionEvent(u32 i) {
    assert(i == 2);
    return &read_event;
}
static Event *usbCommsGetWriteCompletionEvent(u32 i) {
    assert(i == 1 || i == 2);
    return &write_event;
}
static int eventWait(Event *event, u64 timeout) {
    assert(event && !timeout);
    return 0;
}
static int usbCommsReadAsync(void *buf, u32 n, u32 *id, u32 i) {
    assert(i == 2 && n == 4096 && !((uintptr_t)buf % 4096) && !queued);
    queued = buf;
    *id = 1;
    return 0;
}
static int usbCommsWriteAsync(void *buf, u32 n, u32 *id, u32 i) {
    assert(!((uintptr_t)buf % 4096));
    if (i == 1) {
        assert(n == 24 && !memcmp(buf, "ORB1", 4));
        *id = 3;
        return 0;
    }
    assert(i == 2 && (n == 4096 || n == 1) && !queued);
    queued = buf;
    requested = n;
    *id = 2;
    return 0;
}
static int usbCommsGetReadResult(u32 id, u32 *n, u32 i) {
    assert(i == 2 && id == 1 && queued && sent + 4096 <= sizeof(input));
    memcpy(queued, input + sent, 4096);
    sent += 4096;
    *n = 4096;
    queued = NULL;
    return 0;
}
static int usbCommsGetWriteResult(u32 id, u32 *n, u32 i) {
    if (i == 1) {
        assert(id == 3);
        *n = 24;
        return 0;
    }
    assert(i == 2 && id == 2 && queued && received + requested <= sizeof(output));
    memcpy(output + received, queued, requested);
    received += requested;
    *n = requested;
    queued = NULL;
    return 0;
}

#include "../bridge.h"
#if ORBIT_MODEL == 1
static u32 cover_for(u64 app) {
    if (app != 1234)
        return 0;
    memcpy(packet.data, "icon", 4);
    return 4;
}
#endif
static FilePipe pipe_state;
static Exchange request, response;
static void call(u32 command, bool revoke) {
    request.command = command;
    request.sequence++;
    sent = received = 0;
    memcpy(input, &request, sizeof(input));
    for (int i = 0; i < 64; i++)
        file_tick(&pipe_state);
    assert(pipe_state.replying && sent == sizeof(request));
    if (revoke)
        disable_exchange();
    for (int i = 0; i < 64 && pipe_state.replying; i++)
        file_tick(&pipe_state);
    assert(!pipe_state.replying);
    if (revoke) {
        assert(received == 4097);
        return;
    }
    assert(received == sizeof(response));
    memcpy(&response, output, sizeof(output));
    assert(!memcmp(response.magic, "ORBF", 4) && response.sequence == request.sequence);
}

#include "../theme_view.h"
static void test_preview(void) {
    ThemeView v = {0};
    assert(change_theme(&v, false, -1, false, false) && v.palette == 2);
    assert(change_theme(&v, false, 1, true, false) && !v.palette && v.details);
    assert(change_theme(&v, true, 0, false, true) && !v.details);
    assert(change_theme(&v, true, -1, false, false) && v.palette == 3);
    assert(!change_theme(&v, true, 0, false, true));
    u8 header[54] = {'B', 'M'};
    const u32 fields[13] = {ThemeBytes + 54, 0, 54, 40, 1280, 720, 0x180001, 0, ThemeBytes, 0, 0, 0, 0};
    memcpy(header + 2, fields, sizeof(fields));
    assert(preview_header(header, ThemeBytes + 54));
    assert(!preview_header(header, ThemeBytes + 53));
    assert(!preview_header(header, ThemeBytes + 55));
    for (int i = 0; i < 38; i++) {
        if (i >= 6 && i < 10)
            continue;
        header[i] ^= 1;
        assert(!preview_header(header, ThemeBytes + 54));
        header[i] ^= 1;
    }
    // Verify the same read path, including exact file size, on a private
    // synthetic file. No access to a mounted console or private artwork.
    char path[] = "/tmp/orbit-preview-XXXXXX";
    int fd = mkstemp(path);
    assert(fd != -1);
    assert(write(fd, header, sizeof(header)) == sizeof(header));
    assert(!open_preview(path));
    assert(!ftruncate(fd, ThemeBytes + 54));
    FILE *file = open_preview(path);
    assert(file && ftell(file) == 54);
    fclose(file);
    assert(!ftruncate(fd, ThemeBytes + 55));
    assert(!open_preview(path));
    assert(!close(fd) && !unlink(path));
}
int main(void) {
    test_preview();
    assert(setlocale(LC_CTYPE, "C.UTF-8") || setlocale(LC_CTYPE, "en_US.UTF-8"));
    assert(valid_name("café.txt"));
    Link link = {0};
    view.charge = 76;
    view.colors[0] = 0xff123456;
    view.colors[2] = 0xff654321;
    link_tick(&link);
    assert(telemetry[4] == ORBIT_MODEL && telemetry[5] == 1 && telemetry[6] == 76 &&
           !memcmp(telemetry + 8, view.colors, 16));
    link_tick(&link);
    assert(!link.usb.pending);
    file_tick(&pipe_state);
    memcpy(request.magic, "ORBF", 4);
    request.total = 1234;
    call(4, false);
#if ORBIT_MODEL == 1
    assert(!response.command && response.length == 4 && !memcmp(response.data, "icon", 4));
#else
    assert(response.command == 2 && !response.length);
#endif
    assert(!enabled && !directory);
    strcpy(request.name, "test.bin");
    request.length = sizeof(request.data);
    request.total = request.length + 3;
    memset(request.data, 0x21, request.length);
    call(3, false);
    assert(response.command == 2 && !visible && !hidden && !directory);
    denied = true;
    assert(!enable_exchange() && !enabled);
    denied = false;
    assert(enable_exchange());
    request.length = UINT32_MAX;
    call(3, false);
    assert(response.command == 1 && !hidden && !visible);
    request.length = sizeof(request.data);
    call(3, false);
    assert(!response.command && !response.length && !visible && hidden);
    disable_exchange();
    assert(!hidden && !enabled && enable_exchange());
    call(3, false);
    request.offset = 12;
    request.length = 3;
    call(3, false);
    assert(response.command == 1 && !hidden && !visible);
    request.offset = 0;
    request.length = sizeof(request.data);
    call(3, false);
    request.offset = request.length;
    request.length = 3;
    memcpy(request.data, "end", 3);
    call(3, false);
    assert(!response.command && !hidden && visible);
    request.offset = 0;
    call(3, false);
    assert(response.command == 1 && !hidden && visible);
    call(1, false);
    assert(!response.command && response.length == 232 && !strcmp((char *)response.data + 8, "test.bin"));
    for (size_t i = 17; i < sizeof(response.data); i++)
        assert(!response.data[i]);
    call(2, false);
    assert(!response.command && response.length == sizeof(request.data));
    for (size_t i = 0; i < response.length; i++)
        assert(response.data[i] == 0x21);
    request.offset = response.length;
    call(2, false);
    assert(!response.command && response.length == 3 && !memcmp(response.data, "end", 3));
    request.offset = 0;
    call(2, true);
    call(2, false);
    assert(response.command == 2 && !response.length);
    const char *invalid[] = {"", "../escape", "a/b", "a\\b", ".hidden", "a ", "a.", "a:b", "a\177", "\xff"};
    for (size_t i = 0; i < sizeof(invalid) / sizeof(invalid[0]); i++)
        assert(!valid_name(invalid[i]));
    return 0;
}
