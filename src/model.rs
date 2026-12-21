//! Dimensions in millimetres. +Z faces the player. All moving parts share the
//! same origin so that both the real and reflected passes can use one mesh.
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
            self.indices
                .extend([a + i, a + j, b + j, b + j, b + i, a + i]);
        }
    }
    // Independent corner radii allow each Joy-Con to have a straight inner
    // edge. Rings follow a quarter circle in depth for continuous highlights.
    fn slab(&mut self, center: [f32; 3], size: [f32; 3], radii: [f32; 4], bevel: f32, m: Finish) {
        let c = Vec3::from(center);
        let [w, h, t] = size.map(|x| x * 0.5);
        let b = bevel.min(w).min(h).min(t);
        let radius = radii.iter().copied().fold(0., f32::max);
        let steps = if radius > 9. {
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
        let r = if two { 9.01 } else { 7.65 };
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
        let count = border.len();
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
            for (i, &p) in border.iter().enumerate() {
                let prev = border[(i + count - 1) % count];
                let next = border[(i + 1) % count];
                let d = -side
                    * ((p - prev).normalize() + (next - p).normalize())
                        .normalize()
                        .perp();
                let bend = ((p.x.abs() - 102.) * 0.53).clamp(0.31, 6.8);
                let xy = p - d * bend * (1. - a.cos());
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
                let c = self.vertex(
                    vec3(side * 114., 0., z),
                    Vec3::Z * z.signum(),
                    Shell,
                    Vec2::ZERO,
                );
                for j in 0..count as u32 {
                    self.indices
                        .extend([c, start + j, start + (j + 1) % count as u32]);
                }
            }
            last = Some(start);
        }
        // Form each shoulder as swept rounded sections along the top outline.
        let mut previous = None;
        let anchor = vec2(4.74, 29.1);
        for &(travel, z, nx, nz, material) in &[
            (0., -6.79, 0., -1., Shell),
            (0.16, -8.6, 0.49, -0.88, Shell),
            (0.29, -10.38, 0.52, -0.83, Shell),
            (0.46, -11.89, 0.21, -0.96, Shell),
            (0.58, -12.21, 0.06, -1., Shell),
            (0.63, -12.22, 0., -1., Shell),
            (0.645, -12.85, -0.92, -0.38, Key),
            (0.675, -13.56, -0.52, -0.83, Key),
            (0.718, -13.92, -0.18, -1., Button),
            (0.79, -14., 0., -1., Key),
            (0.90, -13.34, 0.50, -0.88, Key),
            (0.956, -12.13, 0.88, -0.48, Key),
            (0.98, -10.47, 1., 0., Key),
            (0.987, -7.24, 1., 0., Key),
            (0.972, -6.38, 0.85, 0.42, Key),
            (0.961, -5.94, 0.19, 0.99, Gap),
            (0.982, -5.72, 0.87, -0.45, Button),
            (0.996, -4.76, 1., 0., Button),
            (1., -2.52, 1., 0., Key),
            (0.993, -1.78, 0.94, 0.4, Key),
            (0.943, -0.82, 0.08, 1., Key),
        ] {
            let start = self.vertices.len() as u32;
            for (u, v) in [(34.7, 29.85)]
                .into_iter()
                .chain(UPPER[10..24].iter().copied())
                .chain([(4.82, 57.68)])
            {
                let p = anchor.lerp(vec2(u, v), travel);
                let dir = (vec2(u, v) - anchor).normalize();
                self.vertex(
                    point(p.x, p.y).extend(z),
                    vec3(side * dir.x * nx, dir.y * nx, nz).normalize(),
                    material,
                    Vec2::ZERO,
                );
            }
            if let Some(old) = previous {
                for j in 0..15 {
                    let mut prev = [old + j, old + j + 1];
                    for index in &mut prev {
                        let mut vertex = self.vertices[*index as usize];
                        if vertex.material != material as u8 as f32 {
                            vertex.material = material as u8 as f32;
                            *index = self.vertices.len() as u32;
                            self.vertices.push(vertex);
                        }
                    }
                    self.indices.extend([
                        prev[0],
                        prev[1],
                        start + j + 1,
                        start + j + 1,
                        start + j,
                        prev[0],
                    ]);
                }
                for j in [0, 15] {
                    let p = self.vertices[(start + j) as usize].pos;
                    let c = self.vertex(
                        vec3(p[0], p[1], -3.3),
                        if j == 0 {
                            Vec3::NEG_Y
                        } else {
                            Vec3::X * (-side)
                        },
                        Key,
                        Vec2::ZERO,
                    );
                    self.indices.extend([old + j, start + j, c]);
                }
            }
            previous = Some(start);
        }
        // Magnetic tongue and the two recessed mouse feet on the inboard surface.
        self.origin = vec3(101. * side, 0., 0.);
        self.basis = Quat::from_rotation_y(-side * FRAC_PI_2);
        self.block([0., 0., 0.23], [12.74, 105., 0.99], 5.83, 0.43, Key);
        self.block([0., 0., 2.52], [9.15, 102.0, 5.56], 4.5, 1.5, Accent);
        self.block([0., 0., 5.36], [5.16, 16.7, 0.33], 2., 0.16, Gap);
        for sign in [-1., 1.] {
            self.block(
                [0., sign * 24.1, 5.64],
                [5.53, 20., 1.02],
                2.65,
                0.5,
                Accent,
            );
            self.tube(vec3(0., sign * 43., 5.4), 3.05, 0.14, Key);
            self.disc(0., sign * 12.12, 5.4, 1.62, 0.33, Key);
        }
        self.origin = Vec3::ZERO;
        self.basis = Quat::IDENTITY;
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
        let latch = side * (edge + 9.14);
        if two {
            let shape = if side > 0. {
                [4.1, 0.84, 0.84, 4.1]
            } else {
                [0.84, 4.1, 4.1, 0.84]
            };
            self.slab([latch, 39., -11.63], [10.17, 8.46, 1.08], shape, 0.44, Gap);
            self.slab([latch, 39., -12.35], [9.4, 7.86, 2.5], shape, 1.13, Key);
        } else {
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
        let upper = if two { 27.94 } else { 26.4 };
        let lower = if two { -1.25 } else { -4.2 };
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
                self.glyph(c, ch, 1.8, 0.43, Print)
            }
        }
        let menu = side * (edge + 5.98 * fac);
        let top = if two { 44.12 } else { h / 2. - 12.0 * fac };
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
        let hy = if two { -21.94 } else { -21.1 };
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
                self.block([hx, hy - 12.0, 7.38], [6.64, 6.64, 1.15], 0.78, 0.41, Gap);
                self.block([hx, hy - 12.0, 8.02], [6.13, 6.13, 0.82], 0.6, 0.38, Button);
                self.glyph(vec3(hx, hy - 12.0, 8.52), 'C', 1.44, 0.61, Gap);
            }
        }
        self.side = 0.;
    }
    fn edge_details(&mut self, half: f32, edge: f32, two: bool) {
        for sign in [-1., 1.] {
            self.origin = vec3(0., sign * half, 0.);
            self.basis = Quat::from_rotation_x(-sign * FRAC_PI_2);
            let usb = if sign > 0. { 38.5 } else { 0. };
            if sign < 0. || two {
                self.block([usb, 0., 0.08], [9.6, 3.7, 0.43], 1.8, 0.2, Metal);
                self.block([usb, 0., 0.31], [8.93, 3.11, 0.17], 1.5, 0.06, Gap);
                self.block([usb, 0., 0.42], [6.43, 0.75, 0.19], 0.37, 0.08, Port);
            }
            if sign > 0. {
                if two {
                    for x in [-12.3, 4.5, 21.3] {
                        self.block([x, 0., 0.1], [15.22, 5.62, 0.39], 2.63, 0.14, Gap);
                        for i in -6..=6 {
                            self.block(
                                [x + i as f32, 0., 0.3],
                                [0.29, 4.42, 0.18],
                                0.12,
                                0.06,
                                Key,
                            );
                        }
                    }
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
                self.disc(edge - 49., 0., 0.18, 2.15, 0.4, Gap);
                self.block([edge - 31., -0.3, 0.2], [26., 9.5, 0.58], 1.6, 0.23, Gap);
                self.block([edge - 31., -0.3, 0.52], [25., 8.7, 0.59], 1.4, 0.17, Body);
                if two {
                    self.block(
                        [edge - 31., -0.3, 4.4],
                        [24.2, 2.1, 7.34],
                        0.64,
                        0.43,
                        Lower,
                    );
                    self.block([edge - 31., -0.3, 8.44], [25., 8.7, 1.34], 1.4, 0.39, Lid);
                }
                self.block([-edge + 33., 0., 0.43], [18., 3.45, 1.03], 1.7, 0.47, Key);
                self.disc(-edge + 18., 0., 0.45, 2.76, 1.03, Key);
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
                    let shape = if side > 0. {
                        [0., 0., 0., 9.8]
                    } else {
                        [0., 0., 9.8, 0.]
                    };
                    self.slab(
                        [side * 85.5, -50.52, z],
                        [11. + 2. * extra, 11.6 + 2. * extra, 0.16],
                        shape,
                        0.,
                        m,
                    );
                }
                self.block(
                    [0., -50.52, z],
                    [161. + extra, 11.6 + 2. * extra, 0.16],
                    0.,
                    0.,
                    m,
                );
            }
            for x in [-98., 98.] {
                self.block([x, -54.63, 7.12], [2.14, 5.32, 1.06], 1., 0.5, Key);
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
        mesh.block([0., 0., -0.6], [edge * 2., h, 12.7], 2.15, 1.95, Body);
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
