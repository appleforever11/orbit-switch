#!/bin/bash
set -euo pipefail
cd "$(dirname "$0")/.."
export DEVKITPRO="${DEVKITPRO:-/opt/devkitpro}"
src="${ORBIT_SOURCES:-$PWD/.local/store}"
dvr="$src/OunceDVR"
pad="$src/OunceControl"
test "$(git -C "$dvr" rev-parse HEAD)" = 5b9dfc55369b4d6356e35dddc92ae7a06bc71f97
test "$(git -C "$pad" rev-parse HEAD)" = fb74b4f85dc64eb44ace992eff369e03047b61e8
test "$(git -C "$dvr/kaihen-patched" rev-parse HEAD)" = fab60ddb14cc29d56037f5c51b6d0ee1303f0772
work=$(mktemp -d /tmp/orbit-dvr.XXXXXX)
trap 'rm -rf "$work"' EXIT
git -C "$dvr" archive HEAD stream-module | tar -x -C "$work"
git -C "$dvr/kaihen-patched" archive HEAD libkaihen | tar -x -C "$work"
git -C "$pad" archive HEAD include third_party | tar -x -C "$work"
cp companion/dockless/pair.h "$work/stream-module/source/"
python3 - "$work/stream-module/source" <<'PY'
from pathlib import Path
import sys
root=Path(sys.argv[1])
def edit(name,old,new):
 p=root/name
 s=p.read_text()
 assert s.count(old)==1,old
 p.write_text(s.replace(old,new))
edit("main.c",'#include "s2_usb.h"','#include "s2_usb.h"\n#include "pair.h"')
edit("main.c","        run_stream_server();", """        // Give the loader time to finish its plugin directory walk.
        s2_sleep_ms(4000u);
        if (atomic_load(&g_running) && orbit_load_pairing()) {
            atomic_store(&g_usb_enabled, true);
            run_stream_server();
        }""")
# The original update and control listener is never started.
edit("main.c","static void ctrl_thread_main(void* arg) {","static void __attribute__((unused)) ctrl_thread_main(void* arg) {")
edit('main.c','static void run_stream_server(void) {','#include <poll.h>\n#include "wire.h"\nstatic void run_stream_server(void) {')
edit('main.c','&ctrl_thr, ctrl_thread_main,','&ctrl_thr, wire_main,')
edit('main.c','static bool tcp_recv_file_atomic', '#include "wifi.h"\nstatic bool tcp_recv_file_atomic')
edit('main.c','tcp_send_all(s->fd, s->buf[slot], len)','wifi_send(s->fd, s->buf[slot], len)')
edit('main.c','            stream_home_mjpeg(cli, false, bound_ip);','            if (!s2_usb_is_streaming() && wifi_auth(cli) && !s2_usb_is_streaming()) { wifi_begin(cli); stream_home_mjpeg(cli, false, bound_ip); wifi_end(); }\n            crypto_wipe(wifi_key,32); crypto_wipe(input_key,32);')
edit('main.c','static int open_listen_socket(u16 port, int backlog) {','static int open_listen_socket(u16 port, int backlog) { if(port!=S2_STREAM_PORT && port!=9094) return -1;')
edit('s2_usb.h' ,'&i_prod, "OunceDVR"','&i_prod, "Orbit OunceDVR 1"')
edit('main.c','static void usb_ctrl_thread_main(void* arg) {','''#include "discovery.h"
extern void orbit_tick(bool active);
extern void orbit_report(const void *bytes);
static void usb_ctrl_thread_main(void* arg) {''')
edit('main.c','        s2_flush_settings_if_due(false);\n        if (!atomic_load(&g_usb_enabled)', '''        discovery_poll();
        const bool paired_wifi=atomic_load(&g_tcp_viewer_active) && wifi_poll();
        orbit_tick(paired_wifi || s2_usb_is_streaming());
        s2_flush_settings_if_due(false);
        if (!atomic_load(&g_usb_enabled)''')
edit('main.c','                    if (pkt.magic == S2_USB_CMD_START) {','''                    if ((pkt.magic == 0x3150524fU || pkt.magic == 0x3154524fU) && xfer_sz == 20 && s2_usb_is_streaming()) {
                        armDCacheFlush(rx_buf,20);
                        orbit_report(rx_buf);
                    } else if (pkt.magic == S2_USB_CMD_START) {
                        orbit_tick(false);''')
edit('main.c','    free(rx_buf);\n}', '    orbit_tick(false);\n    free(rx_buf);\n}')
edit('main.c','            svcSleepThread(50000000ULL);\n            continue;\n        }\n\n        if (!g_usb_dev.active)', '            svcSleepThread(paired_wifi ? 4000000ULL : 50000000ULL);\n            continue;\n        }\n\n        if (!g_usb_dev.active)')
edit('main.c','        if (!s2_usb_is_streaming() || !atomic_load(&g_usb_want_audio)) {','''        const u32 wireless=atomic_load(&wifi_generation);
        if (!wireless && (!s2_usb_is_streaming() || !atomic_load(&g_usb_want_audio))) {''')
edit('main.c','while (atomic_load(&g_running) && s2_usb_is_streaming_gen(my_gen) &&\n               atomic_load(&g_usb_want_audio)) {','while (atomic_load(&g_running) && (wireless ? wireless==atomic_load(&wifi_generation) : (s2_usb_is_streaming_gen(my_gen) && atomic_load(&g_usb_want_audio)))) {')
edit('main.c','            if (!atomic_load(&g_running) || !s2_usb_is_streaming_gen(my_gen)) break;\n\n            bool ring_err', '            if (!atomic_load(&g_running) || (wireless ? wireless!=atomic_load(&wifi_generation) : !s2_usb_is_streaming_gen(my_gen))) break;\n\n            bool ring_err')
edit('main.c','            if (!s2_usb_send_packet(pcm_buf,','''            if (wireless) {
                if(!wifi_audio(wireless,pcm_buf,sizeof(ahdr)+got))break;
                continue;
            }
            if (!s2_usb_send_packet(pcm_buf,''')

h=root/'s2_usb.h'
v=h.read_text()
v=v[:v.index('    /* Native Switch 2 usb.gen2')]+v[v.index('    struct usb_interface_descriptor intf_desc'):]
h.write_text(v[:v.index('static Result s2_usb_interface_set_winusb_guid')]+v[v.index('static Result s2_usb_interface_register_endpoint'):])
edit('main.c','        (void)usbDsGetSpeed(&sp);','''        Result speed_rc=usbDsGetSpeed(&sp);
        static unsigned last_state=~0u, last_speed=~0u, samples=0, logs=0, retries=0;
        if (logs<48 && (last_state!=(unsigned)st || last_speed!=(unsigned)sp || samples==100)) {
            poc_log("[USB] OrbitDrive state=%u configured=%u speed=%u speed_rc=%x hos=%x", (unsigned)st, (unsigned)UsbState_Configured, (unsigned)sp, speed_rc, hosversionGet());
            logs++;
        }
        last_state=st;
        last_speed=sp;
        if (st==UsbState_Configured) samples=0;
        else if (++samples>=300 && retries<2 && !s2_usb_is_streaming()) {
            samples=0;
            retries++;
            poc_log("[USB] re-enumeration %u",retries);
            s2_usb_rx_cancel_drain();
            s2_usb_dev_close(&g_usb_dev);
            atomic_store(&g_usb_dev_is_open,false);
            atomic_store(&g_usb_last_state,0u);
            s2_sleep_ms(1000u);
            continue;
        }''')

PY
cp companion/dockless/{files,exchange}.h "$work/stream-module/source/"
python3 scripts/combo.py "$work/stream-module/source"
make -C "$work/libkaihen" -j4
mkdir -p "$work/stream-module/build"
"$DEVKITPRO/devkitA64/bin/aarch64-none-elf-g++" -DORBIT_PAIRED -std=gnu++20 -mcpu=cortex-a78c+crypto -mtp=soft -fPIE -O2 -Wall -Wextra -Werror -fno-rtti -fno-exceptions -ffunction-sections -fdata-sections -D__SWITCH__ -D__SWITCH2__ -isystem "$DEVKITPRO/libounce/include" -I"$work/include" -I"$work/third_party/gamepad-dsp-engine/include" -c companion/dockless/pad.cpp -o "$work/stream-module/build/pad.o"
cp companion/dockless/{wifi.h,discovery.h,wire.h,wire_policy.h,vendor/monocypher.h} "$work/stream-module/source/"
"$DEVKITPRO/devkitA64/bin/aarch64-none-elf-gcc" -O3 -mcpu=cortex-a78c+crypto -mtp=soft -fPIE -ffunction-sections -fdata-sections -c companion/dockless/vendor/monocypher.c -o "$work/stream-module/build/mono.o"
"$DEVKITPRO/devkitA64/bin/aarch64-none-elf-gcc" -O2 -mcpu=cortex-a78c+crypto -mtp=soft -fPIE -ffunction-sections -fdata-sections -D__SWITCH__ -D__SWITCH2__ -isystem "$DEVKITPRO/libounce/include" -Icompanion/dockless/vendor -Wall -Werror -c companion/dockless/wireless.c -o "$work/stream-module/build/wireless.o"
make -C "$work/stream-module" KAIHEN_DIR="$work" OBJS="build/main.o build/pad.o build/mono.o build/wireless.o"
out=target/dockless
mkdir -p "$out"
cp "$work/stream-module/OunceDVR.nso" "$out/OrbitDrive.nso"
cp "$dvr/LICENSE" "$out/OunceDVR-LICENSE"
cp "$pad/LICENSE" "$out/OunceControl-LICENSE"
cp "$work/libkaihen/LICENSE" "$out/libkaihen-LICENSE"
shasum -a 256 "$out/OrbitDrive.nso"
