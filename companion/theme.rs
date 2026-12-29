//! Orbit Themes is a preview inside the foreground companion. Its system
//! details use the same font atlas and framebuffer as the dashboard.
use super::*;
use miniz_oxide::inflate::decompress_slice_iter_to_slice;

const BANDS: usize = 12;
const BAND: usize = W * H * 3 / BANDS;
const ART: [&[u8]; BANDS * 3] = include!(concat!(env!("OUT_DIR"), "/themes.rs"));
const NAMES: [&str; 4] = ["Afterglow", "Tide", "Solstice", "Your preview"];

#[repr(C)]
#[derive(Clone, Copy, Default)]
pub struct ThemeView {
    pub palette: u32,
    pub details: u32,
    pub firmware: u32,
    pub appearance: u32,
    pub context: u32,
    pub exchange: u32,
}
const _: () = assert!(size_of::<ThemeView>() == 24);

pub fn unpack(palette: usize, index: usize, out: &mut [u8]) -> bool {
    if index >= BANDS || palette >= 3 || out.len() != BAND {
        return false;
    }
    let source = ART[palette * BANDS + index];
    decompress_slice_iter_to_slice(out, core::iter::once(source), true, false) == Ok(BAND)
}

impl Surface<'_> {
    pub fn theme(&mut self, bgr: &[u8], state: ThemeView) -> bool {
        let Some(name) = NAMES.get(state.palette as usize) else {
            return false;
        };
        if bgr.len() != W * H * 3 {
            return false;
        }
        let detail = state.details != 0;
        for (dst, src) in self
            .bytes
            .chunks_exact_mut(self.stride)
            .zip(bgr.as_chunks::<{ 3 * W }>().0.iter().rev())
        {
            for (dst, src) in dst[..4 * W]
                .as_chunks_mut::<4>()
                .0
                .iter_mut()
                .zip(src.as_chunks::<3>().0)
            {
                let &[b, g, r] = src;
                *dst = if detail {
                    [12 + r / 12, 14 + g / 12, 23 + b / 12, 255]
                } else {
                    [r, g, b, 255]
                };
            }
        }
        if state.exchange != 0 {
            self.bar(464, 33, 352, 49, 0x102538);
            self.text(488, 65, 4, MINT, b"Exchange on    /    X  Turn off");
        }
        if !detail {
            return true;
        }
        self.text(78, 83, 2, MINT, b"System info");
        self.text(
            78,
            162,
            0,
            PALE,
            if crate::MODEL == 2 {
                b"Switch 2 firmware"
            } else {
                b"Switch firmware"
            },
        );
        self.text(78, 219, 0, PALE, b"System appearance");
        self.text(78, 276, 0, PALE, b"Launch context");
        self.text(78, 333, 0, PALE, b"Orbit preview");
        let fw = state.firmware;
        if fw == u32::MAX {
            self.text(440, 162, 1, WHITE, b"Unavailable");
        } else {
            self.label(
                440,
                162,
                1,
                WHITE,
                format_args!("{}.{}.{}", fw >> 16, (fw >> 8) & 255, fw & 255),
            );
        }
        let mode: &[u8] = match state.appearance {
            1 => b"Light",
            2 => b"Dark",
            _ => b"Unavailable",
        };
        let context: &[u8] = match state.context {
            1 => b"Application",
            2 => b"Library applet",
            3 => b"System applet",
            4 => b"Overlay",
            _ => b"Other",
        };
        self.text(440, 219, 1, WHITE, mode);
        self.text(440, 276, 1, WHITE, context);
        self.text(440, 333, 1, WHITE, name.as_bytes());
        self.text(78, 423, 1, MINT, b"Read-only preview");
        self.text(
            78,
            478,
            0,
            WHITE,
            b"Press HOME to compare the actual menu. Return here to refresh the readings.",
        );
        self.text(
            78,
            523,
            0,
            WHITE,
            b"Orbit draws this preview in its own window. Your system theme stays unchanged.",
        );
        self.text(
            78,
            568,
            0,
            PALE,
            b"Unavailable means the console did not return a value.",
        );
        self.text(
            78,
            655,
            1,
            WHITE,
            b"Y or B    Back to preview            L / R    Theme            +    Exit",
        );
        true
    }
}

#[cfg(target_os = "none")]
#[unsafe(no_mangle)]
unsafe extern "C" fn orbit_theme_band(palette: u32, index: u32, out: *mut u8, len: u32) -> bool {
    if out.is_null() || len as usize != BAND {
        return false;
    }
    // SAFETY: themes.h points at one 60-row band in its BGR staging buffer.
    unpack(palette as usize, index as usize, unsafe {
        core::slice::from_raw_parts_mut(out, BAND)
    })
}

#[cfg(target_os = "none")]
#[unsafe(no_mangle)]
unsafe extern "C" fn orbit_draw_theme(
    pixels: *mut u8,
    stride: u32,
    bgr: *const u8,
    state: *const ThemeView,
) -> bool {
    let stride = stride as usize;
    if pixels.is_null() || state.is_null() || bgr.is_null() || !(4 * W..=8192).contains(&stride) {
        return false;
    }
    // SAFETY: the foreground thread owns the distinct, complete image buffer,
    // ThemeView and current linear display buffer for this call.
    unsafe {
        let dst = core::slice::from_raw_parts_mut(pixels, stride * H);
        let src = core::slice::from_raw_parts(bgr, W * H * 3);
        Surface::new(dst, stride).theme(src, *state)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn three_palettes_preserve_pixels_and_stride() {
        let stride = W * 4 + 64;
        let mut pixels = vec![0x66; H * stride];
        let mut bgr = vec![0; W * H * 3];
        let mut previous = vec![];
        for palette in 0..3 {
            for (i, band) in bgr.as_chunks_mut::<BAND>().0.iter_mut().enumerate() {
                assert!(unpack(palette, i, band));
            }
            assert!(bgr != previous);
            previous.clone_from(&bgr);
            let state = ThemeView {
                palette: palette as u32,
                ..Default::default()
            };
            assert!(Surface::new(&mut pixels, stride).theme(&bgr, state));
            for (row, source) in pixels
                .chunks_exact(stride)
                .zip(bgr.as_chunks::<{ W * 3 }>().0.iter().rev())
            {
                assert!(row[W * 4..].iter().all(|&c| c == 0x66));
                for (dst, &[b, g, r]) in row[..W * 4]
                    .as_chunks::<4>()
                    .0
                    .iter()
                    .zip(source.as_chunks::<3>().0)
                {
                    assert_eq!(*dst, [r, g, b, 255]);
                }
            }
        }
        assert!(!unpack(3, 0, &mut bgr[..BAND]));
        assert!(!unpack(0, BANDS, &mut bgr[..BAND]));
        let mut surface = Surface::new(&mut pixels, stride);
        let info = ThemeView {
            details: 1,
            palette: 3,
            exchange: 1,
            firmware: u32::MAX,
            ..Default::default()
        };
        assert!(!surface.theme(&bgr[1..], info));
        assert!(surface.theme(&bgr, info));
    }
}
