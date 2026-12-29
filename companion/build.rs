//! Bake the Twilight studio and a compact Inter glyph atlas on the build host.
//! The console needs no font engine, floating point compositing or asset files.
use ab_glyph::{Font, FontRef, ScaleFont, point};
use image::{Rgba, RgbaImage};
use std::{env, fs, path::PathBuf};

#[cfg(feature = "unified")]
mod build_themes;
#[cfg(feature = "unified")]
#[path = "../src/icons.rs"]
mod icons;
#[cfg(feature = "unified")]
#[path = "../src/themes/palettes.rs"]
mod palettes;
fn atlas(dir: &std::path::Path) {
    let mut data = Vec::new();
    let mut index = Vec::new();
    for (face, size) in [
        ("Regular", 23.),
        ("SemiBold", 23.),
        ("SemiBold", 29.),
        ("Bold", 41.),
        ("SemiBold", 19.),
    ] {
        let bytes = fs::read(format!("../assets/Inter-{face}.ttf")).unwrap();
        let font = FontRef::try_from_slice(&bytes).unwrap();
        let scaled = font.as_scaled(size * 1.18);
        for c in b' '..=b'~' {
            let id = scaled.glyph_id(c as char);
            let advance = scaled.h_advance(id).round() as u8;
            let glyph = id.with_scale_and_position(scaled.scale(), point(0., 0.));
            let start = data.len();
            if let Some(outline) = font.outline_glyph(glyph) {
                let b = outline.px_bounds();
                let (w, h) = (b.width() as usize, b.height() as usize);
                data.resize(start + w * h, 0);
                outline.draw(|x, y, a| {
                    data[start + y as usize * w + x as usize] = (a * 255.).round() as u8
                });
                index.push((start, w, h, b.min.x as i32, b.min.y as i32, advance));
            } else {
                index.push((start, 0, 0, 0, 0, advance));
            }
        }
    }
    fs::write(dir.join("glyphs.bin"), data).unwrap();
    fs::write(dir.join("index.rs"), format!("&{index:?}")).unwrap();
}
type Color = [f32; 3];
fn mix(a: Color, b: Color, t: f32) -> Color {
    let k = t.clamp(0., 1.);
    std::array::from_fn(|i| a[i] + (b[i] - a[i]) * k)
}
fn dist(x: f32, y: f32, w: f32, h: f32, r: f32) -> f32 {
    let (u, v) = (x.abs() - w + r, y.abs() - h + r);
    u.max(0.).hypot(v.max(0.)) + u.max(v).min(0.) - r
}
fn glow(x: f32, y: f32) -> f32 {
    (-x * x - y * y).exp()
}
fn studio(x: f32, y: f32) -> Color {
    let mut c = [10., 14., 30.];
    c = mix(
        c,
        [48., 75., 154.],
        glow((x - 350.) / 510., (y - 340.) / 300.),
    );
    c = mix(
        c,
        [102., 48., 117.],
        glow((x - 1090.) / 480., (y - 330.) / 300.),
    );
    // Lines of light reflecting off the far side of the glass.
    for i in 0..3 {
        let offset = i as f32;
        let d = y - (283. + (x * 0.005 + offset * 0.7).sin() * 79. + offset * 25.);
        let light = mix([34., 206., 255.], [254., 91., 162.], x / 1170.);
        c = mix(
            c,
            light,
            (0.24 * glow(0., d / 45.) + 0.5 * glow(0., d / 2.5)) / (offset + 1.),
        );
    }
    let at = x - if x < 640. { 334. } else { 946. };
    let d = dist(at, y - 425., 278., 147., 34.);
    {
        c = mix(c, [7., 8., 20.], 0.4 * glow(0., (d - 6.) / 19.));
        let tint = if x < 640. {
            [39., 61., 99.]
        } else {
            [79., 47., 83.]
        };
        let glass = mix([19., 24., 43.], tint, (570. - y) / 285.);
        c = mix(c, glass, 0.94 * (0.5 - d).clamp(0., 1.));
        c = mix(
            c,
            [200., 216., 255.],
            (1. - (d + 0.6).abs()).max(0.) * (0.13 + 0.32 * ((570. - y) / 294.)),
        );
    }
    c
}
// The stick rings are illustration accents. The live HID colors have their own swatches.
fn grip(x: f32, y: f32, right: bool, mut c: Color) -> Color {
    let x = if right { -x } else { x };
    let d = dist(x, y, 33., 111., if x < 0. { 33. } else { 4. });
    c = mix(c, [1., 3., 11.], 0.55 * glow(0., (d - 4.) / 11.));
    if d > 1. {
        return c;
    }
    let mut body = mix([41., 43., 54.], [81., 84., 98.], (105. - y) / 210.);
    body = mix(body, [8., 10., 18.], 0.68 * glow(0., (d + 0.8) / 4.5));
    body = mix(
        body,
        [207., 227., 255.],
        (0.32 - y * 0.0016) * glow(0., (d + 2.5) / 1.1),
    );
    let (sy, ky) = if right { (4., -55.) } else { (-55., 4.) };
    let r = x.hypot(y - sy);
    body = mix(body, [3., 4., 8.], glow(x / 22., (y - sy - 4.) / 23.));
    body = mix(
        body,
        if right {
            [255., 101., 67.]
        } else {
            [43., 218., 254.]
        },
        18.7 - r,
    );
    let sr = (x + 1.2).hypot(y - sy + 2.);
    let cap = mix(
        [14., 15., 22.],
        [72., 74., 81.],
        glow((x + 3.) / 11., (y - sy + 8.) / 11.) + 0.37 * glow(0., (sr - 13.) / 1.4),
    );
    body = mix(body, cap, 16.9 - sr);
    for (dx, dy) in [(0., -16.), (-16., 0.), (16., 0.), (0., 16.)] {
        let (u, v) = (x - dx, y - ky - dy);
        let button = mix([8., 10., 16.], [87., 89., 98.], glow(u / 6., (v + 3.) / 6.));
        body = mix(body, button, 9. - u.hypot(v));
        if right && u.abs() < 4. && v.abs() < 5. {
            let glyph = if dy < 0. {
                [17, 10, 4, 10, 17]
            } else if dy > 0. {
                [30, 17, 30, 17, 30]
            } else if dx < 0. {
                [14, 17, 31, 17, 17]
            } else {
                [17, 10, 4, 4, 4]
            };
            let row = ((v + 5.) * 0.5) as usize;
            let col = ((4. - u) * 0.625) as usize;
            if (glyph[row] >> (4 - col)) & 1 != 0 {
                body = mix(body, [223., 229., 239.], 0.88);
            }
        }
        if !right
            && (u * dx + v * dy) / 16. > -3.
            && (u * dy - v * dx).abs() / 16. < (3.5 - (u * dx + v * dy) / 16.) * 0.6
        {
            body = [10., 11., 16.];
        }
    }
    let sign = (x - 19.).abs() < 6. && (y + 89.).abs() < 1.8
        || right && (x - 19.).abs() < 1.8 && (y + 89.).abs() < 6.;
    if sign {
        body = [16., 18., 23.];
    }
    let secondary = dist(x - 14., y - 44., 7., 7., if right { 7. } else { 1. });
    body = mix(body, [21., 22., 31.], 1. - secondary.abs());
    if right {
        body = mix(
            body,
            [20., 22., 30.],
            1. - dist(x - 14., y - 67., 6., 6., 1.).abs(),
        );
    }
    mix(c, body, 0.5 - d)
}
// The foreground companion has three related surfaces on a continuous
// background. Composite the static parts here so idle USB polling is cheap.
fn dashboard(x: f32, y: f32) -> Color {
    let mut c = [10., 17., 32.];
    c = mix(
        c,
        [30., 88., 109.],
        glow((x - 160.) / 690., (y + 40.) / 430.),
    );
    c = mix(
        c,
        [71., 48., 114.],
        glow((x - 1230.) / 570., (y - 340.) / 390.),
    );
    let band = y - 375. + 160. * (x / 355.).sin();
    c = mix(c, [76., 170., 231.], 0.36 * glow(0., band / 118.));
    let panel = if y < 484. {
        dist((x - 640.).abs() - 298., y - 310., 286., 163., 28.)
    } else {
        dist(x - 640., y - 551., 584., 56., 28.)
    };
    let fill = mix([14., 23., 42.], c, (0.40 - 0.00045 * y).max(0.1));
    c = mix(c, fill, 0.5 - panel);
    c = mix(
        c,
        [211., 238., 255.],
        0.17 * (1. - (panel + 0.5).abs()).max(0.),
    );
    if (231.0..405.0).contains(&y) {
        for (cx, right) in [(809., false), (1068., true)] {
            if (x - cx).abs() < 38. {
                c = grip((x - cx) * 1.52, (y - 316.) * 1.52, right, c);
            }
        }
    }
    c
}
fn main() {
    println!("cargo:rerun-if-changed=build.rs");
    println!("cargo:rerun-if-changed=../assets");
    let out = PathBuf::from(env::var_os("OUT_DIR").unwrap());
    if env::var_os("CARGO_FEATURE_ONLINE").is_some() {
        use base64::Engine;
        println!("cargo:rerun-if-changed=../packaging/macos/sparkle.pub");
        let key = fs::read_to_string("../packaging/macos/sparkle.pub").unwrap();
        let decoded = base64::engine::general_purpose::STANDARD
            .decode(key.trim())
            .unwrap();
        assert_eq!(decoded.len(), 32);
        fs::write(out.join("release.key"), decoded).unwrap();
        let version: Vec<u8> = env!("CARGO_PKG_VERSION")
            .split('.')
            .map(|v| v.parse().unwrap())
            .collect();
        fs::write(out.join("version.rs"), format!("{version:?}")).unwrap();
    }
    #[cfg(feature = "unified")]
    {
        for file in [
            "build_themes.rs",
            "../src/themes/palettes.rs",
            "../src/themes/draw.rs",
            "../src/icons.rs",
        ] {
            println!("cargo:rerun-if-changed={file}");
        }
        build_themes::build(&out);
    }
    atlas(&out);
    let mut img = RgbaImage::from_fn(1280, 720, |x, y| {
        let unified = cfg!(feature = "unified");
        let mut color = if unified {
            dashboard(x as f32, y as f32)
        } else {
            studio(x as f32, y as f32)
        };
        if !unified && (292..560).contains(&y) {
            for center in [143, 755] {
                if x.abs_diff(center) < 64 {
                    color = grip(
                        x as f32 - center as f32,
                        y as f32 - 425.,
                        center > 500,
                        color,
                    );
                }
            }
        }
        let noise = ((x.wrapping_mul(73856093) ^ y.wrapping_mul(19349663)) % 101) as f32 / 100.;
        let [r, g, b] = color.map(|v| (v + noise) as u8);
        Rgba([r, g, b, 255])
    });
    let icon = image::open("../assets/Orbit-192.png")
        .unwrap()
        .resize_exact(84, 84, image::imageops::FilterType::Lanczos3)
        .into_rgba8();
    image::imageops::overlay(&mut img, &icon, 54, 36);
    fs::write(out.join("studio.rgba"), img.as_raw()).unwrap();
}
