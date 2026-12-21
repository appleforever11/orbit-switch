//! HID and USB report loop. Display and storage are owned by this thread.
use crate::{
    MODEL,
    screen::{self, Connection, H, State, Surface, W},
};
use core::{
    ffi::{c_char, c_void},
    ptr::addr_of_mut,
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
const Y: u64 = 1 << 3;

// Larger than both SDK Framebuffer layouts. Only accessed by the SDK.
#[repr(C, align(16))]
struct Framebuffer([u8; 256]);
unsafe extern "C" {
    fn nwindowGetDefault() -> *mut c_void;
    fn framebufferCreate(
        fb: *mut Framebuffer,
        win: *mut c_void,
        w: u32,
        h: u32,
        format: u32,
        n: u32,
    ) -> u32;
    fn framebufferMakeLinear(fb: *mut Framebuffer) -> u32;
    fn framebufferClose(fb: *mut Framebuffer);
    fn framebufferBegin(fb: *mut Framebuffer, stride: *mut u32) -> *mut u8;
    fn framebufferEnd(fb: *mut Framebuffer);
    fn appletSetScreenShotPermission(permission: u32) -> u32;
    fn open(path: *const c_char, flags: i32, ...) -> i32;
    fn close(fd: i32) -> i32;
    fn write(fd: i32, bytes: *const u8, len: usize) -> isize;
    fn unlink(path: *const c_char) -> i32;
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
// SD is mounted by the SDK's default app initialization. Create new files
// exclusively, even if the user has renamed or copied a previous screenshot.
fn capture(data: &[u8], stride: usize) -> bool {
    #[cfg(feature = "preview")]
    let mut path = *b"sdmc:/switch/OrbitLinkPreview/OrbitLink-00.bmp\0";
    #[cfg(not(feature = "preview"))]
    let mut path = *b"sdmc:/switch/OrbitLink-00.bmp\0";
    for i in 0..100 {
        let n = path.len() - 7;
        path[n] = b'0' + i / 10;
        path[n + 1] = b'0' + i % 10;
        // SAFETY: NUL-terminated path and open flags from devkitA64 newlib
        // (O_WRONLY | O_CREAT | O_EXCL). The descriptor is local to this call.
        unsafe {
            let fd = open(path.as_ptr().cast(), 0xa01, 0o600);
            if fd < 0 {
                continue;
            }
            let ok = screen::bmp(data, stride, |b| {
                write(fd, b.as_ptr(), b.len()) == b.len() as isize
            });
            if close(fd) == 0 && ok {
                return true;
            }
            unlink(path.as_ptr().cast());
            break;
        }
    }
    false
}
fn draw(fb: &mut Framebuffer, state: State, save: bool) -> bool {
    // SAFETY: the SDK owns the linear buffer until framebufferEnd. Use its
    // byte stride, validate dimensions, and never retain a reference afterwards.
    unsafe {
        let mut stride = 0;
        let ptr = framebufferBegin(fb, &mut stride);
        if ptr.is_null() {
            return false;
        }
        let pitch = stride as usize;
        let ok = if (W * 4..=8192).contains(&pitch) {
            let pixels = core::slice::from_raw_parts_mut(ptr, H * pitch);
            Surface::new(pixels, pitch).render(state);
            !save || capture(pixels, pitch)
        } else {
            false
        };
        framebufferEnd(fb);
        ok
    }
}
#[panic_handler]
fn panic(_: &core::panic::PanicInfo) -> ! {
    loop {
        core::hint::spin_loop()
    }
}
#[unsafe(no_mangle)]
pub extern "C" fn main(_argc: i32, _argv: *const *const c_char) -> i32 {
    // SAFETY: single-threaded libnx/libounce app lifecycle. Every pointer
    // passed to C is live for the duration of its use. Pad and Colors match
    // the C layouts. No write to the aligned DMA page while a URB is pending.
    unsafe {
        #[cfg(feature = "online")]
        let correct_path = _argc > 0
            && !_argv.is_null()
            && !(*_argv).is_null()
            && crate::install::expected_path(core::ffi::CStr::from_ptr(*_argv));
        #[cfg(feature = "online")]
        let mut prompt = crate::update::Prompt::Idle;
        let mut fb = Framebuffer([0; 256]);
        let window = nwindowGetDefault();
        if window.is_null() || framebufferCreate(&mut fb, window, W as u32, H as u32, 1, 2) != 0 {
            return 1;
        }
        if framebufferMakeLinear(&mut fb) != 0 {
            framebufferClose(&mut fb);
            return 1;
        }
        let _ = appletSetScreenShotPermission(1);
        let mut last = None;
        let mut notice = None;
        let mut age = 0u32;
        let mut prev = 0u64;
        padConfigureInput(1, 0x1f);
        let mut pad = Pad::default();
        padInitializeWithMask(&mut pad, (1 << HANDHELD) | 1);
        let class = [0xff, 0x52, 0x42];
        let result = usbCommsInitializeEx(1, class.as_ptr(), 0x1209, 1);
        let battery = psmInitialize() == 0;
        let mut pending = false;
        let mut urb = 0;
        let mut last_send = None;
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
            for (field, v) in report[8..].as_chunks_mut::<4>().0.iter_mut().zip([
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
                            last_send = Some(count);
                        }
                        pending = false;
                    }
                }
                if !pending && count.is_multiple_of(5) {
                    ptr.copy_from_nonoverlapping(report.as_ptr(), report.len());
                    pending = usbCommsWriteAsync(ptr, report.len(), &mut urb, 0) == 0;
                }
            }
            let pressed = pad.current & !prev;
            prev = pad.current;
            let save = pressed & Y != 0;
            if age == 0 {
                notice = None;
            } else {
                age -= 1;
            }
            let state = State {
                usb: if result != 0 {
                    Connection::Unavailable
                } else if last_send.is_some_and(|t| count.wrapping_sub(t) < 45) {
                    Connection::Streaming
                } else {
                    Connection::Waiting
                },
                battery: report[6].checked_sub(1),
                colors: valid.then_some([l.body, l.buttons, r.body, r.buttons]),
                footer: if save { None } else { notice },
                banner: None,
                #[cfg(feature = "online")]
                offered: None,
            };
            #[cfg(feature = "online")]
            let state = {
                use crate::{install, update::Prompt};
                let mut state = state;
                if pressed & 3 == 1 && matches!(prompt, Prompt::Consent | Prompt::Offer(_)) {
                    let mut busy = state;
                    busy.banner = Some(if prompt == Prompt::Consent {
                        (
                            "Checking for updates",
                            "Contacting GitHub and verifying the signed release.",
                        )
                    } else {
                        (
                            "Installing update",
                            "Keep the console powered on and the microSD inserted.",
                        )
                    });
                    busy.footer = Some("Please wait");
                    draw(&mut fb, busy, false);
                    last = None;
                }
                prompt.press(pressed, install::check, |r| {
                    install::install(r, correct_path)
                });
                prompt.describe(&mut state);
                state
            };
            if last != Some(state) || save || count.is_multiple_of(40) {
                let ok = draw(&mut fb, state, save);
                if ok {
                    last = Some(state);
                }
                if save {
                    notice = Some(if ok {
                        "Screen saved to microSD"
                    } else {
                        "Could not save. Check the microSD."
                    });
                    age = 55;
                }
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
        framebufferClose(&mut fb);
        0
    }
}
