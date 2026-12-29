#include <zlib.h>
// Active SD database only. No game reads, ticket access, network, or writes.
// Use the console's application associations. Content can be shared by multiple
// installed versions, so charge each content ID at most once.
typedef struct {
    u64 application, title, bytes;
    u32 version;
    u8 kind, flags;
    u16 parts;
    char name[96];
} TitleRow;
_Static_assert(sizeof(TitleRow) == sizeof(Totals), "title row");
static TitleRow titles[4096];
static u32 title_count, title_error, unavailable, shared, ns_error;
static NcmApplicationContentMetaKey keys[4096];
static NcmContentInfo items[64];
static NcmContentId seen[16384];
static u32 seen_count;
static NsApplicationControlData control;
static bool has_ns;

static void set_name(TitleRow *t) {
    for (u32 i = 0; i + 1 < title_count; i++) {
        if (titles[i].application == t->application && titles[i].name[0]) {
            memcpy(t->name, titles[i].name, sizeof(t->name));
            return;
        }
    }
    if (!has_ns)
        return;
    u64 actual = 0;
    memset(&control, 0, sizeof(control));
    Result rc = nsGetApplicationControlData(NsApplicationControlSource_Storage, t->application, &control,
                                            sizeof(control), &actual);
    if (R_FAILED(rc)) {
        ns_error = rc;
        return;
    }
    if (actual < sizeof(NacpStruct))
        return;
    if (control.nacp.titles_data_format == 1) {
        static NacpLanguageEntry expanded[32];
        z_stream stream = {0};
        stream.next_in = control.nacp.lang_data.compressed_data.buffer;
        stream.avail_in = control.nacp.lang_data.compressed_data.buffer_size;
        stream.next_out = (Bytef *)expanded;
        stream.avail_out = sizeof(expanded);
        if (stream.avail_in > sizeof(control.nacp.lang_data.compressed_data.buffer) ||
            inflateInit2(&stream, -15) != Z_OK)
            return;
        int result = inflate(&stream, Z_FINISH);
        inflateEnd(&stream);
        if (result == Z_STREAM_END) {
            for (size_t i = 0; i < stream.total_out / sizeof(*expanded); i++) {
                if (!expanded[i].name[0])
                    continue;
                snprintf(t->name, sizeof(t->name), "%.95s", expanded[i].name);
                break;
            }
        }
        return;
    }
    if (control.nacp.titles_data_format != 0)
        return;
    NacpLanguageEntry *lang = NULL;
    if (R_SUCCEEDED(nacpGetLanguageEntry(&control.nacp, &lang)) && lang)
        snprintf(t->name, sizeof(t->name), "%.95s", lang->name);
}

static void measure_key(NcmContentMetaDatabase *db, NcmContentStorage *storage,
                        NcmApplicationContentMetaKey *k) {
    if (title_count >= 4096) {
        unavailable++;
        return;
    }
    TitleRow *t = &titles[title_count++];
    t->application = k->application_id ? k->application_id : k->key.id;
    t->title = k->key.id;
    t->version = k->key.version;
    t->kind = k->key.type;
    set_name(t);
    for (s32 offset = 0; offset < 16384; offset += 64) {
        s32 n = 0;
        Result rc = ncmContentMetaDatabaseListContentInfo(db, &n, items, 64, &k->key, offset);
        if (R_FAILED(rc) || n < 0 || n > 64) {
            title_error = rc;
            unavailable++;
            t->flags |= 1;
            break;
        }
        for (s32 j = 0; j < n; j++) {
            NcmContentId *id = &items[j].content_id;
            u32 i = 0;
            while (i < seen_count && memcmp(id, &seen[i], sizeof(*id)))
                i++;
            if (i < seen_count) {
                shared++;
                t->flags |= 2;
                continue;
            }
            s64 bytes = 0;
            rc = ncmContentStorageGetSizeFromContentId(storage, &bytes, id);
            if (R_FAILED(rc) || bytes < 0 || seen_count >= 16384) {
                unavailable++;
                t->flags |= 1;
                continue;
            }
            seen[seen_count++] = *id;
            t->bytes += (u64)bytes;
            t->parts++;
        }
        if (n < 64)
            break;
    }
}

static bool scan_titles(void) {
    display(TITLES, false);
    NcmContentMetaDatabase db = {0};
    NcmContentStorage storage = {0};
    Result rc = ncmInitialize();
    if (R_FAILED(rc)) {
        title_error = rc;
        return true;
    }
    ns_error = nsInitialize();
    has_ns = R_SUCCEEDED(ns_error);
    bool ok = true;
    rc = ncmOpenContentMetaDatabase(&db, NcmStorageId_SdCard);
    if (R_SUCCEEDED(rc)) {
        rc = ncmOpenContentStorage(&storage, NcmStorageId_SdCard);
        if (R_SUCCEEDED(rc)) {
            const NcmContentMetaType types[] = {NcmContentMetaType_Application, NcmContentMetaType_Patch,
                                                NcmContentMetaType_AddOnContent,
                                                NcmContentMetaType_DataPatch, NcmContentMetaType_Delta};
            for (size_t i = 0; ok && i < sizeof(types) / sizeof(types[0]); i++) {
                s32 total_keys = 0, n = 0;
                rc = ncmContentMetaDatabaseListApplication(&db, &total_keys, &n, keys, 4096, types[i]);
                if (R_FAILED(rc) || n < 0 || n > 4096) {
                    title_error = rc;
                    continue;
                }
                if (total_keys > n)
                    unavailable += total_keys - n;
                for (s32 j = 0; j < n; j++) {
                    if (!running()) {
                        ok = false;
                        break;
                    }
                    if (j % 16 == 0)
                        display(TITLES, false);
                    measure_key(&db, &storage, &keys[j]);
                }
            }
            ncmContentStorageClose(&storage);
        }
        ncmContentMetaDatabaseClose(&db);
    }
    if (R_FAILED(rc))
        title_error = rc;

    ncmExit();
    return ok;
}

static u32 cover_for(u64 app) {
    if (!has_ns || !app)
        return 0;
    for (u32 i = 0; i < title_count; i++) {
        if (titles[i].application != app)
            continue;
        u64 actual = 0;
        Result rc = nsGetApplicationControlData(NsApplicationControlSource_Storage, app, &control,
                                                sizeof(control), &actual);
        if (R_FAILED(rc) || actual <= sizeof(control.nacp) || actual > sizeof(control))
            return 0;
        u32 n = actual - sizeof(control.nacp);
        if (n < 4 || n > sizeof(packet.data) || control.icon[0] != 0xff || control.icon[1] != 0xd8)
            return 0;
        memcpy(packet.data, control.icon, n);
        return n;
    }
    return 0;
}
