use super::{Color, HEIGHT, Palette, WIDTH};
use ab_glyph::{Font, FontRef, ScaleFont, point};
use image::{Rgba, RgbaImage};

const WHITE: Color = [251, 250, 255];
const INK: Color = [10, 11, 26];

fn mix(a: Color, b: Color, t: f32) -> Color {
    let t = t.clamp(0., 1.);
    std::array::from_fn(|i| (a[i] as f32 * (1. - t) + b[i] as f32 * t).round() as u8)
}

fn noise(x: u32, y: u32) -> u32 {
    let mut n = x.wrapping_mul(3432918353) ^ y.wrapping_mul(2246822519);
    n = (n ^ (n >> 16)).wrapping_mul(3266489917);
    n ^ (n >> 16)
}

fn sky(p: Palette, x: f32, y: f32, n: u32) -> Color {
    let a = (x - 0.77) * 1.778;
    let b = y - 0.36;
    let d = (a * a + b * b).sqrt();
    let mut c = mix(p.dark, p.glow, 0.73 / (1. + d * d * 5.) + 0.22 * y);
    c = mix(c, p.accent, 0.31 / (1. + d * d * 31.));
    if n % 2003 < 4 && y < 0.56 {
        c = mix(c, WHITE, (n % 19) as f32 * 0.03 + 0.15);
    }
    // Backlit crescent and cloud bands.
    if d < 0.176 {
        let sun = mix(p.accent, WHITE, 0.38 - 1.9 * b);
        let shadow = mix(p.glow, p.dark, 0.5 + b);
        c = mix(
            c,
            mix(
                sun,
                shadow,
                ((a - 0.024).hypot(b - 0.014) * -26. + 4.8).clamp(0., 1.),
            ),
            (0.176 - d) * 500.,
        );
    }
    let h = 0.52 + 0.13 * (x * 4.83).sin();
    c = mix(c, p.accent, 0.86 / (1. + (y - h).powi(2) * 98.));
    for i in 0..5 {
        let k = i as f32;
        let edge = 0.49
            + 0.079 * k
            + 0.077 * (x * 5.4 + 1.13 * k).sin()
            + 0.035 * (x * 12.1 - k * 1.8).cos();
        if y >= edge {
            let shade = mix(p.glow, p.dark, 0.29 + 0.14 * k + (y - edge) * 1.75);
            c = mix(shade, p.accent, 0.21 / (1. + (y - edge) * 43.));
        }
    }
    c.map(|v| (v as i32 + (n % 5) as i32 - 2).clamp(0, 255) as u8)
}

pub fn background(p: Palette, photo: Option<&RgbaImage>, shade: u8) -> RgbaImage {
    assert!(photo.is_none_or(|im| im.dimensions() == (WIDTH, HEIGHT)));
    RgbaImage::from_fn(WIDTH, HEIGHT, |x, y| {
        let (u, v) = (x as f32 / WIDTH as f32, y as f32 / HEIGHT as f32);
        let c = if let Some(photo) = photo {
            let [r, g, b, a] = photo[(x, y)].0;
            mix(p.dark, [r, g, b], a as f32 / 255.)
        } else {
            sky(p, u, v, noise(x, y))
        };
        let dim = shade as f32 / 100.;
        let edge = ((v - 0.47) * 2.).abs();
        let [r, g, b] = mix(
            c,
            INK,
            dim + (1. - dim) * (0.37 * edge * edge + 0.12 * (1. - u)),
        );
        Rgba([r, g, b, 255])
    })
}

fn put(img: &mut RgbaImage, x: i32, y: i32, c: Color, a: f32) {
    if let Some(dst) = img.get_pixel_mut_checked(x as u32, y as u32) {
        let [r, g, b, _] = dst.0;
        let [r, g, b] = mix([r, g, b], c, a);
        *dst = Rgba([r, g, b, 255]);
    }
}

fn rounded(img: &mut RgbaImage, [x, y, w, h]: [i32; 4], radius: i32, c: Color, alpha: f32) {
    for j in 0..h {
        for i in 0..w {
            let dx = (radius * 2 + 1 - w + (2 * i + 1 - w).abs()).max(0) as f32 * 0.5;
            let dy = (radius * 2 + 1 - h + (2 * j + 1 - h).abs()).max(0) as f32 * 0.5;
            put(
                img,
                x + i,
                y + j,
                c,
                alpha * (radius as f32 + 1. - (dx * dx + dy * dy).sqrt()).clamp(0., 1.),
            );
        }
    }
}

fn label(img: &mut RgbaImage, origin: [i32; 2], size: f32, txt: &str, c: Color, centered: bool) {
    let icon = txt.starts_with(|ch| ch >= '\u{e000}');
    let bytes: &[u8] = if icon {
        include_bytes!("../../assets/lucide.ttf")
    } else {
        include_bytes!("../../assets/Inter-SemiBold.ttf")
    };
    let f = FontRef::try_from_slice(bytes).expect("bundled typeface");
    let font = f.as_scaled(size);
    let mut x = origin[0] as f32;
    if centered {
        x -= txt
            .chars()
            .map(|ch| font.h_advance(font.glyph_id(ch)))
            .sum::<f32>()
            * 0.5;
    }
    let y = origin[1] as f32 + (font.ascent() + font.descent()) * 0.5;
    for ch in txt.chars() {
        let id = font.glyph_id(ch);
        if let Some(g) = font.outline_glyph(id.with_scale_and_position(size, point(x, y))) {
            let p = g.px_bounds().min;
            g.draw(|i, j, a| put(img, p.x as i32 + i as i32, p.y as i32 + j as i32, c, a));
        }
        x += font.h_advance(id);
    }
}

// Deliberately original sample titles and artwork. The preview is a flat
// image in Orbit and never claims to represent an installed title list.
pub fn home(art: &RgbaImage, accent: Color) -> RgbaImage {
    use crate::icons::glyph;
    let mut out = art.clone();
    rounded(&mut out, [48, 36, 46, 46], 23, accent, 1.);
    label(&mut out, [71, 59], 28., glyph("orbit"), INK, true);
    label(&mut out, [110, 59], 25., "Orbit", WHITE, false);
    rounded(&mut out, [992, 39, 240, 40], 20, INK, 0.63);
    label(&mut out, [1112, 59], 19., "HOME   /   CONCEPT", WHITE, true);
    let tiles = [
        ("Drift", [71, 203, 211], [3, 47, 91], "orbit"),
        ("Beacon", [255, 132, 84], [122, 16, 56], "radio"),
        ("Summit", [175, 171, 255], [39, 27, 122], "boxes"),
        ("Nocturne", [76, 134, 239], [9, 18, 56], "joystick"),
        ("Bloom", [241, 134, 190], [118, 40, 151], "swatch-book"),
        ("Circuit", [144, 226, 156], [9, 76, 71], "gamepad-2"),
    ];
    label(&mut out, [55, 171], 30., "Drift", WHITE, false);
    for (index, (name, light, dark, icon)) in tiles.into_iter().enumerate() {
        let x = 54 + index as i32 * 210;
        let y = 207;
        let k = index as f32;
        rounded(&mut out, [x - 5, y - 5, 204, 204], 10, INK, 0.38);
        if index == 0 {
            rounded(&mut out, [x - 9, y - 9, 212, 212], 12, accent, 1.);
            rounded(&mut out, [x - 4, y - 4, 202, 202], 8, INK, 1.);
        }
        for j in 0..194 {
            for i in 0..194 {
                let u = i as f32 / 194.;
                let v = j as f32 / 194.;
                let d = (u - 0.5).hypot(v - 0.39);
                let mut c = mix(dark, light, 0.93 - v * 0.75 + 0.13 * (u * 4. + k).cos());
                if d < 0.29 {
                    c = mix(light, WHITE, 0.29 - v * 0.22);
                }
                if d > 0.32 && d < 0.327 {
                    c = mix(c, WHITE, 0.48);
                }
                for n in 0..4 {
                    let t = n as f32;
                    let line = 0.54 + 0.09 * t + 0.09 * (u * (4.5 + k) + t * 1.31 + k).sin();
                    if v >= line {
                        c = mix(light, dark, 0.36 + t * 0.17 + (v - line) * 0.94);
                    }
                }
                put(&mut out, x + i, y + j, c, 1.);
            }
        }
        label(&mut out, [x + 97, y + 73], 68., glyph(icon), dark, true);
        label(&mut out, [x + 97, y + 160], 27., name, WHITE, true);
    }
    for (i, key) in [
        "radio",
        "images",
        "gamepad-2",
        "layout-grid",
        "palette",
        "power",
    ]
    .iter()
    .enumerate()
    {
        let x = 640 - 245 + i as i32 * 98;
        rounded(&mut out, [x - 35, 482, 70, 70], 35, WHITE, 0.14);
        rounded(&mut out, [x - 34, 483, 68, 68], 34, INK, 0.55);
        label(
            &mut out,
            [x, 517],
            32.,
            glyph(key),
            if i == 0 { accent } else { WHITE },
            true,
        );
    }
    rounded(&mut out, [49, 613, 1182, 1], 0, WHITE, 0.34);
    label(&mut out, [53, 663], 22., "Orbit Themes", WHITE, false);
    label(
        &mut out,
        [207, 663],
        21.,
        "/    Preview only",
        mix(WHITE, accent, 0.4),
        false,
    );
    label(
        &mut out,
        [680, 663],
        21.,
        "L / R    Theme       Y    System info       B    Back       +    Exit",
        WHITE,
        false,
    );
    out
}
