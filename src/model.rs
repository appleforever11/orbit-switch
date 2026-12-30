//! Dimensions in millimetres. +Z faces the player. All moving parts share the
//! same origin so that both the real and reflected passes can use one mesh.
mod joy_rail;
mod joy_two;
mod top_keys;
mod top_usb;
mod underside;
use bytemuck::{Pod, Zeroable};
use glam::{Quat, Vec2, Vec3, vec2, vec3};
use std::f32::consts::{FRAC_PI_2, PI, TAU};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum Generation {
    Switch,
    #[default]
    Two,
}
impl Generation {
    pub fn index(self) -> usize {
        usize::from(self == Self::Two)
    }
    pub fn title(self) -> &'static str {
        if self == Self::Two {
            "Nintendo Switch 2"
        } else {
            "Nintendo Switch"
        }
    }
    pub fn dimensions(self) -> (f32, f32) {
        if self == Self::Two {
            (272., 116.)
        } else {
            (239., 102.)
        }
    }
}

#[repr(C)]
#[derive(Debug, Clone, Copy, Pod, Zeroable)]
pub struct Vertex {
    pub pos: [f32; 3],
    normal: [f32; 3],
    material: f32,
    uv: [f32; 2],
    side: f32,
}
#[repr(u8)]
#[derive(Clone, Copy)]
enum Finish {
    Body,
    Glass,
    Display,
    Shell,
    Accent,
    Key,
    Rubber,
    Gap,
    Print,
    Metal,
    Grip = 11,
    Port,
    Rail,
    Button,
    Mark,
    Lower,
    Lid,
    ClosedCover,
    TopShell,
    Socket,
    Contact,
    Recess,
}
use Finish::*;
#[derive(Default)]
pub struct Mesh {
    pub vertices: Vec<Vertex>,
    pub indices: Vec<u32>,
    side: f32,
    basis: Quat,
    origin: Vec3,
}
// The Switch 2 top rolls into the rear face. The arc is tangent to
// the deck at z = -0.6 and reaches the back at z = -6.95.
const TOP_RADIUS: f32 = 6.35;
const DECK_CENTER: f32 = 0.6;

impl Mesh {
    fn vertex(&mut self, p: Vec3, n: Vec3, m: Finish, uv: Vec2) -> u32 {
        let i = self.vertices.len() as u32;
        self.vertices.push(Vertex {
            pos: (self.origin + self.basis * p).into(),
            normal: (self.basis * n).into(),
            material: m as u8 as f32,
            uv: uv.into(),
            side: self.side,
        });
        i
    }
    fn join(&mut self, a: u32, b: u32, count: u32) {
        for i in 0..count {
            let j = (i + 1) % count;
            // The material is flat-shaded. Start both triangles on the
            // same ring to keep transitions clean along the full seam.
            self.indices
                .extend([a + i, a + j, b + j, a + i, b + j, b + i]);
        }
    }
    // Independent corner radii allow each Joy-Con to have a straight inner
    // edge. Rings follow a quarter circle in depth for continuous highlights.
    fn slab(&mut self, center: [f32; 3], size: [f32; 3], radii: [f32; 4], bevel: f32, m: Finish) {
        let c = Vec3::from(center);
        let [w, h, t] = size.map(|x| x * 0.5);
        let b = bevel.min(w).min(h).min(t);
        let radius = radii.iter().copied().fold(0., f32::max);
        let steps = if radius > 9. || matches!(m, TopShell) {
            24
        } else if radius > 2. {
            12
        } else {
            4
        };
        let rows = if b > 0.7 {
            7
        } else if b > 0.05 {
            3
        } else {
            1
        };
        let n = 4 * (steps + 1);
        let mut last = None;
        for side in [-1., 1.] {
            for k in 0..=rows {
                let a = (k as f32 / rows as f32 - if side < 0. { 1. } else { 0. }) * FRAC_PI_2;
                let z = side * (t - b) + b * a.sin();
                let start = self.vertices.len() as u32;
                for (corner, &r) in radii.iter().enumerate() {
                    // A large outer shoulder can extend past the centre. Scale
                    // only adjacent corners whose combined radii exceed an edge.
                    let horizontal = radii[corner ^ 1].max(b);
                    let vertical = radii[corner ^ 3].max(b);
                    let r = r.max(b);
                    let fit = (2. * w / (r + horizontal))
                        .min(2. * h / (r + vertical))
                        .min(1.);
                    let r = (r * fit).max(b);
                    let base = vec2(
                        if matches!(corner, 0 | 3) {
                            w - r
                        } else {
                            r - w
                        },
                        if corner <= 1 { h - r } else { r - h },
                    );
                    for i in 0..=steps {
                        let dir =
                            Vec2::from_angle((corner as f32 + i as f32 / steps as f32) * FRAC_PI_2);
                        let xy = base + dir * (r - b + b * a.cos());
                        let uv = xy / vec2(2. * w, -2. * h) + Vec2::splat(0.5);
                        self.vertex(c + xy.extend(z), (dir * a.cos()).extend(a.sin()), m, uv);
                    }
                }
                if let Some(prev) = last {
                    self.join(prev, start, n)
                }
                last = Some(start);
                if (k == 0 && side < 0.) || (k == rows && side > 0.) {
                    let mid = self.vertex(c + Vec3::Z * z, Vec3::Z * side, m, Vec2::splat(0.5));
                    for i in 0..n {
                        self.indices.extend([mid, start + i, start + (i + 1) % n]);
                    }
                }
            }
        }
    }
    fn block(&mut self, c: [f32; 3], s: [f32; 3], r: f32, b: f32, m: Finish) {
        self.slab(c, s, [r; 4], b, m)
    }
    fn disc(&mut self, x: f32, y: f32, z: f32, r: f32, h: f32, m: Finish) {
        self.block(
            [x, y, z],
            [r * 2., r * 2., h],
            r,
            (h * 0.38).min(r * 0.22),
            m,
        );
    }
    fn tube(&mut self, p: Vec3, r: f32, t: f32, m: Finish) {
        let mut last = None;
        for j in 0..=10 {
            let a = TAU * j as f32 / 10.;
            let start = self.vertices.len() as u32;
            for i in 0..64 {
                let d = Vec2::from_angle(TAU * i as f32 / 64.);
                let n = (d * a.cos()).extend(a.sin());
                self.vertex(p + d.extend(0.) * r + n * t, n, m, Vec2::ZERO);
            }
            if let Some(prev) = last {
                self.join(prev, start, 64);
            }
            last = Some(start);
        }
    }
    fn stroke(&mut self, p: Vec3, q: Vec3, w: f32, m: Finish) {
        let old = (self.basis, self.origin);
        self.origin += self.basis * ((p + q) * 0.5);
        self.basis *= Quat::from_rotation_z((q.y - p.y).atan2(q.x - p.x));
        self.block([0.; 3], [p.distance(q) + w, w, 0.055], w / 2., 0.01, m);
        (self.basis, self.origin) = old;
    }
    fn mark(&mut self, c: Vec3, s: f32, lines: &[[f32; 4]], w: f32, m: Finish) {
        for &[a, b, d, e] in lines {
            self.stroke(c + vec3(a, b, 0.) * s, c + vec3(d, e, 0.) * s, w, m);
        }
    }
    fn glyph(&mut self, c: Vec3, ch: char, s: f32, w: f32, m: Finish) {
        let lines: &[[f32; 4]] = match ch {
            'X' => &[[-0.72, 1., 0.72, -1.], [-0.72, -1., 0.72, 1.]],
            'Y' => &[[-0.8, 1., 0., 0.], [0.8, 1., 0., 0.], [0., 0., 0., -1.]],
            'A' => &[
                [-0.82, -1., -0.02, 1.],
                [0.02, 1., 0.82, -1.],
                [-0.52, -0.33, 0.52, -0.33],
            ],
            'B' => &[
                [-0.55, -1., -0.55, 1.],
                [-0.55, 1., 0.25, 1.],
                [0.25, 1., 0.62, 0.7],
                [0.62, 0.7, 0.6, 0.3],
                [0.6, 0.3, 0.22, 0.04],
                [-0.55, 0.04, 0.22, 0.04],
                [0.22, 0.04, 0.7, -0.26],
                [0.7, -0.26, 0.66, -0.7],
                [0.66, -0.7, 0.26, -1.],
                [0.26, -1., -0.55, -1.],
            ],
            'C' => &[
                [0.7, 0.65, 0.32, 1.],
                [0.32, 1., -0.3, 1.],
                [-0.3, 1., -0.75, 0.5],
                [-0.75, 0.5, -0.75, -0.5],
                [-0.75, -0.5, -0.3, -1.],
                [-0.3, -1., 0.32, -1.],
                [0.32, -1., 0.7, -0.65],
            ],
            'S' => &[
                [0.65, 1., -0.4, 1.],
                [-0.4, 1., -0.66, 0.65],
                [-0.66, 0.65, -0.6, 0.2],
                [-0.6, 0.2, 0.56, -0.22],
                [0.56, -0.22, 0.64, -0.65],
                [0.64, -0.65, 0.34, -1.],
                [0.34, -1., -0.66, -1.],
            ],
            'W' => &[
                [-0.95, 1., -0.5, -1.],
                [-0.5, -1., 0., 0.42],
                [0., 0.42, 0.5, -1.],
                [0.5, -1., 0.95, 1.],
            ],
            'L' => &[[-0.58, 1., -0.58, -1.], [-0.58, -1., 0.68, -1.]],
            'R' => &[
                [-0.63, 1., -0.63, -1.],
                [-0.63, 1., 0.36, 1.],
                [0.36, 1., 0.72, 0.73],
                [0.72, 0.73, 0.72, 0.26],
                [0.72, 0.26, 0.38, 0.],
                [0.38, 0., -0.63, 0.],
                [0., 0., 0.73, -1.],
            ],
            'V' => &[[-0.78, 1., 0., -1.], [0.78, 1., 0., -1.]],
            'E' => &[
                [-0.55, 1., -0.55, -1.],
                [-0.55, 1., 0.6, 1.],
                [-0.55, 0.02, 0.48, 0.02],
                [-0.55, -1., 0.6, -1.],
            ],
            'U' => &[
                [-0.7, 1., -0.7, -0.45],
                [-0.7, -0.45, -0.35, -1.],
                [-0.35, -1., 0.35, -1.],
                [0.35, -1., 0.7, -0.45],
                [0.7, -0.45, 0.7, 1.],
            ],
            'M' => &[
                [-0.85, -1., -0.85, 1.],
                [-0.85, 1., 0., -0.5],
                [0., -0.5, 0.85, 1.],
                [0.85, 1., 0.85, -1.],
            ],
            'D' => &[
                [-0.65, 1., -0.65, -1.],
                [-0.65, 1., 0.15, 1.],
                [0.15, 1., 0.72, 0.45],
                [0.72, 0.45, 0.72, -0.45],
                [0.72, -0.45, 0.15, -1.],
                [0.15, -1., -0.65, -1.],
            ],
            'O' => &[
                [-0.35, 1., 0.35, 1.],
                [0.35, 1., 0.85, 0.45],
                [0.85, 0.45, 0.85, -0.45],
                [0.85, -0.45, 0.35, -1.],
                [0.35, -1., -0.35, -1.],
                [-0.35, -1., -0.85, -0.45],
                [-0.85, -0.45, -0.85, 0.45],
                [-0.85, 0.45, -0.35, 1.],
            ],
            'G' => &[
                [0.7, 0.65, 0.32, 1.],
                [0.32, 1., -0.3, 1.],
                [-0.3, 1., -0.8, 0.5],
                [-0.8, 0.5, -0.8, -0.5],
                [-0.8, -0.5, -0.3, -1.],
                [-0.3, -1., 0.72, -1.],
                [0.72, -1., 0.72, -0.05],
                [0.72, -0.05, 0.1, -0.05],
            ],
            'I' => &[[0., 1., 0., -1.]],
            'T' => &[[-0.78, 1., 0.78, 1.], [0., 1., 0., -1.]],
            'H' => &[
                [-0.7, 1., -0.7, -1.],
                [0.7, 1., 0.7, -1.],
                [-0.7, 0., 0.7, 0.],
            ],
            '2' => &[
                [-0.68, 0.57, -0.57, 0.8],
                [-0.57, 0.8, -0.26, 1.],
                [-0.26, 1., 0.25, 1.],
                [0.25, 1., 0.59, 0.76],
                [0.59, 0.76, 0.65, 0.38],
                [0.65, 0.38, 0.5, 0.08],
                [0.5, 0.08, -0.66, -1.],
                [-0.66, -1., 0.7, -1.],
            ],
            _ => &[],
        };
        self.mark(c, s, lines, w, m);
    }
    // Rotate a radial profile with continuous normals, including the dip
    // in the rubber thumb grip and the rounded cap of each action button.
    fn turned(&mut self, x: f32, y: f32, profile: &[(f32, f32)], m: Finish) {
        let mut last = None;
        for (i, &(r, z)) in profile.iter().enumerate() {
            let a = profile[i.saturating_sub(1)];
            let b = profile[(i + 1).min(profile.len() - 1)];
            let slope = vec2(b.1 - a.1, a.0 - b.0).normalize();
            let start = self.vertices.len() as u32;
            for j in 0..64 {
                let dir = Vec2::from_angle(TAU * j as f32 / 64.);
                let p = vec3(x, y, z) + (dir * r).extend(0.);
                self.vertex(p, (dir * slope.x).extend(slope.y), m, Vec2::ZERO);
            }
            if let Some(prev) = last {
                self.join(prev, start, 64);
            }
            last = Some(start);
        }
    }
    fn stick(&mut self, x: f32, y: f32, two: bool) {
        if two {
            // The coloured base is a shallow cone rising to the dark stem.
            self.turned(
                x,
                y,
                &[
                    (9.62, 6.90),
                    (9.60, 6.98),
                    (9.45, 7.08),
                    (9.0, 7.24),
                    (8.0, 7.62),
                    (6.9, 8.08),
                    (6.1, 8.42),
                    (5.75, 8.50),
                    (5.55, 8.40),
                    (5.45, 7.6),
                ],
                Accent,
            );
            self.turned(
                x,
                y,
                &[
                    (5.5, 7.9),
                    (5.25, 8.6),
                    (4.7, 9.3),
                    (4.3, 9.9),
                    (4.15, 10.5),
                    (4.2, 11.2),
                ],
                Rubber,
            );
            // Rounded rim, narrow groove, then a gently domed centre.
            self.turned(
                x,
                y,
                &[
                    (0., 10.62),
                    (6.4, 10.62),
                    (7.6, 10.72),
                    (8.3, 10.98),
                    (8.68, 11.42),
                    (8.80, 11.98),
                    (8.72, 12.5),
                    (8.46, 12.95),
                    (8.02, 13.30),
                    (7.45, 13.54),
                    (6.9, 13.63),
                    (6.55, 13.60),
                    (6.40, 13.52),
                    (6.31, 13.37),
                    (6.20, 13.28),
                    (6.08, 13.30),
                    (5.99, 13.42),
                    (5.86, 13.56),
                    (5.6, 13.66),
                    (5.0, 13.77),
                    (4.2, 13.87),
                    (3.2, 13.95),
                    (2.0, 14.01),
                    (1.0, 14.04),
                    (0., 14.05),
                ],
                Rubber,
            );
            for i in 0..4 {
                let u = Vec2::from_angle(i as f32 * FRAC_PI_2).extend(0.);
                self.stroke(
                    vec3(x, y, 13.60) + u * 6.42,
                    vec3(x, y, 13.60) + u * 7.45,
                    0.15,
                    Key,
                );
            }
            return;
        }
        let r = 7.65;
        self.disc(x, y, 6.93, r + 0.9, 0.48, Gap);
        self.turned(
            x,
            y,
            &[
                (r + 0.68, 6.97),
                (r + 0.53, 7.22),
                (r + 0.33, 7.41),
                (r - 1.7, 7.64),
                (r - 3.0, 8.73),
                (0., 8.8),
            ],
            if two { Accent } else { Key },
        );
        self.disc(x, y, 9.58, r - 3.15, 2.81, Rubber);
        self.disc(x, y, 11.76, r - 4., 3.75, Rubber);
        self.turned(
            x,
            y,
            &[
                (0., 12.4),
                (r - 2., 12.52),
                (r - 0.93, 12.86),
                (r - 0.38, 13.41),
                (r, 14.22),
                (r, 15.1),
                (r - 0.39, 15.84),
                (r - 1.02, 16.32),
                (r - 1.65, 16.5),
                (r - 2.31, 16.48),
                (r - 2.72, 16.22),
                (r - 3.04, 16.01),
            ],
            Rubber,
        );
        self.tube(vec3(x, y, 16.), r - 3.02, 0.22, Gap);
        self.turned(
            x,
            y,
            &[
                (r - 2.98, 15.94),
                (r - 3.145, 16.23),
                (r - 3.52, 16.36),
                (r - 4.5, 16.52),
                (r - 6.2, 16.65),
                (0., 16.71),
            ],
            Grip,
        );
        for i in 0..4 {
            let u = Vec2::from_angle(FRAC_PI_2 * i as f32).extend(0.);
            self.stroke(
                vec3(x, y, 16.45) + u * (r - 2.72),
                vec3(x, y, 16.45) + u * (r - 1.04),
                0.24,
                Key,
            );
        }
    }
    fn shell(&mut self, x: f32, width: f32, h: f32, side: f32, corners: [f32; 4]) {
        let mut last = None;
        // The long convex sides roll toward the seam. A smaller radius on
        // the inner edge keeps the magnetic rail nearly flush with the tablet.
        for (z, rise) in [
            (-6.95, -1.57),
            (-6.85, -1.36),
            (-6.5, -1.1),
            (-5.8, -0.82),
            (-4.7, -0.54),
            (-2.9, -0.26),
            (-1.6, -0.08),
            (-0.45, 0.),
            (1.2, 0.),
            (2.6, 0.19),
            (4.2, 0.42),
            (5.42, 0.67),
            (6.13, 0.94),
            (6.54, 1.17),
            (6.8, 1.38),
            (6.94, 1.57),
        ] {
            let start = self.vertices.len() as u32;
            let angle: f32 = rise;
            for (k, &r) in corners.iter().enumerate() {
                let dx = if matches!(k, 0 | 3) { 1. } else { -1. };
                let dy = if k < 2 { 1. } else { -1. };
                let center = vec2(x + dx * (width * 0.5 - r - 0.14), dy * (h * 0.5 - r - 0.14));
                for i in 0..=32 {
                    let d = Vec2::from_angle((k as f32 + i as f32 / 32.) * FRAC_PI_2);
                    let inset = if dx == side {
                        6.4 * d.x.abs() + 2.95 * d.y.abs()
                    } else {
                        0.52
                    };
                    let xy = center + d * (r - (1. - angle.cos()) * inset);
                    self.vertex(
                        xy.extend(z),
                        (d * angle.cos()).extend(angle.sin()),
                        Shell,
                        Vec2::ZERO,
                    );
                }
            }
            if let Some(prev) = last {
                self.join(prev, start, 132);
            }
            if z == -6.95 || z == 6.94 {
                let mid = self.vertex(vec3(x, 0., z), Vec3::Z * z.signum(), Shell, Vec2::ZERO);
                for i in 0..132 {
                    self.indices.extend([mid, start + i, start + (i + 1) % 132]);
                }
            }
            last = Some(start);
        }
    }
    fn joy(&mut self, generation: Generation, side: f32, edge: f32, h: f32, width: f32) {
        self.side = side;
        let two = generation == Generation::Two;
        let x = side * (edge + width / 2.);
        let r = if two { 29.65 } else { 24.4 };
        let corners = if side < 0. {
            [0.86, r, r, 0.86]
        } else {
            [r, 0.86, 0.86, r]
        };
        if two {
            self.joy_two_body(side);
        } else {
            self.shell(x, width, h, side, corners);
            self.block(
                [side * (edge + 1.24), 0., -0.1],
                [2.28, h - 7., 9.55],
                1.12,
                0.62,
                if two { Accent } else { Rail },
            );
            let sh = if side < 0. {
                [2., r - 3., 6., 2.]
            } else {
                [r - 3., 2., 2., 6.]
            };
            self.slab(
                [x, h / 2. - 13.4, -1.8],
                [width - 1.24, 28.6, 5.8],
                sh,
                1.68,
                Key,
            );
            self.slab(
                [x, h / 2. - 16.9, -7.2],
                [width - 2.24, 33.7, 9.35],
                sh,
                4.52,
                Shell,
            );
            self.slab(
                [x, h / 2. - 12.5, -11.1],
                [width - 4.42, 25.6, 6.7],
                sh,
                3.22,
                Key,
            );
        }
        if !two {
            self.disc(side * (edge + 4.5), h / 2. - 27., -10.9, 3.03, 2.91, Button);
            for (dx, dy) in [
                (4., 0.),
                (width - 7., 7.),
                (6., -h / 2. + 8.),
                (width - 9., -h / 2. + 14.),
            ] {
                let sx = side * (edge + dx);
                self.disc(sx, dy, -6.99, 1.24, 0.26, Gap);
                self.disc(sx, dy, -7.14, 0.88, 0.14, Key);
                self.stroke(
                    vec3(sx - 0.48, dy - 0.48, -7.23),
                    vec3(sx + 0.48, dy + 0.48, -7.23),
                    0.2,
                    Gap,
                );
            }
        }
        let fac = if two { 1. } else { 0.89 };
        let bx = if two { side * 117.62 } else { x + side * 0.7 };
        let upper = if two { 29.35 } else { 26.4 };
        let lower = if two { -0.72 } else { -4.2 };
        let left = side < 0.;
        self.stick(bx, if left { upper } else { lower }, two);
        // The right cluster sits slightly lower than the left stick.
        let cy = if left {
            lower
        } else if two {
            28.65
        } else {
            upper
        };
        let rad = if two { 4.20 } else { 3.58 };
        for (i, ch) in ['A', 'X', 'Y', 'B'].into_iter().enumerate() {
            let angle = i as f32 * FRAC_PI_2;
            let d = Vec2::from_angle(angle);
            let p = vec2(bx, cy) + d * (if two { 8.42 } else { 8.5 * fac });
            if two {
                // Fine shadow at the joint, with the key standing above the plate.
                self.disc(p.x, p.y, 6.94, rad + 0.13, 0.06, Gap);
            } else {
                self.disc(p.x, p.y, 6.97, rad + 0.46, 0.42, Gap);
            }
            // Photographs show a cap 1.7 mm proud with a nearly flat top.
            let caps = if two {
                [6.92, 8.05, 8.28, 8.46, 8.57, 8.62, 8.66]
            } else {
                [6.92, 8.12, 8.44, 8.78, 9.01, 9.15, 9.19]
            };
            let steps = if two {
                [0., 0., 0.08, 0.25, 0.52, 1.2]
            } else {
                [0., 0., 0.11, 0.37, 0.82, 1.55]
            };
            let profile: [(f32, f32); 7] =
                std::array::from_fn(|i| (if i < 6 { rad - steps[i] } else { 0. }, caps[i]));
            self.turned(p.x, p.y, &profile, Button);
            let c = p.extend(if two { 8.68 } else { 9.23 });
            if left {
                let a = d.extend(0.) * 1.45;
                let b = d.perp().extend(0.) * 1.58;
                for j in 0..9 {
                    let t = j as f32 / 9.;
                    self.stroke(
                        c + a * (1. - t * 1.68) - b * t,
                        c + a * (1. - t * 1.68) + b * t,
                        0.36,
                        Gap,
                    );
                }
            } else {
                self.glyph(
                    c,
                    ch,
                    if two { 1.98 } else { 1.8 },
                    if two { 0.34 } else { 0.43 },
                    Print,
                )
            }
        }
        let menu = side * (edge + 5.98 * fac);
        let top = if two { 45.05 } else { h / 2. - 12.0 * fac };
        let layers = if two {
            [(6.2, 1.96, Gap), (7.17, 1.72, Button)]
        } else {
            [(7.01, 2.08, Gap), (7.48, 1.56, Button)]
        };
        for (z, sz, m) in layers {
            let long = if two { sz + 4.1 } else { 6.04 };
            self.block(
                [menu, top, z],
                [long, sz, 1.56],
                if two { 0.2 } else { 0.42 },
                if two { 0.14 } else { 0.27 },
                m,
            );
            if !left {
                self.block(
                    [menu, top, z],
                    [sz, long, 1.55],
                    if two { 0.2 } else { 0.42 },
                    if two { 0.14 } else { 0.27 },
                    m,
                )
            }
        }
        let hx = if two {
            110.35 * side
        } else {
            x - side * 4.45 * fac
        };
        let hy = if two { -21.5 } else { -21.1 };
        if two {
            // These three sit almost flush, with a hairline joint around
            // each key and shallow recessed symbols.
            if left {
                self.block([hx, hy, 6.92], [6.16, 6.16, 0.1], 0.72, 0.02, Gap);
                self.block([hx, hy, 6.8], [5.92, 5.92, 0.8], 0.62, 0.1, Button);
                self.tube(vec3(hx, hy, 7.185), 2.1, 0.05, Gap);
            } else {
                self.disc(hx, hy, 6.92, 3.9, 0.1, Gap);
                self.disc(hx, hy, 7.13, 3.77, 1.0, Button);
                // Solid house with an open doorway.
                let at = vec3(hx, hy, 7.64);
                for i in 0..7 {
                    let t = i as f32 / 6.;
                    let half = 0.12 + 1.45 * t;
                    let y = 1.52 - 1.35 * t;
                    self.stroke(at + vec3(-half, y, 0.), at + vec3(half, y, 0.), 0.28, Gap);
                }
                for x in [-0.88, -0.66, 0.66, 0.88] {
                    self.stroke(at + vec3(x, 0.2, 0.), at + vec3(x, -1.3, 0.), 0.28, Gap);
                }
                for y in [-1.3, -1.08] {
                    self.stroke(at + vec3(-0.88, y, 0.), at + vec3(0.88, y, 0.), 0.28, Gap);
                }
                let c = hy - 12.0;
                self.block([hx, c, 6.92], [6.16, 6.16, 0.1], 0.72, 0.02, Gap);
                self.block([hx, c, 6.85], [5.92, 5.92, 0.9], 0.62, 0.1, Button);
                self.glyph(vec3(hx, c, 7.31), 'C', 1.32, 0.5, Gap);
            }
        } else if left {
            self.block([hx, hy, 7.22], [6.65, 6.65, 1.04], 0.85, 0.32, Gap);
            self.block([hx, hy, 7.93], [6.12, 6.12, 0.82], 0.64, 0.28, Button);
            self.disc(hx, hy, 8.41, 2.02, 0.1, Rubber);
        } else {
            self.disc(hx, hy, 7.19, 3.96, 1.21, Gap);
            self.disc(hx, hy, 7.74, 3.62, 1.04, Metal);
            self.disc(hx, hy, 8.31, 3.23, 0.81, Button);
            self.mark(
                vec3(hx, hy, 8.75),
                1.72,
                &[
                    [-1., 0., 0., 0.85],
                    [0., 0.85, 1., 0.],
                    [-0.7, 0.1, -0.7, -0.82],
                    [-0.7, -0.82, 0.7, -0.82],
                    [0.7, -0.82, 0.7, 0.1],
                ],
                0.5,
                Gap,
            );
        }
        self.side = 0.;
    }
    fn tablet_shell(&mut self, edge: f32, h: f32, two: bool) {
        if !two {
            self.block([0., 0., -0.6], [edge * 2., h, 12.7], 2.15, 1.95, Body);
            return;
        }
        // Extrude the side profile along X. The generous radius applies
        // to both rear corners. Retain the flat display seat and
        // wrap the lower kickstand over the same radius.
        self.basis = Quat::from_rotation_y(FRAC_PI_2);
        let first = self.vertices.len();
        self.slab(
            [DECK_CENTER, 0., 0.],
            [TOP_RADIUS * 2., h, edge * 2.],
            [TOP_RADIUS, 1.95, 1.95, TOP_RADIUS],
            0.92,
            TopShell,
        );
        // Socket-local millimetres let the shader clip only the tablet
        // shell beneath the top connector, leaving the liner visible.
        for v in &mut self.vertices[first..] {
            v.uv = [v.pos[0] - top_usb::CENTER, v.pos[2]];
        }
        self.basis = Quat::IDENTITY;
        self.tablet_channels(edge, first);
    }
    // Each side is hollow. Replace the solid end cap with a frame around
    // the channel that takes the Joy-Con rail, plus its connector.
    fn tablet_channels(&mut self, edge: f32, first: usize) {
        const HALF: f32 = 4.62;
        const END: f32 = 52.1;
        const DEPTH: f32 = 6.75;
        for sign in [-1., 1.] {
            let hub = (first..self.vertices.len())
                .find(|&i| {
                    let p = self.vertices[i].pos;
                    (p[0] - sign * edge).abs() < 1e-3 && p[1].abs() < 1e-3
                })
                .unwrap() as u32;
            let mut kept = Vec::with_capacity(self.indices.len());
            let mut rim = Vec::new();
            for t in self.indices.chunks_exact(3) {
                if t[0] == hub {
                    rim.push(t[1]);
                } else {
                    kept.extend_from_slice(t);
                }
            }
            self.indices = kept;
            let n = rim.len() as u32;
            let outer = rim
                .iter()
                .map(|&i| Vec3::from(self.vertices[i as usize].pos))
                .collect::<Vec<_>>();
            // Follow the same direction around the capsule as the frame.
            let slot = |p: Vec3, r: f32| {
                let dir = vec2(p.y, p.z);
                let core = vec2(p.y.clamp(-(END - HALF), END - HALF), 0.);
                let q = if dir.y.abs() < 1e-4 && (dir - core).length() < 1e-3 {
                    Vec2::Y
                } else {
                    (dir - core).normalize()
                };
                (core + q * r, q)
            };
            let mut previous = None;
            for (depth, grow, finish, wall) in [
                (0., -1., TopShell, false),
                (0., 0.25, TopShell, false),
                (0.08, 0.07, TopShell, true),
                (0.25, 0., TopShell, true),
                (0.25, 0., Key, true),
                (DEPTH, 0., Key, true),
                (DEPTH, 0., Gap, false),
            ] {
                let start = self.vertices.len() as u32;
                for &p in &outer {
                    let (q, d) = slot(p, HALF + f32::max(grow, 0.));
                    let q = if grow < 0. { vec2(p.y, p.z) } else { q };
                    let normal = if wall {
                        vec3(0., -d.x, -d.y)
                    } else {
                        Vec3::X * sign
                    };
                    let x = sign * (edge - depth);
                    let uv = vec2(x - top_usb::CENTER, q.y);
                    self.vertex(vec3(x, q.x, q.y), normal, finish, uv);
                }
                if let Some(old) = previous {
                    self.join(old, start, n);
                }
                previous = Some(start);
            }
            let x = sign * (edge - DEPTH);
            let c = self.vertex(vec3(x, 0., 0.), Vec3::X * sign, Gap, Vec2::ZERO);
            let ring = previous.unwrap();
            for i in 0..n {
                self.indices.extend([c, ring + i, ring + (i + 1) % n]);
            }
            // The plug lines up with the opening in the controller rail.
            self.block([x + sign * 0.3, 0.2, 0.], [0.6, 14.6, 2.4], 0.25, 0.1, Port);
            for i in 0..12 {
                let y = -5.8 + i as f32 * 1.09;
                self.block(
                    [x + sign * 0.62, y, 0.3],
                    [0.1, 0.42, 1.3],
                    0.04,
                    0.02,
                    Contact,
                );
            }
        }
    }

    // Top-edge coordinates are expressed as distance along the case, so
    // both ends of the card flap sit flush even where the curve is steep.
    fn top_point(x: f32, along: f32, lift: f32) -> (Vec3, Vec3) {
        if along <= DECK_CENTER {
            return (vec3(x, along, lift), Vec3::Z);
        }
        let theta = (along - DECK_CENTER) / TOP_RADIUS;
        let n = vec3(0., theta.sin(), theta.cos());
        (
            vec3(x, DECK_CENTER, -TOP_RADIUS) + n * (TOP_RADIUS + lift),
            n,
        )
    }
    fn top_inset(&mut self, c: [f32; 3], size: [f32; 2], radius: f32, finish: Finish) {
        let [x, along, lift] = c;
        let [w, h] = size.map(|v| v * 0.5);
        let radius = radius.min(h).min(w);
        let mut prev = None;
        // Follow the top roll with narrow strips. Each strip includes a
        // rounded edge and a short return down into the housing.
        for i in 0..=48 {
            let y = -h * (PI * i as f32 / 48.).cos();
            let dy = (y.abs() - h + radius).max(0.);
            let half = w - radius + (radius * radius - dy * dy).max(0.).sqrt();
            let start = self.vertices.len() as u32;
            for (dx, depth, nx) in [
                (-half, -0.06, -1.),
                (-half, lift * 0.62, -0.72),
                (-half + 0.06, lift, 0.),
                (half - 0.06, lift, 0.),
                (half, lift * 0.62, 0.72),
                (half, -0.06, 1.),
            ] {
                let (p, n) = Self::top_point(x + dx, along + y, depth);
                self.vertex(p, (n + Vec3::X * nx).normalize(), finish, Vec2::ZERO);
            }
            if let Some(last) = prev {
                for j in 0..5 {
                    let a = last + j;
                    let b = start + j;
                    self.indices.extend([a, a + 1, b + 1, b + 1, b, a]);
                }
            }
            prev = Some(start);
        }
    }
    // Small engraved captions lie on the rolled edge, facing the player.
    fn top_text(&mut self, text: &str, [x, along, lift]: [f32; 3], pitch: f32) {
        let saved = (self.origin, self.basis);
        let middle = (text.len() as f32 - 1.) * 0.5;
        for (i, ch) in text.chars().enumerate() {
            let (p, n) = Self::top_point(x + (i as f32 - middle) * pitch, along, lift);
            self.origin = saved.0 + saved.1 * p;
            self.basis = saved.1 * Quat::from_rotation_arc(Vec3::Z, n);
            self.glyph(Vec3::ZERO, ch, 0.58, 0.13, Gap);
        }
        (self.origin, self.basis) = saved;
    }
    fn edge_details(&mut self, half: f32, edge: f32, two: bool) {
        for sign in [-1., 1.] {
            self.origin = vec3(0., sign * half, 0.);
            self.basis = Quat::from_rotation_x(-sign * FRAC_PI_2);
            if two && sign < 0. {
                self.underside();
                continue;
            }
            let fittings = self.vertices.len();
            if sign < 0. {
                let usb = 0.;
                self.block([usb, 0., 0.08], [9.6, 3.7, 0.43], 1.8, 0.2, Metal);
                self.block([usb, 0., 0.31], [8.93, 3.11, 0.17], 1.5, 0.06, Gap);
                self.block([usb, 0., 0.42], [6.43, 0.75, 0.19], 0.37, 0.08, Port);
            }
            if sign > 0. {
                if two {
                    self.disc(-42.1, 0., 0.09, 1.95, 0.29, Glass);
                    // Microphone slot and the exposed screw by the first vent.
                    self.block([88.7, 0.35, 0.02], [1.15, 2.35, 0.09], 0.57, 0.02, Gap);
                    self.disc(-23.6, 0., 0.01, 1.5, 0.05, Gap);
                    self.disc(-23.6, 0., 0.03, 1.32, 0.05, Key);
                    for a in [FRAC_PI_2 * 0.5, FRAC_PI_2 * 1.5] {
                        let d = Vec2::from_angle(a).extend(0.) * 0.6;
                        let c = vec3(-23.6, 0., 0.04);
                        self.stroke(c - d, c + d, 0.24, Gap);
                    }
                } else {
                    for i in 0..12 {
                        self.block(
                            [-35. + i as f32 * 2.21, 0., 0.06],
                            [1.53, 6., 0.44],
                            0.73,
                            0.18,
                            Gap,
                        );
                    }
                }
                if two {
                    // The headphone jack has a narrow rolled metal liner.
                    let audio = edge - 49.;
                    self.disc(audio, 0., 0.02, 2.18, 0.17, Gap);
                    self.tube(vec3(audio, 0., 0.11), 1.87, 0.18, Socket);
                    self.disc(audio, 0., 0.11, 1.71, 0.09, Gap);
                    // Bring the rear sides of the vent slots and port rims
                    // down to the rolled deck. Preserve their front halves.
                    for v in &mut self.vertices[fittings..] {
                        let u = (-v.pos[2] - DECK_CENTER).max(0.);
                        let rise = (TOP_RADIUS * TOP_RADIUS - u * u).sqrt();
                        v.pos[1] -= TOP_RADIUS - rise;
                        let n = Vec3::from(v.normal);
                        v.normal = vec3(n.x, n.y, n.z - n.y * u / rise).normalize().into();
                    }
                    // Keep the grille fins parallel and clipped to the slot
                    // on the back roll, including the two shorter end fins.
                    for x in [-12.3, 4.5, 21.3] {
                        self.top_inset([x, 0., 0.08], [15.22, 5.62], 2.63, Gap);
                        for i in -7..=7 {
                            let dx = i as f32 * 0.96;
                            let end = (dx.abs() - 4.88).max(0.);
                            let len = 2. * (2.48_f32.powi(2) - end * end).sqrt();
                            self.top_inset([x + dx, 0., 0.195], [0.28, len], 0.12, Port);
                        }
                    }
                    self.top_usb();
                    self.switch_two_keys(edge);
                    self.top_text("VOLUME", [-67.8, 3.3, 0.], 1.62);
                    let x = edge - 31.;
                    self.top_inset([x, 7.8, 0.06], [12.2, 3.0], 1.4, Gap);
                    self.top_inset([x, 7.8, 0.09], [11.8, 2.6], 1.2, Body);
                    self.top_inset([x, 1.8, 0.13], [26., 13.0], 1.45, Gap);
                    self.top_inset([x, 1.8, 0.22], [25.4, 12.42], 1.18, ClosedCover);
                    self.top_text("GAME CARD", [x, 4.3, 0.225], 1.52);
                    self.block(
                        [edge - 31., -0.3, 4.4],
                        [24.2, 2.1, 7.34],
                        0.64,
                        0.43,
                        Lower,
                    );
                    self.block([edge - 31., -0.3, 8.44], [25., 8.7, 1.34], 1.4, 0.39, Lid);
                } else {
                    self.disc(edge - 49., 0., 0.18, 2.15, 0.4, Gap);
                    self.block([edge - 31., -0.3, 0.2], [26., 9.5, 0.58], 1.6, 0.23, Gap);
                    self.block([edge - 31., -0.3, 0.52], [25., 8.7, 0.59], 1.4, 0.17, Body);
                    self.block([-edge + 33., 0., 0.43], [18., 3.45, 1.03], 1.7, 0.47, Key);
                    self.disc(-edge + 18., 0., 0.45, 2.76, 1.03, Key);
                }
            } else {
                for dir in [-1., 1.] {
                    self.disc(dir * 16.5, 0., 0.18, 1.93, 0.43, Key);
                    self.disc(dir * 12.1, 0., 0.22, 1.22, 0.5, Gap);
                    self.block([dir * 41., -1.61, 0.07], [41.2, 6., 0.41], 2.78, 0.19, Key);
                    for i in 0..29 {
                        for j in 0..3 {
                            self.disc(
                                dir * (22. + i as f32 * 1.31 + (j % 2) as f32 * 0.54),
                                -3.1 + j as f32 * 1.34,
                                0.31,
                                0.53,
                                0.11,
                                Gap,
                            );
                        }
                    }
                    self.block([dir * 78., 5.58, 0.18], [18.4, 1.64, 0.46], 0.76, 0.19, Gap);
                }
            }
        }
        self.basis = Quat::IDENTITY;
        self.origin = Vec3::ZERO;
    }
    fn rear(&mut self, edge: f32, half: f32, two: bool) {
        self.basis = Quat::from_rotation_y(PI);
        if two {
            // The closed stand is one flush U with rounded corners. The
            // back panel continues uninterrupted inside it.
            self.stand(0.16, 0.015, Gap);
            self.stand(0., 0.035, Body);
            // Fine parting line just inside each side frame.
            for x in [-98.4, 98.4] {
                self.block([x, 0., 6.955], [0.09, 103.2, 0.02], 0., 0., Gap);
            }
        } else {
            self.block([-edge + 18., -15., 7.04], [23.7, 71., 0.42], 1., 0.18, Gap);
            self.block(
                [-edge + 18., -15., 7.53],
                [22.6, 70.3, 0.7],
                0.82,
                0.22,
                Body,
            );
            for side in [-1., 1.] {
                for i in 0..6 {
                    let x = side * (edge - 39. + i as f32 * 2.35);
                    self.block([x, -half + 23., 7.94], [1.29, 9.75, 0.22], 0.63, 0.09, Gap);
                }
            }
        }
        // Transparent parts of the rear decal are discarded by the shader.
        self.block([0., 0.68, 7.05], [43.32, 41.25, 0.09], 0., 0., Mark);
        self.basis = Quat::IDENTITY;
    }
    #[cfg(test)]
    pub(crate) fn isolated_right() -> Self {
        let mut mesh = Self::default();
        mesh.joy(Generation::Two, 1., 101., 116., 35.);
        mesh
    }
    pub fn console(generation: Generation) -> Self {
        let mut mesh = Self::default();
        let two = generation == Generation::Two;
        let (w, h) = generation.dimensions();
        let edge = if two { 100.83 } else { 86.5 };
        let (sw, sh) = if two { (174.9, 98.4) } else { (137.2, 77.18) };
        mesh.tablet_shell(edge, h, two);
        mesh.block(
            [0., 0., 5.54],
            [edge * 2. - 0.49, h - 0.55, 1.81],
            1.72,
            0.76,
            Body,
        );
        mesh.block(
            [0., 0., 6.48],
            [edge * 2. - 5.25, h - 5.25, 1.02],
            0.84,
            0.31,
            Glass,
        );
        mesh.block(
            [0., 0., 7.01],
            [sw, sh, 0.1],
            if two { 1.55 } else { 0.54 },
            0.02,
            Display,
        );
        for sign in [-1., 1.] {
            mesh.joy(generation, sign, edge + 0.38, h, w * 0.5 - edge - 0.38);
            if two {
                continue;
            }
            let x = sign * (edge - 16.1);
            mesh.block(
                [x, -h * 0.5 + if two { 3.1 } else { 6.1 }, 7.04],
                [17., 1.21, 0.15],
                0.6,
                0.05,
                Gap,
            );
            for i in 0..20 {
                mesh.disc(
                    x - 7.6 + i as f32 * 0.8,
                    -h * 0.5 + if two { 3.1 } else { 6.1 },
                    7.15,
                    0.21,
                    0.08,
                    Key,
                );
            }
        }
        mesh.edge_details(h * 0.5, edge, two);
        mesh.rear(edge, h * 0.5, two);
        mesh
    }
}
#[test]
fn both_models_have_complete_buffers() {
    for generation in [Generation::Switch, Generation::Two] {
        let m = Mesh::console(generation);
        assert!(m.indices.len() > 50_000);
        assert!(m.indices.len().is_multiple_of(3));
        assert!(m.indices.iter().all(|&i| (i as usize) < m.vertices.len()));
        assert!(
            m.vertices.iter().all(|v| Vec3::from(v.pos).is_finite()
                && (Vec3::from(v.normal).length() - 1.).abs() < 0.001)
        );
        let width = 2. * m.vertices.iter().map(|v| v.pos[0]).fold(0., f32::max);
        assert!((width - generation.dimensions().0).abs() < 0.5);
    }
}

#[test]
fn joy_two_release_is_a_mirrored_horizontal_lever() {
    let levers = [-1., 1.].map(|side| {
        let mut mesh = Mesh {
            side,
            ..Mesh::default()
        };
        mesh.joy_two_release(side);
        let body = mesh
            .vertices
            .into_iter()
            .filter(|v| v.material == Key as u8 as f32 || v.material == Button as u8 as f32)
            .collect::<Vec<_>>();
        let span = |axis: usize, z: f32| {
            let (min, max) = body
                .iter()
                .filter(|v| v.pos[2] <= z)
                .map(|v| v.pos[axis])
                .fold((f32::INFINITY, f32::NEG_INFINITY), |(lo, hi), n| {
                    (lo.min(n), hi.max(n))
                });
            max - min
        };
        assert!((8.6..8.9).contains(&span(0, 0.)));
        assert!((7.8..8.1).contains(&span(1, 0.)));
        assert!((8.5..8.9).contains(&span(0, -12.6)));
        assert!(
            body.iter()
                .all(|v| v.side == side && (103.0..=117.).contains(&(side * v.pos[0])))
        );
        body
    });
    assert_eq!(levers[0].len(), levers[1].len());
    let reflect = vec3(-1., 1., 1.);
    for (left, right) in levers[0].iter().zip(&levers[1]) {
        assert_eq!(Vec3::from(left.pos) * reflect, Vec3::from(right.pos));
        assert!((Vec3::from(left.normal) * reflect - Vec3::from(right.normal)).length() < 0.001);
    }
}

#[test]
fn joy_two_trigger_tapers_to_the_outer_lip() {
    for side in [-1., 1.] {
        let mut mesh = Mesh {
            side,
            ..Mesh::default()
        };
        mesh.joy_two_body(side);
        let cap = mesh.vertices.iter().filter(|v| {
            v.material != Shell as u8 as f32 && v.pos[2] < -11. && v.pos[0].abs() > 119.
        });
        // The paddle broadens over the corner. Its lower tip should
        // only touch the outermost eleven millimetres of the shoulder.
        assert!(cap.clone().any(|v| v.pos[1] > 46. && v.pos[1] < 49.));
        let tip = cap.filter(|v| v.pos[1] < 33.).collect::<Vec<_>>();
        assert!(!tip.is_empty());
        assert!(tip.iter().all(|v| v.pos[0].abs() > 125. && v.side == side));
    }
}

#[test]
fn joy_two_housing_blends_around_the_release() {
    for side in [-1., 1.] {
        let surface = |u: f32, y: f32| Mesh::joy_two_relief(vec3(side * (101. + u), y, -6.95));
        // The outer crest stands proud of the back. Its bottom scallop
        // falls toward the side, clearing the flat Nintendo label below.
        assert!((9.1..9.9).contains(&surface(17., 37.)));
        // Nintendo's attachment view puts the pod 3 mm proud at this height.
        assert!((2.5..3.8).contains(&surface(16., 30.)) && surface(6., 30.) < 0.5);
        assert!(surface(1., 39.) < 0.5);
        assert!(surface(16., 23.) == 0.);
        let mut mesh = Mesh {
            side,
            ..Default::default()
        };
        mesh.joy_two_body(side);
        let band = mesh.vertices.iter().filter(|v| {
            v.material == Shell as u8 as f32
                && (116.0..125.).contains(&v.pos[0].abs())
                && (27.0..33.).contains(&v.pos[1])
                && v.pos[2] < -7.5
        });
        // Mesh normals must follow the ramp instead of remaining flat.
        assert!(band.clone().count() > 10);
        assert!(
            band.into_iter()
                .any(|v| v.normal[1] < -0.35 && v.normal[2] < -0.7)
        );
    }
}

#[test]
fn switch_two_top_roll_meets_back_and_deck_tangentially() {
    let mut m = Mesh::default();
    m.tablet_shell(100.83, 116., true);
    for i in 0..=24 {
        let theta = i as f32 * FRAC_PI_2 / 24.;
        let n = vec3(0., theta.cos(), -theta.sin());
        let p = vec3(100.83 - 0.92, 58. - TOP_RADIUS, -DECK_CENTER) + TOP_RADIUS * n;
        for side in [-1., 1.] {
            let q = p * vec3(side, 1., 1.);
            assert!(
                m.vertices
                    .iter()
                    .any(|v| Vec3::from(v.pos).distance(q) < 0.001
                        && Vec3::from(v.normal).dot(n) > 0.9999)
            );
        }
        let (a, b) = Mesh::top_point(0., DECK_CENTER + TOP_RADIUS * theta, 0.);
        let deck = Quat::from_rotation_x(-FRAC_PI_2);
        assert!((deck * b).distance(n) < 0.001);
        assert!((deck * a + Vec3::Y * 58.).distance(p * vec3(0., 1., 1.)) < 0.001);
    }
}
