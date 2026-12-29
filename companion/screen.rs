//! Framebuffer coordinates and colors are RGBA8, like the native display.
#[cfg(feature = "unified")]
#[path = "dashboard.rs"]
pub mod dashboard;
#[cfg(feature = "unified")]
#[path = "theme.rs"]
pub mod theme;
pub const W: usize = 1280;
pub const H: usize = 720;
const BACKGROUND: &[u8] = include_bytes!(concat!(env!("OUT_DIR"), "/studio.rgba"));
const GLYPHS: &[u8] = include_bytes!(concat!(env!("OUT_DIR"), "/glyphs.bin"));
type Glyph = (usize, usize, usize, i32, i32, u8);
const INDEX: &[Glyph] = include!(concat!(env!("OUT_DIR"), "/index.rs"));
const WHITE: u32 = 0xf7f8ff;
const PALE: u32 = 0xc1cce6;
const MINT: u32 = 0x6cf3c1;
const YELLOW: u32 = 0xffcd87;
#[derive(Clone, Copy, Default, PartialEq, Eq)]
pub enum Connection {
    #[default]
    Waiting,
    Streaming,
    Unavailable,
}
#[derive(Clone, Copy, Default, PartialEq, Eq)]
pub struct State {
    #[cfg(feature = "online")]
    pub offered: Option<[u8; 3]>,
    pub usb: Connection,
    pub battery: Option<u8>,
    pub colors: Option<[u32; 4]>,
    pub banner: Option<(&'static str, &'static str)>,
    pub footer: Option<&'static str>,
}
pub struct Surface<'a> {
    bytes: &'a mut [u8],
    stride: usize,
}
impl<'a> Surface<'a> {
    pub fn new(bytes: &'a mut [u8], stride: usize) -> Self {
        assert!(stride >= W * 4 && bytes.len() >= H * stride);
        Self { bytes, stride }
    }
    fn pixel(&mut self, x: i32, y: i32, color: u32, a: u8) {
        if x < 0 || y < 0 || x >= W as i32 || y >= H as i32 || a == 0 {
            return;
        }
        let pos = y as usize * self.stride + x as usize * 4;
        let [_, r, g, b] = color.to_be_bytes();
        for (dst, src) in self.bytes[pos..pos + 3].iter_mut().zip([r, g, b]) {
            *dst = ((src as u16 * a as u16 + *dst as u16 * (255 - a) as u16 + 127) / 255) as u8;
        }
    }
    fn dot(&mut self, x: i32, y: i32, r: i32, color: u32) {
        for i in -r..=r {
            for j in -r..=r {
                let alpha = ((r * r + r - i * i - j * j) * 255 / (2 * r)).clamp(0, 255) as u8;
                self.pixel(x + i, y + j, color, alpha);
            }
        }
    }
    fn text(&mut self, mut x: i32, y: i32, face: usize, color: u32, s: &[u8]) {
        for c in s.iter().copied().filter(|c| (32..127).contains(c)) {
            let (offset, w, h, dx, dy, advance) = INDEX[face * 95 + (c - 32) as usize];
            for row in 0..h {
                for col in 0..w {
                    self.pixel(
                        x + dx + col as i32,
                        y + dy + row as i32,
                        color,
                        GLYPHS[offset + w * row + col],
                    );
                }
            }
            x += advance as i32;
        }
    }
    fn shortcut(&mut self, x: i32, key: u8, label: &[u8]) {
        self.dot(x, 654, 20, 0x49516a);
        self.dot(x, 654, 18, 0x20273e);
        self.text(x - 7, 661, 4, WHITE, &[key]);
        self.text(x + 34, 662, 1, WHITE, label);
    }
    fn swatch(&mut self, x: i32, y: i32, label: &[u8], value: Option<u32>) {
        self.text(x, y, 0, PALE, label);
        if let Some(v) = value {
            let [r, g, b, _] = v.to_le_bytes();
            self.dot(x + 153, y - 8, 14, 0x98a1b7);
            self.dot(x + 153, y - 8, 12, u32::from_be_bytes([0, r, g, b]));
            let mut hex = *b"#000000";
            let alphabet = b"0123456789ABCDEF";
            for (dst, src) in hex[1..].as_chunks_mut::<2>().0.iter_mut().zip([r, g, b]) {
                dst[0] = alphabet[usize::from(src >> 4)];
                dst[1] = alphabet[usize::from(src & 15)];
            }
            self.text(x + 181, y, 1, WHITE, &hex);
        } else {
            self.text(x + 140, y, 0, PALE, b"Unavailable");
        }
    }
    pub fn render(&mut self, state: State) {
        for (to, from) in self
            .bytes
            .chunks_exact_mut(self.stride)
            .zip(BACKGROUND.as_chunks::<{ W * 4 }>().0)
        {
            to[..W * 4].copy_from_slice(from);
        }
        self.text(160, 78, 3, WHITE, b"Orbit Link");
        let model = if crate::MODEL == 2 {
            &b"Nintendo Switch 2"[..]
        } else {
            b"Nintendo Switch"
        };
        self.text(161, 110, 4, PALE, model);
        self.text(
            354,
            110,
            4,
            PALE,
            concat!("v", env!("CARGO_PKG_VERSION")).as_bytes(),
        );
        if cfg!(feature = "preview") {
            self.text(435, 110, 4, 0xa6cbff, b"Offline preview");
        }
        self.text(999, 83, 0, PALE, b"Battery");
        if let Some(charge) = state.battery {
            let mut label = *b"000%";
            label[0] += charge / 100;
            label[1] += charge / 10 % 10;
            label[2] += charge % 10;
            let start = usize::from(charge < 100) + usize::from(charge < 10);
            self.text(
                1114,
                85,
                2,
                if charge > 15 { MINT } else { YELLOW },
                &label[start..],
            );
        } else {
            self.text(1114, 85, 2, WHITE, b"--");
        }
        let (title, body, color) = if let Some((heading, detail)) = state.banner {
            (heading, detail, 0xa2ccff)
        } else {
            match state.usb {
                Connection::Streaming => (
                    "Sending over USB",
                    "Open Colors in Orbit to see the readings. Press + to return to file transfer.",
                    MINT,
                ),
                Connection::Waiting => (
                    "Waiting for Orbit",
                    "Open Orbit on your computer and connect a USB data cable. No internet needed.",
                    YELLOW,
                ),
                Connection::Unavailable => (
                    "USB unavailable",
                    "Close other USB tools, reconnect the cable and reopen Orbit Link.",
                    YELLOW,
                ),
            }
        };
        self.dot(68, 187, 10, color);
        self.text(94, 198, 2, WHITE, title.as_bytes());
        #[cfg(feature = "online")]
        if let Some(version) = state.offered {
            let mut label = [0u8; 12];
            let mut end = 0;
            for val in version {
                label[end] = if end == 0 { b'v' } else { b'.' };
                end += 1;
                if val >= 100 {
                    label[end] = b'0' + val / 100;
                    end += 1;
                }
                if val >= 10 {
                    label[end] = b'0' + val / 10 % 10;
                    end += 1;
                }
                label[end] = b'0' + val % 10;
                end += 1;
            }
            self.text(378, 198, 2, MINT, &label[..end]);
        }
        self.text(56, 239, 0, WHITE, body.as_bytes());
        for (i, side) in [b"Left Joy-Con".as_slice(), b"Right Joy-Con"]
            .iter()
            .enumerate()
        {
            let x = 222 + 612 * i as i32;
            self.text(x, 360, 2, WHITE, side);
            let connected = state.colors.is_some();
            self.text(
                x,
                397,
                4,
                if connected { MINT } else { YELLOW },
                if connected {
                    b"Attached"
                } else {
                    b"Attach both Joy-Con"
                },
            );
            self.swatch(x, 466, b"Shell", state.colors.map(|v| v[2 * i]));
            self.swatch(x, 517, b"Buttons", state.colors.map(|v| v[2 * i + 1]));
        }
        for x in 56..1224 {
            self.pixel(x, 607, WHITE, 50);
        }
        if let Some(message) = state.footer {
            self.text(56, 662, 1, WHITE, message.as_bytes());
        } else {
            self.shortcut(77, b'Y', b"Save screen");
            if cfg!(feature = "online") {
                self.shortcut(342, b'X', b"Check for updates");
            } else {
                self.text(330, 662, 0, PALE, b"Offline build");
            }
        }
        self.shortcut(964, b'+', b"Exit to homebrew");
    }
}

/// Write a standard top-down 24-bit BMP. No filesystem or console overlays
/// are sampled. Only this app's rendered surface is included.
pub fn bmp(bytes: &[u8], stride: usize, mut write: impl FnMut(&[u8]) -> bool) -> bool {
    let mut header = [0u8; 54];
    header[..2].copy_from_slice(b"BM");
    for (pos, v) in [
        (2, (54 + W * H * 3) as i32),
        (10, 54),
        (14, 40),
        (18, W as i32),
        (22, -(H as i32)),
        (34, (W * H * 3) as i32),
    ] {
        header[pos..pos + 4].copy_from_slice(&v.to_le_bytes());
    }
    header[26] = 1;
    header[28] = 24;
    if !write(&header) {
        return false;
    }
    let mut line = [0u8; W * 3];
    for row in bytes.chunks_exact(stride).take(H) {
        for (pixel, src) in line
            .as_chunks_mut::<3>()
            .0
            .iter_mut()
            .zip(row[..W * 4].as_chunks::<4>().0)
        {
            pixel.copy_from_slice(&[src[2], src[1], src[0]]);
        }
        if !write(&line) {
            return false;
        }
    }
    true
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn capture_respects_padding_and_preserves_rgb() {
        let pitch = W * 4 + 64;
        let mut pixels = vec![0xee; H * pitch];
        let state = State {
            usb: Connection::Streaming,
            battery: Some(100),
            colors: Some([0xff563412; 4]),
            ..Default::default()
        };
        Surface::new(&mut pixels, pitch).render(state);
        assert!(
            pixels
                .chunks_exact(pitch)
                .all(|row| row[W * 4..].iter().all(|v| *v == 0xee))
        );
        let mut file = vec![];
        assert!(bmp(&pixels, pitch, |b| {
            file.extend_from_slice(b);
            true
        }));
        assert_eq!(file.len(), 54 + 3 * W * H);
        let start = 54 + (458 * W + 375) * 3;
        assert_eq!(&file[start..start + 3], &[0x56, 0x34, 0x12]);
        assert!(!bmp(&pixels, pitch, |_| false));
    }
}
