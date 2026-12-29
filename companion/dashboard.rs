//! Unified Switch dashboard. This renderer also runs in a desktop test fixture.
use super::*;
use core::fmt::{self, Write};

const CYAN: u32 = 0x69dcff;
const LILAC: u32 = 0xcbadff;
pub const VERSION: &str = include_str!("VERSION");

// Keep this in sync with Dashboard in dashboard.h. Numbers cross the ABI as
// ordinary integers so no C enum or bool can produce an invalid Rust value.
#[repr(C)]
#[derive(Clone, Copy, Default)]
pub struct Dashboard {
    pub capacity: u64,
    pub free: u64,
    pub files: u32,
    pub folders: u32,
    pub skipped: u32,
    pub phase: u32,
    pub charge: u32,
    pub colors: [u32; 4],
    pub exchange: u32,
    pub notice: u32,
    pub sent: u32,
}
const _: () = assert!(size_of::<Dashboard>() == 64);

// All dynamic labels are ASCII. No allocation in the renderer.
struct Label([u8; 96], usize);
impl Write for Label {
    fn write_str(&mut self, s: &str) -> fmt::Result {
        let end = self.1 + s.len();
        self.0
            .get_mut(self.1..end)
            .ok_or(fmt::Error)?
            .copy_from_slice(s.as_bytes());
        self.1 = end;
        Ok(())
    }
}
impl Surface<'_> {
    pub(super) fn label(
        &mut self,
        x: i32,
        y: i32,
        face: usize,
        color: u32,
        value: fmt::Arguments<'_>,
    ) {
        let mut label = Label([0; 96], 0);
        if label.write_fmt(value).is_ok() {
            self.text(x, y, face, color, &label.0[..label.1]);
        }
    }
    pub(super) fn bar(&mut self, x: i32, y: i32, width: i32, height: i32, color: u32) {
        for py in y..y + height {
            for px in x..x + width {
                self.pixel(px, py, color, 255);
            }
        }
    }
    fn tint(&mut self, x: i32, y: i32, name: &[u8], word: u32) {
        self.text(x, y, 4, PALE, name);
        if word == 0 {
            self.text(x + 106, y, 4, PALE, b"--");
            return;
        }
        let [r, g, b, _] = word.to_le_bytes();
        let rgb = u32::from_be_bytes([0, r, g, b]);
        self.dot(x + 99, y - 7, 10, 0xa2aec4);
        self.dot(x + 99, y - 7, 9, rgb);
        self.label(x + 116, y, 4, WHITE, format_args!("#{rgb:06X}"));
    }
    fn storage(&mut self, s: Dashboard) {
        self.text(87, 204, 2, WHITE, b"microSD");
        let (message, color) = match s.phase {
            0 => ("Scanning folders...", CYAN),
            1 => ("Reading game library...", CYAN),
            5 => ("Card unavailable", YELLOW),
            _ if s.sent != 0 => ("Snapshot sent", MINT),
            _ => ("Launch snapshot", PALE),
        };
        self.text(365, 201, 4, color, message.as_bytes());
        if s.capacity != 0 && s.free <= s.capacity {
            let gb = |bytes| (bytes / 1_000_000_000u64, bytes / 100_000_000u64 % 10);
            let (whole, decimal) = gb(s.free);
            self.label(87, 270, 3, WHITE, format_args!("{whole}.{decimal} GB free"));
            let (whole, decimal) = gb(s.capacity);
            self.label(
                87,
                309,
                0,
                PALE,
                format_args!("of {whole}.{decimal} GB total"),
            );
            let used = (s.capacity - s.free) as u128;
            let width = (510 * used / u128::from(s.capacity)) as i32;
            self.bar(93, 337, 510, 12, 0x44536d);
            self.dot(93, 343, 6, 0x44536d);
            self.dot(603, 343, 6, 0x44536d);
            if width > 0 {
                self.bar(93, 337, width, 12, CYAN);
                self.dot(93, 343, 6, CYAN);
                self.dot(93 + width, 343, 6, CYAN);
            }
            self.label(87, 400, 1, WHITE, format_args!("{} files", s.files));
            self.label(354, 400, 1, WHITE, format_args!("{} folders", s.folders));
            if s.skipped > 0 {
                self.label(
                    87,
                    441,
                    4,
                    YELLOW,
                    format_args!("{} skipped or excluded", s.skipped),
                );
            } else {
                let hint: &[u8] = match s.phase {
                    0 | 1 => b"Keep Orbit open while the scan finishes.",
                    4 => b"Close other USB tools and reopen Orbit.",
                    _ if s.sent != 0 => b"Reopen Orbit here to scan again.",
                    _ => b"Open Storage in Orbit on your computer.",
                };
                self.text(87, 441, 4, PALE, hint);
            }
        } else {
            self.text(87, 285, 2, WHITE, b"Could not read this card");
            self.text(87, 339, 0, PALE, b"Check the microSD and reopen Orbit.");
        }
    }
    fn controllers(&mut self, s: Dashboard) {
        self.text(686, 204, 2, WHITE, b"Joy-Con");
        let pair = s.colors[0] != 0 && s.colors[2] != 0;
        if pair {
            self.text(1040, 201, 4, MINT, b"Pair detected");
        } else {
            self.text(938, 201, 4, PALE, b"Connect both Joy-Con");
        }
        for (i, side) in [b"Left".as_slice(), b"Right"].into_iter().enumerate() {
            let x = 703 + i as i32 * 259;
            self.text(x + 80, 232, 4, if i == 0 { CYAN } else { LILAC }, side);
            self.tint(x, 419, b"Shell", s.colors[2 * i]);
            self.tint(x, 449, b"Buttons", s.colors[2 * i + 1]);
        }
    }
    pub fn dashboard(&mut self, s: Dashboard) {
        for (to, from) in self
            .bytes
            .chunks_exact_mut(self.stride)
            .zip(BACKGROUND.as_chunks::<{ W * 4 }>().0)
        {
            to[..W * 4].copy_from_slice(from);
        }
        self.text(157, 78, 3, WHITE, b"Orbit");
        let model = if crate::MODEL == 2 {
            "Nintendo Switch 2"
        } else {
            "Nintendo Switch"
        };
        self.label(
            158,
            110,
            4,
            PALE,
            format_args!("{}   /   v{}", model, VERSION.trim()),
        );
        let (status, color) = match s.phase {
            0 | 1 => ("Preparing USB", CYAN),
            2 => ("Ready for USB", PALE),
            3 => ("USB connected", MINT),
            4 => ("USB unavailable", YELLOW),
            _ => ("Card unavailable", YELLOW),
        };
        self.dot(660, 77, 8, color);
        self.text(681, 85, 1, color, status.as_bytes());
        self.text(1003, 85, 0, PALE, b"Battery");
        match s.charge {
            1..=101 => self.label(
                1112,
                87,
                2,
                if s.charge <= 16 { YELLOW } else { WHITE },
                format_args!("{}%", s.charge - 1),
            ),
            _ => self.text(1112, 87, 2, PALE, b"--"),
        }
        self.storage(s);
        self.controllers(s);
        self.text(87, 544, 2, WHITE, b"File exchange");
        let ready = matches!(s.phase, 2 | 3);
        let (tag, detail, tint) = if !ready {
            (
                "Off",
                "Available when the microSD scan and USB setup finish.",
                PALE,
            )
        } else if s.exchange != 0 {
            (
                "On",
                "The connected computer can read and add files in /Orbit. Existing files stay protected.",
                MINT,
            )
        } else {
            (
                "Off",
                "Allow a trusted computer to read and add files in /Orbit on the microSD.",
                PALE,
            )
        };
        self.dot(311, 534, 7, tint);
        self.text(332, 543, 1, tint, tag.as_bytes());
        self.text(87, 581, 0, PALE, detail.as_bytes());
        match s.notice {
            1 => self.text(56, 662, 1, MINT, b"Screen saved in /switch"),
            2 => self.text(
                56,
                662,
                1,
                YELLOW,
                b"Could not save screen. Check /switch or available space.",
            ),
            3 => self.text(
                56,
                662,
                1,
                YELLOW,
                b"Could not open /Orbit. Check the microSD.",
            ),
            4 => self.text(
                56,
                662,
                1,
                YELLOW,
                b"Connect a USB data cable before enabling exchange.",
            ),
            5 => self.text(56, 662, 1, PALE, b"USB disconnected. File exchange is off."),
            6 => self.text(
                56,
                662,
                1,
                YELLOW,
                b"Could not load preview. Reopen Orbit and try again.",
            ),
            _ if ready => {
                self.shortcut(
                    77,
                    b'X',
                    if s.exchange != 0 {
                        b"Disable exchange"
                    } else {
                        b"Enable exchange"
                    },
                );
                self.shortcut(382, b'Y', b"Save screen");
                self.shortcut(646, b'A', b"Themes");
            }
            _ if s.phase >= 4 => self.shortcut(77, b'A', b"Themes"),
            _ => self.text(56, 662, 1, PALE, b"Offline companion"),
        }
        self.shortcut(964, b'+', b"Exit to homebrew");
    }
}

#[cfg(target_os = "none")]
#[panic_handler]
fn panic(_: &core::panic::PanicInfo) -> ! {
    loop {
        core::hint::spin_loop()
    }
}

#[cfg(target_os = "none")]
#[unsafe(no_mangle)]
unsafe extern "C" fn orbit_draw(
    pixels: *mut u8,
    stride: u32,
    state: *const Dashboard,
    save: bool,
) -> bool {
    let stride = stride as usize;
    if pixels.is_null() || state.is_null() || !(W * 4..=8192).contains(&stride) {
        return false;
    }
    // SAFETY: dashboard.h passes a valid Dashboard and the linear framebuffer
    // for exactly this call. The frame is presented only after the call returns.
    let bytes = unsafe { core::slice::from_raw_parts_mut(pixels, H * stride) };
    Surface::new(bytes, stride).dashboard(unsafe { *state });
    !save || crate::capture::capture(bytes, stride)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn dashboard_states_preserve_row_padding() {
        let pitch = W * 4 + 32;
        let mut pixels = vec![0x77; pitch * H];
        for phase in 0..=5 {
            let state = Dashboard {
                capacity: if phase == 5 { 0 } else { 1_000_000_000_000 },
                free: 55_678_123_456,
                files: 13_000,
                folders: 230,
                skipped: 1,
                phase,
                charge: 101,
                colors: [0xff00ccff; 4],
                exchange: 1,
                ..Default::default()
            };
            Surface::new(&mut pixels, pitch).dashboard(state);
            assert!(
                pixels
                    .chunks_exact(pitch)
                    .all(|row| row[W * 4..].iter().all(|&v| v == 0x77))
            );
        }
    }
}
