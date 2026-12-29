// The optional exchange exposes only direct children of /Orbit. A complete
// upload becomes visible by a no-replace rename after a successful flush.
typedef struct {
    char magic[4];
    u32 command, sequence, length;
    u64 offset, total;
    char name[224];
    u8 data[262144 - 256];
} Exchange;
_Static_assert(sizeof(Exchange) == 262144, "exchange wire size");
static Exchange packet __attribute__((aligned(4096)));
static const char inbox[FS_MAX_PATH] = "/Orbit";
static char target[FS_MAX_PATH], stage[FS_MAX_PATH], destination[FS_MAX_PATH];
static bool enabled, staging;
_Static_assert(sizeof(Exchange) % 4096 == 0, "whole USB pages");
static u64 progress, expected, activity;
static void cancel_upload(void) {
    if (staging)
        fsFsDeleteFile(sd, stage);
    staging = false;
}
static bool valid_name(const char *name) {
    size_t n = strnlen(name, 224);
    if (!n || n == 224 || name[0] == '.' || name[n - 1] == ' ' || name[n - 1] == '.')
        return false;
    for (size_t i = 0; i < n;) {
        u32 scalar = 0;
        ssize_t len = decode_utf8(&scalar, (const u8 *)name + i);
        if (len <= 0 || scalar < 32 || (scalar >= 127 && scalar <= 159) ||
            (scalar >= 0xd800 && scalar <= 0xdfff) || strchr("/\\:*?\"<>|", name[i]))
            return false;
        i += (size_t)len;
    }
    return true;
}
#if ORBIT_MODEL == 1
static u32 cover_for(u64 app);
#endif
static bool enable_exchange(void) {
    FsDirEntryType type;
    if (R_FAILED(fsFsCreateDirectory(sd, inbox)) &&
        (R_FAILED(fsFsGetEntryType(sd, inbox, &type)) || type != FsDirEntryType_Dir))
        return false;
    FsDir dir;
    if (R_FAILED(fsFsOpenDirectory(sd, inbox, FsDirOpenMode_ReadFiles, &dir)))
        return false;
    fsDirClose(&dir);
    enabled = true;
    return true;
}
static void disable_exchange(void) {
    enabled = false;
    cancel_upload();
}

static bool exchange(void) {
    if (memcmp(packet.magic, "ORBF", 4))
        return false;
#if ORBIT_MODEL == 1
    // Read-only control art for this scan. No access to user paths.
    if (packet.command == 4) {
        packet.length = cover_for(packet.total);
        return true;
    }
#endif
    if (!enabled)
        return false;
    if (packet.command == 1) {
        FsDir dir;
        if (R_FAILED(fsFsOpenDirectory(sd, inbox, FsDirOpenMode_ReadFiles, &dir)))
            return false;
        packet.length = 0;
        bool ok = true;
        while (true) {
            s64 n = 0;
            if (R_FAILED(fsDirRead(&dir, &n, 64, entries))) {
                ok = false;
                break;
            }
            if (!n)
                break;
            for (s64 i = 0; i < n; i++) {
                if (!valid_name(entries[i].name) || entries[i].file_size < 0)
                    continue;
                if (packet.length + 232 > sizeof(packet.data)) {
                    ok = false;
                    break;
                }
                u8 *p = packet.data + packet.length;
                memcpy(p, &entries[i].file_size, 8);
                memset(p + 8, 0, 224);
                memcpy(p + 8, entries[i].name, strlen(entries[i].name));
                packet.length += 232;
            }
            if (!ok)
                break;
        }
        fsDirClose(&dir);
        return ok;
    }
    if (!valid_name(packet.name))
        return false;
    snprintf(target, sizeof(target), "/Orbit/%.223s", packet.name);
    FsFile f;
    if (packet.command == 2) {
        if (R_FAILED(fsFsOpenFile(sd, target, FsOpenMode_Read, &f)))
            return false;
        s64 size = 0;
        u64 n = 0;
        bool ok = R_SUCCEEDED(fsFileGetSize(&f, &size)) && size >= 0 && packet.total == (u64)size &&
                  packet.offset <= packet.total &&
                  R_SUCCEEDED(fsFileRead(&f, packet.offset, packet.data, sizeof(packet.data), 0, &n));
        fsFileClose(&f);
        packet.length = n;
        return ok;
    }
    if (packet.command != 3 || packet.total > 0xffffffffULL || packet.offset > packet.total ||
        (!packet.length && packet.total) || packet.length > sizeof(packet.data) ||
        packet.length > packet.total - packet.offset)
        return false;
    if (!packet.offset) {
        cancel_upload();
        FsDirEntryType type;
        if (R_SUCCEEDED(fsFsGetEntryType(sd, target, &type)))
            return false;
        snprintf(stage, sizeof(stage), "/Orbit/.incoming-%llx", (unsigned long long)armGetSystemTick());
        if (R_FAILED(fsFsCreateFile(sd, stage, packet.total, 0)))
            return false;
        strcpy(destination, target);
        staging = true;
        progress = 0;
        expected = packet.total;
    }
    if (!staging || strcmp(destination, target) || expected != packet.total || progress != packet.offset)
        return false;
    activity = armGetSystemTick();
    if (R_FAILED(fsFsOpenFile(sd, stage, FsOpenMode_Write, &f)))
        return false;
    bool ok = !packet.length ||
              R_SUCCEEDED(fsFileWrite(&f, progress, packet.data, packet.length, FsWriteOption_Flush));
    fsFileClose(&f);
    if (!ok)
        return false;
    progress += packet.length;
    if (progress == expected) {
        if (R_FAILED(fsFsRenameFile(sd, stage, destination)))
            return false;
        staging = false;
    }
    return true;
}
