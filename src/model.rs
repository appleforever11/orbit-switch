//! Dimensions in millimetres. +Z faces the player. All moving parts share the
//! same origin so that both the real and reflected passes can use one mesh.
mod joy_rail;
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
            self.turned(
                x,
                y,
                &[
                    (9.73, 6.88),
                    (9.56, 7.33),
                    (9.23, 7.68),
                    (8.42, 7.75),
                    (7.97, 7.53),
                    (0., 7.50),
                ],
                Accent,
            );
            self.turned(
                x,
                y,
                &[
                    (7.93, 7.39),
                    (7.14, 7.87),
                    (5.04, 8.96),
                    (3.95, 10.45),
                    (4.25, 11.86),
                    (0., 12.),
                ],
                Rubber,
            );
            self.turned(
                x,
                y,
                &[
                    (0., 11.39),
                    (7.15, 11.63),
                    (8.35, 11.84),
                    (8.78, 12.28),
                    (8.79, 12.88),
                    (8.49, 13.42),
                    (7.63, 13.81),
                    (6.62, 13.94),
                    (5.97, 13.77),
                    (5.84, 13.55),
                    (5.71, 13.46),
                    (5.57, 13.47),
                    (5.47, 13.56),
                    (5.39, 13.72),
                    (5.25, 13.91),
                    (5.04, 14.07),
                    (4.68, 14.22),
                    (4.19, 14.35),
                    (3.58, 14.48),
                    (2.81, 14.60),
                    (1.9, 14.70),
                    (0.94, 14.76),
                    (0., 14.78),
                ],
                Rubber,
            );
            self.tube(vec3(x, y, 13.48), 5.67, 0.09, Key);
            for i in 0..4 {
                let u = Vec2::from_angle(i as f32 * FRAC_PI_2).extend(0.);
                self.stroke(
                    vec3(x, y, 13.94) + u * 5.91,
                    vec3(x, y, 13.94) + u * 7.49,
                    0.155,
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
    // Rear shell relief below the Switch 2 shoulder, in millimetres.
    // The scallop reaches farther down the outer grip, curls around the
    // release pivot, then flattens toward the tablet seam and lower panel.
    fn joy_two_relief(p: Vec3, lever: bool) -> f32 {
        let ease = |v: f32| {
            let t = v.clamp(0., 1.);
            t * t * (3. - 2. * t)
        };
        let u = p.x.abs() - 101.;
        // Sweep the bottom of the housing up gently as it rolls into
        // the outside edge, so its highlight does not end in a straight ledge.
        let lower = 23.4 + 11.7 * (1. - ease(u / 17.)) + 3.3 * ease((u - 18.) / 18.);
        let foot = ease((p.y - lower) / 12.35);
        let crown = (0.10 + 0.90 * ease(u / 16.8)) * (1. - 0.20 * ease((u - 18.) / 17.));
        let lift = (4.54 - 1.18 * ease((p.y - 36.5) / 9.5)) * foot * crown;
        // Pull the pivot and its socket up together. Keep the cap level
        // and taper the sidewalls onto the raised housing.
        if lever {
            lift * ((p.z + 12.64) / 5.35).clamp(0., 1.)
        } else {
            lift * ease(-p.z / 6.95)
        }
    }

    fn raise_joy_two_surface(vertices: &mut [Vertex], lever: bool) {
        for v in vertices {
            let p = Vec3::from(v.pos);
            if p.y < 23.3 || p.z >= 0. {
                continue;
            }
            let z = Self::joy_two_relief(p, lever);
            if z == 0. {
                continue;
            }
            // Apply the inverse transpose of the displacement's Jacobian
            // so highlights sweep smoothly across the back and curved rim.
            let slope = |axis: Vec3| {
                (Self::joy_two_relief(p + axis * 0.025, lever)
                    - Self::joy_two_relief(p - axis * 0.025, lever))
                    / 0.05
            };
            let n = Vec3::from(v.normal);
            let nz = n.z / (1. - slope(Vec3::Z));
            v.normal = vec3(n.x + nz * slope(Vec3::X), n.y + nz * slope(Vec3::Y), nz)
                .normalize()
                .into();
            v.pos[2] -= z;
        }
    }

    fn joy_two_body(&mut self, side: f32) {
        // Samples from the Nintendo controller views. Linear units are 8 px/mm.
        const UPPER: [(f32, f32); 26] = [
            (34.94, 0.00),
            (34.94, 3.88),
            (34.94, 7.75),
            (34.94, 11.25),
            (34.94, 14.62),
            (34.94, 17.88),
            (34.94, 21.00),
            (34.81, 24.00),
            (34.69, 27.00),
            (34.31, 30.00),
            (34.81, 33.25),
            (34.19, 36.50),
            (33.31, 39.50),
            (32.19, 42.62),
            (30.69, 45.50),
            (28.81, 48.12),
            (26.56, 50.50),
            (23.94, 52.62),
            (21.19, 54.25),
            (18.19, 55.62),
            (15.19, 56.50),
            (12.06, 57.12),
            (9.06, 57.62),
            (5.94, 57.75),
            (2.94, 56.88),
            (0.06, 56.62),
        ];
        const LOWER: [(f32, f32); 26] = [
            (34.94, -0.00),
            (34.94, 3.88),
            (34.94, 7.75),
            (34.94, 11.25),
            (34.94, 14.62),
            (34.94, 17.88),
            (34.94, 21.00),
            (34.81, 24.00),
            (34.81, 27.00),
            (34.56, 30.12),
            (34.19, 33.12),
            (33.56, 36.25),
            (32.81, 39.25),
            (31.69, 42.25),
            (30.31, 45.12),
            (28.44, 47.88),
            (26.31, 50.25),
            (23.81, 52.38),
            (21.06, 54.00),
            (18.19, 55.38),
            (15.06, 56.38),
            (12.06, 57.12),
            (9.06, 57.62),
            (5.94, 57.88),
            (2.94, 57.88),
            (0.06, 57.75),
        ];
        let point = |x: f32, y: f32| vec2(side * (101. + x), y);
        let mut border = vec![
            point(0.02, -56.74),
            point(0.08, -57.43),
            point(0.46, -57.72),
        ];
        for &(x, y) in LOWER[1..25].iter().rev() {
            border.push(point(x, -y));
        }
        for (i, &(x, y)) in UPPER.iter().take(25).enumerate() {
            // The narrow outer strip at the shoulder belongs to L/R.
            let inset = if i >= 10 { 0.91 } else { 0. };
            border.push(point(x - inset, y - inset));
        }
        border.extend([point(0.8, 56.66), point(0.26, 56.51), point(0.02, 56.14)]);
        // Subdivide the straight seam too, otherwise the release housing
        // would span a single triangle from the top to the bottom.
        for y in (22..56).rev().step_by(2) {
            border.push(point(0.02, y as f32));
        }
        let first_shell = self.vertices.len();
        // Resolve the changing curvature below ZL/ZR at roughly 1 mm
        // spacing. Interpolate the edge offset too so every ring shares
        // the same rim and the flat front keeps its original silhouette.
        let count = border.len();
        let edge = |i: usize| {
            let p = border[i];
            let prev = border[(i + count - 1) % count];
            let next = border[(i + 1) % count];
            let d = -side
                * ((p - prev).normalize() + (next - p).normalize())
                    .normalize()
                    .perp();
            (p, d, d * ((p.x.abs() - 102.) * 0.53).clamp(0.31, 6.8))
        };
        let mut rim = Vec::with_capacity(count * 2);
        for i in 0..count {
            let (p, d, bend) = edge(i);
            let (q, e, end) = edge((i + 1) % count);
            let divisions = if p.y.min(q.y) >= 21. {
                p.distance(q).ceil() as usize
            } else {
                1
            };
            for j in 0..divisions {
                let t = j as f32 / divisions as f32;
                rim.push((p.lerp(q, t), d.lerp(e, t).normalize(), bend.lerp(end, t)));
            }
        }
        let count = rim.len();
        let mut last = None;
        for (z, a) in [
            (-6.95, -1.57_f32),
            (-6.74, -1.33),
            (-6.41, -1.13),
            (-5.75, -0.91),
            (-4.61, -0.66),
            (-3.12, -0.38),
            (-0.88, -0.11),
            (0., 0.),
            (1.9, 0.18),
            (3.73, 0.36),
            (5.07, 0.62),
            (5.97, 0.84),
            (6.56, 1.12),
            (6.86, 1.36),
            (6.94, 1.57),
        ] {
            let start = self.vertices.len() as u32;
            for &(p, d, bend) in &rim {
                let xy = p - bend * (1. - a.cos());
                self.vertex(
                    xy.extend(z),
                    (d * a.cos()).extend(a.sin()),
                    Shell,
                    Vec2::ZERO,
                );
            }
            if let Some(old) = last {
                self.join(old, start, count as u32);
            }
            if a.abs() > 1.56 {
                let center = vec3(side * 114., 0., z);
                let normal = Vec3::Z * z.signum();
                let c = self.vertex(center, normal, Shell, Vec2::ZERO);
                let mut ring = start;
                // Concentric rings share the existing rim exactly. Keep the
                // front and the flat inner part of the rear as single fans.
                if z < 0. {
                    for step in (24..64).rev() {
                        let next = self.vertices.len() as u32;
                        for j in 0..count {
                            let outer = Vec3::from(self.vertices[start as usize + j].pos);
                            self.vertex(
                                center.lerp(outer, step as f32 / 64.),
                                normal,
                                Shell,
                                Vec2::ZERO,
                            );
                        }
                        self.join(ring, next, count as u32);
                        ring = next;
                    }
                }
                for j in 0..count as u32 {
                    self.indices
                        .extend([c, ring + j, ring + (j + 1) % count as u32]);
                }
            }
            last = Some(start);
        }
        Self::raise_joy_two_surface(&mut self.vertices[first_shell..], false);
        self.joy_two_shoulder(side);
        let first_lever = self.vertices.len();
        self.joy_two_release(side);
        Self::raise_joy_two_surface(&mut self.vertices[first_lever..], true);
        self.rail(side);
    }
    // On Joy-Con 2 the trigger is a paddle with a rolled lip along its
    // outside edge. Its inside edge turns inward above the release, then
    // narrows to a thin flange around the side. Coordinates are mm from
    // the magnetic seam, sampled in the same order as the upper outline.
    fn joy_two_shoulder(&mut self, side: f32) {
        const INNER: [(f32, f32); 16] = [
            (31.1, 29.85),
            (31.3, 32.9),
            (30.6, 35.8),
            (29.4, 38.3),
            (27.7, 40.6),
            (25.6, 42.4),
            (23.3, 43.75),
            (20.5, 45.45),
            (17.2, 46.28),
            (14.2, 46.77),
            (11.45, 47.18),
            (9.6, 48.32),
            (8.66, 50.18),
            (7.79, 53.35),
            (6.33, 55.61),
            (4.82, 56.16),
        ];
        // Measured from the handheld CAD mesh. Fit an arc analytically
        // rather than joining a polygonal shell outline to the trigger.
        // Bumper radius 28.9, tangent at (107, 57.9) in tablet coordinates.
        // The adjacent trigger follows a 28.0 radius with a higher centre.
        let arc = |u: f32, trigger: bool| {
            let (cx, cy, r) = if trigger {
                (6.5, 29.7, 28.0)
            } else {
                (6., 29., 28.9)
            };
            vec2(cx, cy) + Vec2::from_angle(u * FRAC_PI_2) * r
        };
        // Cubic interpolation keeps the ends smooth while preserving
        // the inflection at the narrow, inboard end of each paddle.
        const LAST: usize = 120;
        let sample = |points: &[(f32, f32); 16], j: usize| {
            let k = (j / 8).min(14);
            let t = (j - k * 8) as f32 * 0.125;
            let a = Vec2::from(points[k.saturating_sub(1)]);
            let b = Vec2::from(points[k]);
            let c = Vec2::from(points[k + 1]);
            let d = Vec2::from(points[(k + 2).min(15)]);
            b + 0.5
                * t
                * (c - a + t * (2. * a - 5. * b + 4. * c - d + t * (-a + 3. * b - 3. * c + d)))
        };
        // The first rings blend into the grip. A dark seam separates the
        // sloping trigger cap from the grip and a second one divides ZL/ZR
        // from L/R. The two raised surfaces have separate rolled edges.
        let section = [
            (-1.0, -6.65, Shell),
            (-0.85, -7.02, Shell),
            (-0.61, -7.72, Shell),
            (-0.28, -9.66, Shell),
            (-0.10, -10.48, Shell),
            (0.0, -10.68, Shell),
            (0.015, -10.54, Gap),
            (0.055, -10.55, Gap),
            (0.067, -11.25, Key),
            (0.105, -12.21, Button),
            (0.18, -12.91, Button),
            (0.29, -13.48, Key),
            (0.48, -13.93, Key),
            (0.68, -13.91, Key),
            (0.81, -13.44, Key),
            (0.89, -12.52, Key),
            (0.937, -11.18, Key),
            (0.954, -8.2, Key),
            (0.957, -6.5, Key),
            (0.951, -5.86, Key),
            (0.934, -5.52, Key),
            (0.912, -5.36, Gap),
            (0.923, -5.13, Gap),
            (0.974, -5.02, Button),
            (0.986, -4.88, Button),
            (0.994, -4.55, Button),
            (0.999, -4.18, Button),
            (1., -3.65, Button),
            (1., -3.10, Button),
            (1., -2.62, Button),
            (0.998, -2.15, Button),
            (0.991, -1.78, Button),
            (0.983, -1.47, Button),
            (0.97, -1.23, Button),
            (0.953, -1.08, Button),
            (0.928, -0.99, Button),
            (0.87, -0.91, Key),
        ];
        let mut strips = Vec::with_capacity(LAST + 1);
        for j in 0..=LAST {
            let a = sample(&INNER, j);
            let u = j as f32 / LAST as f32;
            let bumper = arc(u, false);
            let paddle = arc(u, true);
            // Start the ramp outside the release socket. A wider skirt
            // here would bury the outboard, rounded end of the lever.
            let base = a.lerp(vec2(4.82, 29.85), 0.135);
            let edge = (j.min(LAST - j) as f32 / 18.).min(1.);
            strips.push(section.map(|(f, z, _)| {
                let blend = ((-z - 5.18) / 1.4_f32).clamp(0., 1.);
                let mut b = bumper.lerp(paddle, blend);
                b.x -= 1.38 * u.powi(14);
                let xy = if f < 0. {
                    a.lerp(base, -f)
                } else {
                    a.lerp(b, f)
                };
                // The tip rolls into the side rather than ending in a fin.
                let relief = if z < -6.65 {
                    (-z - 6.65) * 0.24 * (1. - edge).powi(2)
                } else {
                    0.
                };
                // Broad rear paddle, narrower as it wraps down the outer shoulder.
                let trigger = ((-z - 6.65) / 7.28_f32).clamp(0., 1.);
                let crest = (1. - ((xy.x - 14.) / 19.).powi(2)).clamp(0., 1.);
                let dz = if z > -5.37 {
                    3.28 * ((z + 5.37) / 4.46_f32).clamp(0., 1.)
                } else {
                    -2.22 * trigger * crest * edge
                };
                let depth = z + relief + dz;
                let tip = (1. - (LAST - j) as f32 / 34.).max(0.).powi(2);
                let roll = if z > -5.37 {
                    let cross = ((depth + 1.50) / 3.95).clamp(-1., 1.);
                    3.25 * (1. - (1. - cross * cross).sqrt()) - 1.35
                } else {
                    1.54 + 2.15 * trigger.powi(3)
                };
                // Round the paddle at the outer end and ease the bumper into the shell.
                let outer = ((xy.x - 19.) / 16.).clamp(0., 1.);
                let bow = if z > -5.37 {
                    0.32 * (1. - ((depth + 1.5) / 4.).powi(2))
                } else {
                    0.
                };
                vec3(
                    side * (101. + xy.x + roll * tip - outer.powi(2) * trigger * 2.3),
                    xy.y + bow - 0.85 * tip,
                    depth + outer.powi(2) * trigger * 1.85,
                )
            }));
        }
        let last = section.len() - 1;
        let mut previous: Option<u32> = None;
        for (k, &(_, _, material)) in section.iter().enumerate() {
            let start = self.vertices.len() as u32;
            for (j, row) in strips.iter().enumerate() {
                let tangent = strips[(j + 1).min(LAST)][k] - strips[j.saturating_sub(1)][k];
                let slope = row[(k + 1).min(last)] - row[k.saturating_sub(1)];
                let normal = (tangent.cross(slope) * side)
                    .try_normalize()
                    .unwrap_or(Vec3::NEG_Z);
                self.vertex(row[k], normal, material, Vec2::ZERO);
            }
            if let Some(prev) = previous {
                // Flat material attributes may not cross the seam.
                let prev = if section[k - 1].2 as u8 != material as u8 {
                    let dup = self.vertices.len() as u32;
                    for j in 0..=LAST {
                        let mut v = self.vertices[prev as usize + j];
                        v.material = material as u8 as f32;
                        self.vertices.push(v);
                    }
                    dup
                } else {
                    prev
                };
                for j in 0..LAST as u32 {
                    let (a, b) = (prev + j, start + j);
                    self.indices.extend([a, a + 1, b + 1, b + 1, b, a]);
                }
            }
            previous = Some(start);
        }
        // A short return follows each shoulder contour into the shell.
        // A fan spanning the two caps would cut across the recessed seam.
        for (j, normal, into) in [
            (0, Vec3::NEG_Y, -side * Vec3::X),
            (LAST, -side * Vec3::X, Vec3::NEG_Y),
        ] {
            for k in 0..last {
                let a = strips[j][k];
                let b = strips[j][k + 1];
                let n = (b - a).cross(into).try_normalize().unwrap_or(normal);
                let n = if n.dot(normal) < 0. { -n } else { n };
                let start = self.vertices.len() as u32;
                let tuck = |v: Vec3| {
                    // The inner end rolls forward and seats against the grip.
                    // Pull it into the wall instead of extending past the rim.
                    if j == LAST {
                        vec3(v.x - side * 0.12, v.y.min(55.8) - 0.23, v.z.max(-6.42))
                    } else {
                        v + into * 1.2
                    }
                };
                for v in [a, b, tuck(b), tuck(a)] {
                    self.vertex(
                        v,
                        n,
                        if matches!(section[k].2, Gap) {
                            Gap
                        } else {
                            Key
                        },
                        Vec2::ZERO,
                    );
                }
                self.indices
                    .extend([start, start + 1, start + 2, start, start + 2, start + 3]);
            }
        }
    }

    // The small eject lever has a rounded outboard pivot and a short flat
    // inboard thumb pad. Loft D-shaped rings toward the pad instead of
    // extruding the full footprint straight back from the grip.
    fn joy_two_release(&mut self, side: f32) {
        let center = 40.8;
        // z, inboard edge, outboard edge, half-height
        let levels = [
            (-6.55, 2.04, 15.96, 4.32),
            (-7.12, 2.04, 15.96, 4.32),
            (-7.19, 2.34, 15.60, 4.03),
            (-7.28, 2.34, 15.58, 4.0),
            (-7.75, 2.29, 15.24, 4.03),
            (-8.31, 2.28, 14.91, 4.05),
            (-9.24, 2.28, 14.38, 4.06),
            (-10.19, 2.28, 13.41, 4.02),
            (-11.32, 2.28, 12.10, 3.97),
            (-11.99, 2.31, 11.35, 3.91),
            (-12.37, 2.41, 10.91, 3.8),
            (-12.51, 2.49, 10.64, 3.71),
            (-12.61, 2.61, 10.31, 3.61),
            (-12.68, 2.74, 10.25, 3.51),
            (-12.72, 2.89, 10.09, 3.41),
            (-12.75, 3.12, 9.78, 3.26),
            (-12.77, 3.34, 9.57, 3.08),
        ];
        const STEPS: usize = 18;
        const COUNT: usize = 4 * (STEPS + 1);
        let rings = levels.map(|(z, lo, hi, h): (f32, f32, f32, f32)| {
            std::array::from_fn::<_, COUNT, _>(|idx| {
                let corner = idx / (STEPS + 1);
                let outer = matches!(corner, 0 | 3);
                let r = if outer {
                    (h - 0.06).min((hi - lo) * 0.64)
                } else {
                    0.66
                };
                let dx = if outer { hi - r } else { lo + r };
                let dy = (h - r) * if corner < 2 { 1. } else { -1. };
                let d = Vec2::from_angle(
                    (corner as f32 + (idx % (STEPS + 1)) as f32 / STEPS as f32) * FRAC_PI_2,
                );
                vec3(side * (101. + dx + r * d.x), center + dy + r * d.y, z)
            })
        });
        let last = rings.len() - 1;
        for (k, row) in rings.iter().enumerate() {
            let start = self.vertices.len() as u32;
            for (j, &p) in row.iter().enumerate() {
                let t = row[(j + 1) % COUNT] - row[(j + COUNT - 1) % COUNT];
                let slope = rings[(k + 1).min(last)][j] - rings[k.saturating_sub(1)][j];
                let normal = if k == last {
                    Vec3::NEG_Z
                } else {
                    (slope.cross(t) * side).normalize()
                };
                self.vertex(
                    p,
                    normal,
                    if k < 3 {
                        Gap
                    } else if k >= last - 4 {
                        Button
                    } else {
                        Key
                    },
                    Vec2::ZERO,
                );
            }
            if k > 0 {
                self.join(start - COUNT as u32, start, COUNT as u32);
            }
            if k == last {
                let mid = self.vertex(
                    vec3(side * 106.55, center, levels[k].0 - 0.035),
                    Vec3::NEG_Z,
                    Button,
                    Vec2::ZERO,
                );
                for j in 0..COUNT as u32 {
                    self.indices
                        .extend([mid, start + j, start + (j + 1) % COUNT as u32]);
                }
            }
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
        let cy = if left { lower } else { upper };
        let rad = if two { 4.00 } else { 3.58 };
        for (i, ch) in ['A', 'X', 'Y', 'B'].into_iter().enumerate() {
            let angle = i as f32 * FRAC_PI_2;
            let d = Vec2::from_angle(angle);
            let p = vec2(bx, cy) + d * (8.5 * fac);
            self.disc(p.x, p.y, 6.97, rad + 0.46, 0.42, Gap);
            self.turned(
                p.x,
                p.y,
                &[
                    (rad, 6.92),
                    (rad, 8.12),
                    (rad - 0.11, 8.44),
                    (rad - 0.37, 8.78),
                    (rad - 0.82, 9.01),
                    (rad - 1.55, 9.15),
                    (0., 9.19),
                ],
                Button,
            );
            let c = p.extend(9.23);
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
        let top = if two { 46.28 } else { h / 2. - 12.0 * fac };
        for (z, sz, m) in [(7.01, 2.08, Gap), (7.48, 1.56, Button)] {
            self.block([menu, top, z], [6.04, sz, 1.56], 0.42, 0.27, m);
            if !left {
                self.block([menu, top, z], [sz, 6.04, 1.55], 0.42, 0.27, m)
            }
        }
        let hx = if two {
            110.35 * side
        } else {
            x - side * 4.45 * fac
        };
        let hy = if two { -20.64 } else { -21.1 };
        if left {
            self.block([hx, hy, 7.22], [6.65, 6.65, 1.04], 0.85, 0.32, Gap);
            self.block([hx, hy, 7.93], [6.12, 6.12, 0.82], 0.64, 0.28, Button);
            self.disc(hx, hy, 8.41, 2.02, 0.1, Rubber);
        } else {
            self.disc(hx, hy, 7.19, 3.96, 1.21, Gap);
            self.disc(hx, hy, 7.74, 3.62, 1.04, if two { Key } else { Metal });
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
            if two {
                self.block([hx, hy - 11.25, 7.38], [6.64, 6.64, 1.15], 0.78, 0.41, Gap);
                self.block(
                    [hx, hy - 11.25, 8.02],
                    [6.13, 6.13, 0.82],
                    0.6,
                    0.38,
                    Button,
                );
                self.glyph(vec3(hx, hy - 11.25, 8.52), 'C', 1.44, 0.61, Gap);
            }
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
                    self.disc(89.1, 0., 0.15, 0.77, 0.35, Gap);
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
                    let x = edge - 31.;
                    self.top_inset([x, 7.8, 0.06], [12.2, 3.0], 1.4, Gap);
                    self.top_inset([x, 7.8, 0.09], [11.8, 2.6], 1.2, Body);
                    self.top_inset([x, 1.8, 0.13], [26., 13.0], 1.45, Gap);
                    self.top_inset([x, 1.8, 0.22], [25.4, 12.42], 1.18, ClosedCover);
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
            // Two vertical arms and the narrow bottom rail. The centre of the
            // U remains the same uninterrupted magnesium back panel.
            for (extra, z, m) in [(0.35, 6.99, Gap), (0., 7.12, Body)] {
                let outer = 91. + extra;
                let inner = 81. - extra;
                for side in [-1., 1.] {
                    let x = side * (inner + outer) * 0.5;
                    self.slab(
                        [x, -21.4, z],
                        [outer - inner, 47.9 + 2. * extra, 0.16],
                        [1.74, 1.74, 0., 0.],
                        0.,
                        m,
                    );
                }
                self.stand_roll(half, extra, z, m);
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
        assert!((13.0..13.6).contains(&span(0, 0.)));
        assert!((7.9..8.3).contains(&span(1, 0.)));
        assert!((7.67..7.73).contains(&span(0, -12.6)));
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
        let cap = mesh
            .vertices
            .iter()
            .filter(|v| v.pos[2] < -11. && v.pos[0].abs() > 119.);
        // The paddle broadens over the corner. Its lower tip should
        // only touch the outermost four millimetres of the shoulder.
        assert!(cap.clone().any(|v| v.pos[1] > 46. && v.pos[1] < 49.));
        let tip = cap.filter(|v| v.pos[1] < 33.).collect::<Vec<_>>();
        assert!(!tip.is_empty());
        assert!(tip.iter().all(|v| v.pos[0].abs() > 131. && v.side == side));
    }
}

#[test]
fn joy_two_housing_blends_around_the_release() {
    for side in [-1., 1.] {
        let surface =
            |u: f32, y: f32| Mesh::joy_two_relief(vec3(side * (101. + u), y, -6.95), false);
        // The outer crest stands proud of the back. Its bottom scallop
        // falls toward the side, clearing the flat Nintendo label below.
        assert!((4.0..4.7).contains(&surface(17., 37.)));
        assert!(surface(16., 30.) > 2. && surface(6., 30.) == 0.);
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
