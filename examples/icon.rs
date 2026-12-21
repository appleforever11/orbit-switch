//! Draw the independent Orbit app icon, including its own alpha mask.
use glam::{Vec2, Vec3, vec2, vec3};
fn smooth(x: f32) -> f32 {
    let t = x.clamp(0., 1.);
    t * t * (3. - 2. * t)
}
fn rr(p: Vec2, b: Vec2, r: f32) -> f32 {
    let q = p.abs() - b + Vec2::splat(r);
    q.max(Vec2::ZERO).length() + q.max_element().min(0.) - r
}
fn pixel(p: Vec2) -> [u8; 4] {
    let border = rr(p, Vec2::splat(416.), 190.);
    let alpha = smooth(0.65 - border);
    let mut col = vec3(16., 20., 30.) + vec3(28., 31., 44.) * smooth(-p.y / 478. + 0.3);
    col += vec3(1., 1., 1.) * (0.72 - p.y / 970.) * smooth(border + 5.) * 85.;
    let tilt = vec2(0.889 * p.x - 0.458 * p.y, 0.458 * p.x + 0.889 * p.y);
    let ring = (tilt / vec2(350., 143.)).length();
    let orbit = 1. - smooth((ring - 1.).abs() * 140. - 8.);
    let cyan = vec3(29., 213., 255.);
    let red = vec3(255., 93., 65.);
    let rail = cyan.lerp(red, smooth(p.x / 540. + 0.5));
    col += rail * 0.24 * (-((ring - 1.) * 4.).powi(2)).exp();
    if tilt.y < 0. {
        col = col.lerp(rail, orbit);
    }
    let radius = p.length();
    let d = (radius - 195.).abs() - 43.;
    col = col.lerp(vec3(5., 7., 18.), smooth((28. - d) / 43.));
    let glint = (0.72 - p.y / 520.).clamp(0.1, 1.);
    let band = rail.lerp(Vec3::splat(255.), 0.09 + 0.54 * glint);
    col = col.lerp(
        band * (0.95 + 0.11 * glint - (d / 44. + 0.65).abs() * 0.12),
        smooth(1. - d),
    );
    let g = rr(p, vec2(64., 18.), 12.).min(rr(p, vec2(18., 64.), 12.));
    col = col.lerp(Vec3::splat(251.), smooth(0.75 - g));
    if tilt.y >= 0. {
        col = col.lerp(rail.lerp(Vec3::splat(255.), 0.26), orbit);
    }
    col = col.lerp(cyan, smooth(36. - (tilt - vec2(-300., 74.)).length()));
    let [r, g, b] = col.to_array().map(|c| c.clamp(0., 255.) as u8);
    [r, g, b, (alpha * 255.) as u8]
}
fn main() -> image::ImageResult<()> {
    let icon = image::RgbaImage::from_fn(1024, 1024, |x, y| {
        image::Rgba(pixel(vec2(x as f32 - 511.5, y as f32 - 511.5)))
    });
    icon.save("assets/Orbit.png")
}
