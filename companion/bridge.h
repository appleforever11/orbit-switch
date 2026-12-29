// Each interface owns its DMA buffer until its asynchronous completion.
#include "exchange.h"
enum { MAP = 0, LINK = 1, EXCHANGE = 2 };
typedef struct {
    u32 id;
    bool pending;
} Transfer;

static u8 telemetry[4096] __attribute__((aligned(4096)));
typedef struct {
    Transfer usb;
    u64 next;
} Link;
static void link_tick(Link *link) {
    Transfer *t = &link->usb;
    if (t->pending) {
        if (R_FAILED(eventWait(usbCommsGetWriteCompletionEvent(LINK), 0)))
            return;
        u32 n = 0;
        usbCommsGetWriteResult(t->id, &n, LINK);
        t->pending = false;
    }
    u64 now = armGetSystemTick();
    if (now < link->next)
        return;
    link->next = now + armGetSystemTickFreq() / 2;
    memcpy(telemetry, "ORB1", 4);
    telemetry[4] = ORBIT_MODEL;
    telemetry[5] = view.colors[0] && view.colors[2];
    telemetry[6] = view.charge;
    telemetry[7] = 0;
    memcpy(telemetry + 8, view.colors, 16);
    t->pending = R_SUCCEEDED(usbCommsWriteAsync(telemetry, 24, &t->id, LINK));
}

// Keep the desktop's 256 KiB ORBF packet intact on the wire. The SDK only
// promises page-sized asynchronous transfers, so assemble it 4 KiB at a time.
typedef struct {
    Transfer usb;
    u32 offset;
    bool replying;
    bool restricted;
} FilePipe;
static Event *file_event(const FilePipe *pipe) {
    return pipe->replying ? usbCommsGetWriteCompletionEvent(EXCHANGE)
                          : usbCommsGetReadCompletionEvent(EXCHANGE);
}
static void file_tick(FilePipe *pipe) {
    Transfer *t = &pipe->usb;
    if (t->pending) {
        if (R_FAILED(eventWait(file_event(pipe), 0)))
            return;
        t->pending = false;
        u32 n = 0;
        Result rc = pipe->replying ? usbCommsGetWriteResult(t->id, &n, EXCHANGE)
                                   : usbCommsGetReadResult(t->id, &n, EXCHANGE);
        if (R_FAILED(rc) || n != 4096) {
            cancel_upload();
            pipe->offset = 0;
            pipe->replying = false;
        } else if ((pipe->offset += n) == sizeof(packet)) {
            if (!pipe->replying) {
                pipe->restricted = packet.command != 4 && enabled;
                bool ok = exchange() && packet.length <= sizeof(packet.data);
                if (!ok)
                    cancel_upload();
                // Do not echo failed responses, stale directory entries or
                // an uploaded file back to the client.
                if (!ok || packet.command == 3)
                    packet.length = 0;
                memset(packet.data + packet.length, 0, sizeof(packet.data) - packet.length);
                packet.command = ok ? 0 : enabled ? 1 : 2;
            }
            pipe->replying = !pipe->replying;
            pipe->offset = 0;
        }
    }
    u8 *chunk = (u8 *)&packet + pipe->offset;
    // X can revoke access while a file reply is pending. Stop sending
    // the content on the very next page. A short packet makes the host
    // discard that incomplete response instead of saving corrupted data.
    if (pipe->replying && pipe->restricted && !enabled) {
        pipe->replying = false;
        pipe->offset = 0;
        chunk = (u8 *)&packet;
        t->pending = R_SUCCEEDED(usbCommsWriteAsync(chunk, 1, &t->id, EXCHANGE));
        pipe->replying = t->pending;
        return;
    }
    Result rc = pipe->replying ? usbCommsWriteAsync(chunk, 4096, &t->id, EXCHANGE)
                               : usbCommsReadAsync(chunk, 4096, &t->id, EXCHANGE);
    t->pending = R_SUCCEEDED(rc);
}
