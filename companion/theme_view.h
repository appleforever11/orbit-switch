// Fixed-size, read-only personal previews use the original Orbit Themes path.
// The NRO never parses an archive or adopts a system or launcher theme.
enum {
    ThemeBands = 12,
    ThemeBand = 1280 * 60 * 3,
    ThemeBytes = ThemeBands * ThemeBand,
    Custom = 3,
};
typedef struct {
    u32 palette, details, firmware, appearance, context, exchange;
} ThemeView;
_Static_assert(sizeof(ThemeView) == 24, "Rust theme ABI");

static u32 bmp_field(const u8 *p) {
    return p[0] | ((u32)p[1] << 8) | ((u32)p[2] << 16) | ((u32)p[3] << 24);
}
static bool preview_header(const u8 *p, long size) {
    return size == ThemeBytes + 54 && p[0] == 'B' && p[1] == 'M' && bmp_field(p + 2) == ThemeBytes + 54 &&
           bmp_field(p + 10) == 54 && bmp_field(p + 14) == 40 && bmp_field(p + 18) == 1280 &&
           bmp_field(p + 22) == 720 && bmp_field(p + 26) == 0x180001 && bmp_field(p + 30) == 0 &&
           bmp_field(p + 34) == ThemeBytes;
}
static FILE *open_preview(const char *path) {
    FILE *file = fopen(path, "rb");
    if (!file)
        return NULL;
    u8 header[54];
    if (!fseek(file, 0, SEEK_END)) {
        long size = ftell(file);
        if (!fseek(file, 0, SEEK_SET) && fread(header, 1, sizeof(header), file) == sizeof(header) &&
            preview_header(header, size))
            return file;
    }
    fclose(file);
    return NULL;
}
static bool change_theme(ThemeView *v, bool custom, int direction, bool info, bool back) {
    if (back) {
        if (!v->details)
            return false;
        v->details = 0;
        return true;
    }
    int count = custom ? 4 : 3;
    v->palette = ((int)v->palette + count + direction) % count;
    if (info)
        v->details = !v->details;
    return true;
}
