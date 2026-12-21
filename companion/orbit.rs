//! Orbit Link. Built separately against the console's HID, console and USB ABI.
//! No SD, internet, commands from the host or controller configuration writes.
#![no_std]
#![no_main]
use core::{
    ffi::{c_char, c_void},
    ptr::{addr_of_mut, null_mut},
};

#[repr(C)]
#[derive(Clone, Copy, Default)]
struct Colors {
    body: u32,
    buttons: u32,
}
#[repr(C)]
#[derive(Default)]
struct Pad {
    ids: [u8; 4],
    styles: u32,
    attributes: u32,
    current: u64,
    previous: u64,
    sticks: [i32; 4],
    triggers: [u32; 2],
}
const _: () = assert!(
    size_of::<Pad>() == 56 && core::mem::offset_of!(Pad, current) == 16 && size_of::<Colors>() == 8
);
#[repr(align(4096))]
struct Page([u8; 4096]);
static mut REPORT: Page = Page([0; 4096]);
const HANDHELD: u32 = 0x20;
const PLUS: u64 = 1 << 10;
#[cfg(switch2)]
const MODEL: u8 = 2;
#[cfg(not(switch2))]
const MODEL: u8 = 1;

unsafe extern "C" {
    fn consoleInit(console: *mut c_void) -> *mut c_void;
    fn consoleUpdate(console: *mut c_void);
    fn consoleExit(console: *mut c_void);
    fn puts(msg: *const c_char) -> i32;
    fn printf(fmt: *const c_char, ...) -> i32;
    fn padConfigureInput(players: u32, style: u32);
    fn padInitializeWithMask(pad: *mut Pad, mask: u64);
    fn padUpdate(pad: *mut Pad);
    fn psmInitialize() -> u32;
    fn psmExit();
    fn psmGetBatteryChargePercentage(out: *mut u32) -> u32;
    fn appletMainLoop() -> bool;
    fn svcSleepThread(ns: i64);
    fn hidGetNpadDeviceType(id: u32) -> u32;
    fn hidGetNpadStyleSet(id: u32) -> u32;
    fn hidGetNpadControllerColorSplit(id: u32, l: *mut Colors, r: *mut Colors) -> u32;
    fn usbCommsInitializeEx(count: u32, info: *const u8, vendor: u16, id: u16) -> u32;
    fn usbCommsExit();
    fn usbCommsWriteAsync(buf: *const u8, len: usize, urb: *mut u32, index: u32) -> u32;
    fn usbCommsGetWriteCompletionEvent(index: u32) -> *mut c_void;
    fn usbCommsGetWriteResult(urb: u32, bytes: *mut u32, index: u32) -> u32;
    fn eventWait(ev: *mut c_void, timeout: u64) -> u32;
}
#[panic_handler]
fn panic(_: &core::panic::PanicInfo) -> ! {
    loop {
        core::hint::spin_loop()
    }
}
#[unsafe(no_mangle)]
pub extern "C" fn main() -> i32 {
    // SAFETY: single-threaded libnx/libounce app lifecycle. Every pointer
    // passed to C is live for the duration of its use. Pad and Colors match
    // the C layouts. No write to the aligned DMA page while a URB is pending.
    unsafe {
        let console = consoleInit(null_mut());
        if console.is_null() {
            return 1;
        }
        padConfigureInput(1, 0x1f);
        let mut pad = Pad::default();
        padInitializeWithMask(&mut pad, (1 << HANDHELD) | 1);
        let class = [0xff, 0x52, 0x42];
        let result = usbCommsInitializeEx(1, class.as_ptr(), 0x1209, 1);
        let battery = psmInitialize() == 0;
        let mut pending = false;
        let mut urb = 0;
        let mut sent = 0u32;
        let mut count = 0u32;
        let mut report = [0u8; 64];
        report[..4].copy_from_slice(b"ORB2");
        report[4] = MODEL;
        let ptr = addr_of_mut!(REPORT.0).cast::<u8>();
        while appletMainLoop() {
            padUpdate(&mut pad);
            if pad.current & PLUS != 0 {
                break;
            }
            let mut l = Colors::default();
            let mut r = Colors::default();
            let style = hidGetNpadStyleSet(HANDHELD);
            let kind = hidGetNpadDeviceType(HANDHELD);
            // libounce reports newer device types than the original Joy-Con
            // bit mask. Ask HID for the handheld slot's colors directly.
            let status = hidGetNpadControllerColorSplit(HANDHELD, &mut l, &mut r);
            let active = pad.ids[3] != 0 || style & 2 != 0;
            let valid = active && status == 0 && l.body != 0 && r.body != 0;
            let mut lp = Colors::default();
            let mut rp = Colors::default();
            let altstyle = hidGetNpadStyleSet(0);
            let alt = if altstyle != 0 {
                hidGetNpadControllerColorSplit(0, &mut lp, &mut rp)
            } else {
                u32::MAX
            };
            report[5] = u8::from(valid);
            if battery && count.is_multiple_of(80) {
                let mut pct = 0;
                report[6] = if psmGetBatteryChargePercentage(&mut pct) == 0 && pct <= 100 {
                    pct as u8 + 1
                } else {
                    0
                };
            }
            for (field, v) in report[8..].chunks_exact_mut(4).zip([
                l.body,
                l.buttons,
                r.body,
                r.buttons,
                style,
                kind,
                pad.attributes,
                status,
                altstyle,
                alt,
                lp.body,
                lp.buttons,
                rp.body,
                rp.buttons,
            ]) {
                field.copy_from_slice(&v.to_le_bytes());
            }
            if result == 0 {
                if pending {
                    let event = usbCommsGetWriteCompletionEvent(0);
                    if !event.is_null() && eventWait(event, 0) == 0 {
                        let mut n = 0;
                        if usbCommsGetWriteResult(urb, &mut n, 0) == 0 && n == report.len() as u32 {
                            sent = sent.wrapping_add(1);
                        }
                        pending = false;
                    }
                }
                if !pending && count.is_multiple_of(5) {
                    ptr.copy_from_nonoverlapping(report.as_ptr(), report.len());
                    pending = usbCommsWriteAsync(ptr, report.len(), &mut urb, 0) == 0;
                }
            }
            if count.is_multiple_of(10) {
                puts(c"\x1b[2J\x1b[2;3HOrbit Link 0.2.1  /  Joy-Con colors\n".as_ptr());
                puts(
                    c"  Attach both controllers and connect a USB data cable to your computer."
                        .as_ptr(),
                );
                puts(c"  Open Orbit on your computer. Press + to exit.\n".as_ptr());
                if valid {
                    printf(c"  Left  %08X    Right  %08X\n".as_ptr(), l.body, r.body);
                } else {
                    puts(c"  Waiting for a handheld pair with color data.".as_ptr());
                }
                printf(
                    c"  Handheld  %08X    HID  %08X    Status  %08X\n".as_ptr(),
                    style,
                    kind,
                    status,
                );
                if result == 0 {
                    printf(c"  USB reports sent  %u\n".as_ptr(), sent);
                } else {
                    printf(c"  USB unavailable  %08X\n".as_ptr(), result);
                }
                consoleUpdate(console);
            }
            count = count.wrapping_add(1);
            svcSleepThread(50_000_000);
        }
        if result == 0 {
            usbCommsExit();
        }
        if battery {
            psmExit();
        }
        consoleExit(console);
        0
    }
}
