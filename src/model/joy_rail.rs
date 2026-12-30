// Local X spans the edge, Y runs along the controller and Z points
// toward the tablet. Approximate dimensions from the detached pair.
use super::*;
impl Mesh {
    pub(super) fn rail(&mut self, side: f32) {
        self.origin = vec3(101. * side, 0., 0.);
        self.basis = Quat::from_rotation_y(-side * FRAC_PI_2);
        let basis = self.basis;
        self.block([0., 0., 0.12], [12.75, 106., 0.86], 5.8, 0.4, Key);
        self.rail_bar();
        // Two end skates, one circular release pin and shell screws.
        for end in [-1., 1.] {
            self.block(
                [0., end * 46.3, 5.86],
                [6.86, 8.36, 0.06],
                3.3,
                0.02,
                Recess,
            );
            self.block(
                [0., end * 46.3, 5.86],
                [6.66, 8.16, 0.13],
                3.2,
                0.05,
                Accent,
            );
            self.disc(-side * 1.23, end * 54.4, 0.1, 1.34, 0.42, Gap);
            self.disc(-side * 1.23, end * 54.4, 0.36, 1.05, 0.15, Port);
            for a in 0..3 {
                let c = vec3(-side * 1.23, end * 54.4, 0.45);
                self.stroke(
                    c,
                    c + Vec2::from_angle(TAU * a as f32 / 3.).extend(0.) * 0.62,
                    0.19,
                    Gap,
                );
            }
            let y = end * 29.15;
            self.block([0., y, 5.05], [6.2, 19.9, 0.1], 1.3, 0.04, Recess);
            self.block([0., y, 5.25], [5.94, 19.6, 0.82], 1.2, 0.22, Accent);
            self.basis = basis * Quat::from_rotation_z(side * FRAC_PI_2);
            let center = vec3(side * y, 0., 5.68);
            self.glyph(center - Vec3::X * 1.09, 'S', 1.14, 0.18, Recess);
            self.glyph(
                center + Vec3::X * 1.09,
                if side * end > 0. { 'R' } else { 'L' },
                1.14,
                0.18,
                Recess,
            );
            self.basis = basis;
        }
        self.disc(0., 46.5, 5.9, 1.72, 0.08, Recess);
        self.disc(0., 46.5, 5.92, 1.55, 0.09, Accent);
        self.disc(0., -11.8, 5.59, 2.75, 0.06, Recess);
        self.disc(0., -11.8, 5.6, 1.6, 0.2, Accent);
        // Optical window and connector. The dark lip occludes the contact ends.
        self.block([0., 12.1, 5.55], [4.64, 4.6, 0.31], 1.24, 0.14, Gap);
        self.block([0., 12.1, 5.66], [3.94, 3.91, 0.14], 0.92, 0.06, Port);
        self.disc(0.86 * side, 12.1, 5.72, 0.96, 0.18, Glass);
        self.disc(-0.95 * side, 12.1, 5.72, 0.69, 0.16, Contact);
        self.block([0., 0.2, 5.52], [3.3, 15.3, 0.24], 0.36, 0.12, Gap);
        self.block(
            [-0.79 * side, 0.2, 5.62],
            [0.67, 13.65, 0.14],
            0.21,
            0.05,
            Port,
        );
        for i in 0..12 {
            self.block(
                [0.43 * side, -5.8 + i as f32 * 1.09, 5.63],
                [0.86, 0.32, 0.12],
                0.09,
                0.04,
                Contact,
            );
        }
        // The four player lights face the front edge of the rail.
        self.basis = Quat::IDENTITY;
        self.origin = Vec3::ZERO;
        for i in 0..4 {
            let y = 5.9 - i as f32 * 4.0;
            self.block(
                [side * 97.93, y, 4.33],
                [1.34, 1.34, 0.14],
                0.22,
                0.06,
                Recess,
            );
            self.block(
                [side * 97.93, y, 4.38],
                [1.04, 1.04, 0.12],
                0.14,
                0.04,
                Grip,
            );
        }
    }
    // One moulded bar with raised ends and a dip beside each SL/SR key.
    fn rail_bar(&mut self) {
        let height = |y: f32| {
            const STEPS: [(f32, f32); 7] = [
                (0., 5.6),
                (17.2, 5.6),
                (19.2, 5.0),
                (39.0, 5.0),
                (42.0, 5.85),
                (50.6, 5.85),
                (52., 5.7),
            ];
            let y = y.abs();
            let i = STEPS.partition_point(|p| p.0 <= y).clamp(1, 6);
            let (a, b) = (STEPS[i - 1], STEPS[i]);
            let t = ((y - a.0) / (b.0 - a.0)).clamp(0., 1.);
            a.1 + (b.1 - a.1) * t * t * (3. - 2. * t)
        };
        const HALF: f32 = 4.35;
        const END: f32 = 51.6;
        const EDGE: f32 = 0.7;
        const N: u32 = 13;
        let mut stops = (0..=206).map(|i| i as f32 * 0.5 - 51.5).collect::<Vec<_>>();
        for k in 0..12 {
            let d = END - 0.6 * (k as f32 / 12.).powi(2);
            stops.extend([d, -d]);
        }
        stops.sort_by(f32::total_cmp);
        let first = self.vertices.len() as u32;
        for (i, &y) in stops.iter().enumerate() {
            let over = (y.abs() - END + HALF).max(0.);
            let half = (HALF * HALF - over * over).max(1e-4).sqrt();
            let end = y.signum() * over / HALF;
            let edge = EDGE.min(half);
            let slope = (height(y + 0.05) - height(y - 0.05)) / 0.1;
            for k in 0..N {
                let left = k <= N / 2;
                let sign = if left { -1. } else { 1. };
                let q = if left { k } else { N - 1 - k };
                // Wall foot, then an arc onto the outer face.
                let (x, z, n) = if q == 0 {
                    (half, 0.1, vec3(1., 0., 0.))
                } else {
                    let a = FRAC_PI_2 * (q - 1) as f32 / 5.;
                    let x = half - edge * (1. - a.cos());
                    let z = height(y) - EDGE * (1. - a.sin());
                    (x, z, vec3(a.cos(), 0., a.sin()))
                };
                let side = (1. - end * end).max(0.).sqrt();
                let n = vec3(n.x * sign * side, n.x * end - slope * n.z, n.z);
                self.vertex(vec3(x * sign, y, z), n.normalize(), Accent, Vec2::ZERO);
                if i > 0 && k > 0 {
                    let b = first + i as u32 * N + k;
                    let a = b - N;
                    self.indices.extend([a - 1, b - 1, b, a - 1, b, a]);
                }
            }
        }
    }
}
#[test]
fn rails_have_mirrored_lenses_and_matching_contacts() {
    for side in [-1., 1.] {
        let mut m = Mesh {
            side,
            ..Default::default()
        };
        m.rail(side);
        let count = |finish: Finish| {
            m.vertices
                .iter()
                .filter(|v| v.material == finish as u8 as f32)
                .count()
        };
        assert!(count(Contact) > count(Glass) && count(Glass) > 0);
        assert!(
            m.vertices
                .iter()
                .filter(|v| v.material == Glass as u8 as f32)
                .all(|v| v.pos[1] > 8. && v.pos[0] * side < 96.)
        );
        assert_eq!(m.basis, Quat::IDENTITY);
    }
}
