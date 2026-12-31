// Only the file worker touches the exchange, its DMA buffer and EP2.
// The USB control thread joins it before closing or replacing endpoints.
#include <switch/runtime/util/utf.h>
static FsFileSystem *sd;
static FsDirectoryEntry entries[64];
#include "exchange.h"
static Thread orbit_file_thread;
static atomic_bool orbit_files_run;
static bool orbit_files_started;

static bool orbit_transfer(S2UsbEndpoint *ep, bool sending) {
    UsbDsReportData reports = {0};
    u32 id, requested=0, actual=0;
    eventClear(&ep->completion_event);
    armDCacheFlush(&packet,sizeof(packet));
    Result rc=s2_usb_ep_post_async(ep,&packet,sizeof(packet),&id);
    if(R_FAILED(rc)) return false;
    u64 begin=armGetSystemTick();
    while(atomic_load(&orbit_files_run)) {
        if(R_SUCCEEDED(eventWait(&ep->completion_event,50000000ULL))) {
            eventClear(&ep->completion_event);
            if(R_FAILED(s2_usb_ep_get_report(ep,&reports)) ||
               R_FAILED(usbDsParseReportData(&reports,id,&requested,&actual)) ||
               actual!=sizeof(packet)) return false;
            if(!sending) armDCacheFlush(&packet,sizeof(packet));
            return true;
        }
        u64 now=armGetSystemTick();
        if(staging && now-activity > 30*armGetSystemTickFreq()) cancel_upload();
        if(sending && now-begin>10*armGetSystemTickFreq()) break;
    }
    s2_usb_ep_cancel(ep);
    eventWait(&ep->completion_event,100000000ULL);
    s2_usb_ep_get_report(ep,&reports);
    eventClear(&ep->completion_event);
    return false;
}
static void orbit_files_main(void *arg) {
    (void)arg;
    sd=fsdevGetDeviceFileSystem("sdmc");
    while(atomic_load(&orbit_files_run)) {
        if(!orbit_transfer(&g_usb_dev.files_out,false)) {
            cancel_upload();
            s2_sleep_ms(50);
            continue;
        }
        if(!atomic_load(&orbit_files_run)) break;
        bool enabled=sd && !memcmp(packet.magic,"ORB2",4) && paired(packet.key);
        memset(packet.key,0,32);
        bool ok=enabled && exchange() && packet.length<=sizeof(packet.data);
        if(!ok) cancel_upload();
        if(!ok || packet.command==3) packet.length=0;
        memset(packet.data+packet.length,0,sizeof(packet.data)-packet.length);
        packet.command=ok?0:enabled?1:2;
        if(!orbit_transfer(&g_usb_dev.files_in,true)) cancel_upload();
    }
    cancel_upload();
}
static void orbit_files_stop(void) {
    if(!orbit_files_started) return;
    atomic_store(&orbit_files_run,false);
    threadWaitForExit(&orbit_file_thread);
    threadClose(&orbit_file_thread);
    orbit_files_started=false;
}
static void orbit_files_start(void) {
    if(orbit_files_started) return;
    atomic_store(&orbit_files_run,true);
    orbit_files_started=s2_spawn_thread(&orbit_file_thread,orbit_files_main,NULL,0x10000,0x32,-2);
    poc_log("[USB] OrbitCombo exchange worker=%u", (unsigned)orbit_files_started);
}
