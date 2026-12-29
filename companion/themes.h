// Preview navigation shares the foreground input and USB service loop.
// Only the selected image is held in memory. Read or inflate 60 rows at
// a time between checks of the USB completion events.
#include "theme_view.h"
extern bool orbit_theme_band(u32 palette, u32 band, u8 *out, u32 bytes);
extern bool orbit_draw_theme(void *pixels, u32 stride, const u8 *bgr, const ThemeView *info);
static const char preview_path[] = "sdmc:/switch/OrbitThemes/Preview.bmp";
static struct {
    ThemeView info;
    u8 *image;
    FILE *file;
    u32 band;
    bool custom;
    u64 next;
} preview;

static void close_theme(void) {
    if (preview.file)
        fclose(preview.file);
    free(preview.image);
    memset(&preview, 0, sizeof(preview));
    redraw_dashboard = true;
}
static void read_system_info(ThemeView *v) {
    switch (appletGetAppletType()) {
    case AppletType_Application:
        v->context = 1;
        break;
    case AppletType_LibraryApplet:
        v->context = 2;
        break;
    case AppletType_SystemApplet:
        v->context = 3;
        break;
    case AppletType_OverlayApplet:
        v->context = 4;
        break;
    default:
        v->context = 0;
        break;
    }
    v->firmware = UINT32_MAX;
    v->appearance = 0;
    if (R_FAILED(setsysInitialize()))
        return;
    SetSysFirmwareVersion fw = {0};
    if (R_SUCCEEDED(setsysGetFirmwareVersion(&fw)))
        v->firmware = ((u32)fw.major << 16) | ((u32)fw.minor << 8) | fw.micro;
    ColorSetId mode;
    if (R_SUCCEEDED(setsysGetColorSetId(&mode)))
        v->appearance = mode == ColorSetId_Light ? 1 : mode == ColorSetId_Dark ? 2 : 0;
    setsysExit();
}

static void select_theme(u32 palette) {
    if (preview.file)
        fclose(preview.file);
    preview.file = palette == Custom ? open_preview(preview_path) : NULL;
    if (palette == Custom && !preview.file) {
        preview.custom = false;
        palette = 0;
    }
    preview.info.palette = palette;
    preview.band = 0;
    preview.next = 0;
}

static bool theme_tick(u64 keys) {
    if (!preview.image) {
        if (!(keys & HidNpadButton_A))
            return false;
        preview.image = malloc(ThemeBytes);
        if (!preview.image) {
            notify(PREVIEW_ERROR);
            return false;
        }
        preview.custom = true;
        select_theme(Custom);
    }
    ThemeView *v = &preview.info;
    u32 previous = v->palette;
    int direction = !!(keys & (HidNpadButton_R | HidNpadButton_Right)) -
                    !!(keys & (HidNpadButton_L | HidNpadButton_Left));
    if (!change_theme(v, preview.custom, direction, keys & HidNpadButton_Y, keys & HidNpadButton_B)) {
        close_theme();
        return false;
    }
    if (v->palette != previous)
        select_theme(v->palette);
    if (keys || v->exchange != view.exchange)
        preview.next = 0;
    v->exchange = view.exchange;
    if (preview.band < ThemeBands) {
        u8 *dst = preview.image + (size_t)preview.band * ThemeBand;
        if (preview.file) {
            bool ok = fread(dst, 1, ThemeBand, preview.file) == ThemeBand;
            if (preview.band + 1 == ThemeBands && ok) {
                ok = fgetc(preview.file) == EOF && !ferror(preview.file);
                fclose(preview.file);
                preview.file = NULL;
            }
            if (!ok) {
                preview.custom = false;
                select_theme(0);
                return true;
            }
        } else if (!orbit_theme_band(v->palette, preview.band, dst, ThemeBand)) {
            close_theme();
            notify(PREVIEW_ERROR);
            return false;
        }
        if (++preview.band < ThemeBands)
            return true;
    }
    u64 now = armGetSystemTick();
    if (now < preview.next)
        return true;
    preview.next = now + 2 * armGetSystemTickFreq();
    if (v->details)
        read_system_info(v);
    u32 stride = 0;
    void *pixels = framebufferBegin(&framebuffer, &stride);
    bool ok = orbit_draw_theme(pixels, stride, preview.image, v);
    framebufferEnd(&framebuffer);
    if (!ok) {
        close_theme();
        notify(PREVIEW_ERROR);
    }
    return ok;
}
static void update_screen(u32 phase, u64 keys) {
    sample_controller();
    bool was_preview = preview.image != NULL;
    if (theme_tick(keys))
        return;
    bool ready = phase == READY || phase == CONNECTED;
    display(phase, ready && !was_preview && (keys & HidNpadButton_Y));
}
