//! Switch 2 top controls. Local +Y follows the case toward the back.
//! Each key is one curved surface, including the rocker's two channels.
use super::*;

const CENTER: f32 = 0.15;
const POWER: f32 = 17.75;
const VOLUME: f32 = 33.0;

#[derive(Clone, Copy)]
enum TopKey {
    Power,
    Volume,
}

impl TopKey {
    fn half_size(self) -> (f32, f32) {
        match self {
            Self::Power => (3.7, 1.8),
            Self::Volume => (7.9, 1.775),
        }
    }

    fn height(self, x: f32, y: f32) -> f32 {
        let smooth = |v: f32| {
            let t = v.clamp(0., 1.);
            t * t * (3. - 2. * t)
        };
        let (w, r) = self.half_size();
        let d = r - (x.abs() - w + r).max(0.).hypot(y);
        let face = match self {
            // A shallow dish with a raised rolled rim surrounds standby.
            Self::Power => 0.16 + 0.11 * (1. - smooth((d - 0.18) / 0.51)),
            Self::Volume => {
                let u = x.abs();
                let bridge = 1. - smooth((u - 0.48) / 0.34);
                let wing = smooth((u - 0.89) / 0.38);
                0.24 + 0.51 * bridge + 0.28 * wing
            }
        };
        0.045 + (face - 0.045) * smooth(d / 0.32)
    }

    fn surface(self, x0: f32, x: f32, y: f32, raise: f32) -> (Vec3, Vec3) {
        let (p, n) = Mesh::top_point(x0 + x, CENTER + y, self.height(x, y) + raise);
        let dx = (self.height(x + 0.02, y) - self.height(x - 0.02, y)) / 0.04;
        let dy = (self.height(x, y + 0.02) - self.height(x, y - 0.02)) / 0.04;
        (p, (n - Vec3::X * dx - n.cross(Vec3::X) * dy).normalize())
    }

    fn build(self, mesh: &mut Mesh, x0: f32) {
        let (w, r) = self.half_size();
        // The case is continuous below each press fit. Bury the edge of
        // the moving cap in the narrow dark seat so there's no daylight.
        mesh.top_inset(
            [x0, CENTER, 0.075],
            [2. * w + 0.28, 2. * r + 0.28],
            r + 0.14,
            Gap,
        );
        let steps = match self {
            Self::Power => 80,
            Self::Volume => 164,
        };
        const ROWS: u32 = 24;
        let first = mesh.vertices.len() as u32;
        for i in 0..=steps {
            let x = w * (2. * i as f32 / steps as f32 - 1.);
            let tangent = (x.abs() - w + r).max(0.);
            let span = (r * r - tangent * tangent).max(0.).sqrt();
            for j in 0..=ROWS {
                let y = -span * (PI * j as f32 / ROWS as f32).cos();
                let (p, n) = self.surface(x0, x, y, 0.);
                mesh.vertex(p, n, Button, Vec2::ZERO);
                if i > 0 && j > 0 {
                    let a = first + (i - 1) * (ROWS + 1) + j - 1;
                    let b = a + ROWS + 1;
                    mesh.indices.extend([a, b, b + 1, b + 1, a + 1, a]);
                }
            }
        }
        match self {
            Self::Power => {
                // An open ring, with the stem toward the rear edge.
                let first = mesh.vertices.len() as u32;
                for i in 0..=48 {
                    let angle = FRAC_PI_2 + 0.51 + (TAU - 1.02) * i as f32 / 48.;
                    for radius in [0.80, 1.025] {
                        let xy = Vec2::from_angle(angle) * radius - vec2(0., 0.09);
                        let (p, n) = self.surface(x0, xy.x, xy.y, 0.018);
                        mesh.vertex(p, n, Key, Vec2::ZERO);
                    }
                    if i > 0 {
                        let k = first + 2 * (i - 1);
                        mesh.indices.extend([k, k + 1, k + 3, k + 3, k + 2, k]);
                    }
                }
                self.line(mesh, x0, 0., 0.57, 0.235, 1.18);
            }
            Self::Volume => {
                for x in [-5.06, 5.06] {
                    self.line(mesh, x0, x, 0., 1.86, 0.23);
                }
                self.line(mesh, x0, 5.06, 0., 0.23, 1.86);
            }
        }
    }

    // Shallow dark printing follows the bevel instead of piercing it.
    fn line(self, mesh: &mut Mesh, x0: f32, x: f32, y: f32, width: f32, height: f32) {
        let first = mesh.vertices.len() as u32;
        for i in 0..=12 {
            let v = y + height * (i as f32 / 12. - 0.5);
            for u in [x - width * 0.5, x + width * 0.5] {
                let (p, n) = self.surface(x0, u, v, 0.019);
                mesh.vertex(p, n, Key, Vec2::ZERO);
            }
            if i > 0 {
                let k = first + 2 * (i - 1);
                mesh.indices.extend([k, k + 1, k + 3, k + 3, k + 2, k]);
            }
        }
    }
}

impl Mesh {
    pub(super) fn switch_two_keys(&mut self, edge: f32) {
        TopKey::Power.build(self, POWER - edge);
        TopKey::Volume.build(self, VOLUME - edge);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rocker_center_is_higher_than_wings_and_channels() {
        let h = |x| TopKey::Volume.height(x, 0.);
        for s in [-1., 1.] {
            assert!(h(0.) > h(s * 4.) && h(s * 4.) > h(s * 0.85));
        }
        assert!(h(0.) < 0.8);
        assert!(TopKey::Power.height(0., 0.) < TopKey::Power.height(0., 1.44));
    }

    #[test]
    fn switch_two_keys_use_local_top_basis_and_correct_polarity() {
        let mut mesh = Mesh {
            origin: vec3(0., 58., 0.),
            basis: Quat::from_rotation_x(-FRAC_PI_2),
            ..Default::default()
        };
        let edge = 100.83;
        mesh.switch_two_keys(edge);
        let ink = |x: f32| {
            mesh.vertices.iter().filter(move |v| {
                v.material == Key as u8 as f32 && (v.pos[0] + edge - x).abs() < 1.1
            })
        };
        let tall = |x| ink(x).any(|v| (-v.pos[2] - CENTER).abs() > 0.7);
        assert!(tall(POWER) && !tall(VOLUME - 5.06) && tall(VOLUME + 5.06));
        assert!(
            mesh.vertices
                .iter()
                .all(|v| (57.72..58.81).contains(&v.pos[1])
                    && (Vec3::from(v.normal).length() - 1.).abs() < 0.001)
        );
        assert!(
            mesh.indices
                .iter()
                .all(|&i| (i as usize) < mesh.vertices.len())
        );
        assert_eq!(mesh.origin, vec3(0., 58., 0.));
        assert_eq!(mesh.basis, Quat::from_rotation_x(-FRAC_PI_2));
    }
}
