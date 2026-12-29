// C owns the framebuffer and the USB transport. The Rust renderer in
// dashboard.rs gets a snapshot of plain data only, never a live DMA buffer.
#include <fcntl.h>
_Static_assert(O_EXCL == 0x800 && O_CREAT == 0x200 && O_WRONLY == 1, "capture open flags");
typedef struct {
    u64 capacity, free;
    u32 files, folders, skipped, phase, charge, colors[4], exchange, notice, sent;
} Dashboard;
_Static_assert(sizeof(Dashboard) == 64, "Rust dashboard ABI");
enum { FOLDERS, TITLES, READY, CONNECTED, USB_FAILED, CARD_FAILED };
enum { SAVED = 1, SAVE_ERROR, FOLDER_ERROR, NEED_CABLE, DISCONNECTED, PREVIEW_ERROR };
extern bool orbit_draw(void *pixels, u32 stride, const Dashboard *view, bool save);
static Dashboard view;
static Framebuffer framebuffer;
static bool battery, redraw_dashboard;
static u64 notice_until;

static bool init_dashboard(void) {
    NWindow *window = nwindowGetDefault();
    if (!window || R_FAILED(framebufferCreate(&framebuffer, window, 1280, 720, PIXEL_FORMAT_RGBA_8888, 2)))
        return false;
    if (R_FAILED(framebufferMakeLinear(&framebuffer))) {
        framebufferClose(&framebuffer);
        return false;
    }
    appletSetScreenShotPermission(AppletScreenShotPermission_Enable);
    return true;
}

static void notify(u32 notice) {
    view.notice = notice;
    notice_until = armGetSystemTick() + 3 * armGetSystemTickFreq();
}

static void sample_controller(void) {
    static u64 next;
    u64 now = armGetSystemTick();
    if (now < next)
        return;
    next = now + armGetSystemTickFreq() / 2;
    u32 pct;
    view.charge = battery && R_SUCCEEDED(psmGetBatteryChargePercentage(&pct)) && pct <= 100 ? pct + 1 : 0;
    memset(view.colors, 0, sizeof(view.colors));
    const HidNpadIdType ids[] = {HidNpadIdType_Handheld, HidNpadIdType_No1};
    for (int i = 0; i < 2; i++) {
        u32 style = hidGetNpadStyleSet(ids[i]);
        if (i ? !(style & HidNpadStyleTag_NpadJoyDual)
              : !(style & HidNpadStyleTag_NpadHandheld) && !padIsHandheld(&pad))
            continue;
        HidNpadControllerColor l = {0}, r = {0};
        if (R_SUCCEEDED(hidGetNpadControllerColorSplit(ids[i], &l, &r)) && l.main && r.main) {
            view.colors[0] = l.main;
            view.colors[1] = l.sub;
            view.colors[2] = r.main;
            view.colors[3] = r.sub;
            break;
        }
    }
}

// Present only on a state change or occasional refresh. Repainting each
// 4 KiB of a map would throttle the USB link to the display frame rate.
static void display(u32 phase, bool save) {
    static Dashboard shown;
    static u64 next;
    u64 now = armGetSystemTick();
    sample_controller();
    view.phase = phase;
    view.files = files;
    view.folders = folders;
    view.skipped = skipped;
    if (now >= notice_until || save)
        view.notice = 0;
    if (!redraw_dashboard && !save && now < next && !memcmp(&view, &shown, sizeof(view)))
        return;
    u32 stride = 0;
    void *pixels = framebufferBegin(&framebuffer, &stride);
    bool ok = orbit_draw(pixels, stride, &view, save);
    framebufferEnd(&framebuffer);
    shown = view;
    redraw_dashboard = false;
    next = now + armGetSystemTickFreq() * 2;
    if (save)
        notify(ok ? SAVED : SAVE_ERROR);
}
