// Local X spans the edge, Y runs along the controller and Z points
// toward the tablet. Approximate dimensions from the detached pair.
use super::*;
impl Mesh {
    pub(super) fn rail(&mut self, side: f32) {
        self.origin = vec3(101. * side, 0., 0.);
        self.basis = Quat::from_rotation_y(-side * FRAC_PI_2);
        let basis = self.basis;
        self.block([0., 0., 0.12], [12.75, 106., 0.86], 5.8, 0.4, Key);
        self.block([0., 0., 2.86], [9.02, 103.4, 5.62], 4.5, 0.45, Accent);
        // Two end skates, one circular release pin and shell screws.
        for end in [-1., 1.] {
            self.block(
                [0., end * 46.1, 5.68],
                [7.6, 9.84, 0.12],
                3.78,
                0.05,
                Recess,
            );
            self.block(
                [0., end * 46.1, 5.78],
                [7.27, 9.47, 0.19],
                3.6,
                0.08,
                Accent,
            );
            self.disc(-side * 1.23, end * 53.64, 0.1, 1.34, 0.42, Gap);
            self.disc(-side * 1.23, end * 53.64, 0.36, 1.05, 0.15, Port);
            for a in 0..3 {
                let c = vec3(-side * 1.23, end * 53.64, 0.45);
                self.stroke(
                    c,
                    c + Vec2::from_angle(TAU * a as f32 / 3.).extend(0.) * 0.62,
                    0.19,
                    Gap,
                );
            }
            let y = end * 28.5;
            self.block([0., y, 5.68], [6.32, 20.88, 0.21], 1.55, 0.1, Recess);
            self.block([0., y, 5.99], [5.9, 20.4, 0.81], 1.41, 0.29, Accent);
            self.basis = basis * Quat::from_rotation_z(side * FRAC_PI_2);
            let center = vec3(side * y, 0., 6.43);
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
        self.disc(0., 46., 5.91, 1.96, 0.18, Recess);
        self.disc(0., 46., 6.09, 1.61, 0.34, Accent);
        self.disc(0., -13.13, 5.68, 2.64, 0.24, Recess);
        self.disc(0., -13.13, 5.91, 1.55, 0.42, Accent);
        // Optical window and connector. The dark lip occludes the contact ends.
        self.block([0., 9.18, 5.72], [4.64, 4.6, 0.31], 1.24, 0.14, Gap);
        self.block([0., 9.18, 5.89], [3.94, 3.91, 0.14], 0.92, 0.06, Port);
        self.disc(0.86 * side, 9.18, 6., 0.96, 0.18, Glass);
        self.disc(-0.95 * side, 9.18, 6., 0.69, 0.16, Contact);
        self.block([0., -2.56, 5.69], [3.26, 14.81, 0.29], 0.36, 0.12, Gap);
        self.block(
            [-0.79 * side, -2.56, 5.87],
            [0.67, 13.65, 0.14],
            0.21,
            0.05,
            Port,
        );
        for i in 0..12 {
            self.block(
                [0.43 * side, -8.55 + i as f32 * 1.09, 5.88],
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
            let y = 4.92 - i as f32 * 3.28;
            self.block(
                [side * 97.93, y, 4.50],
                [1.34, 1.34, 0.14],
                0.22,
                0.06,
                Recess,
            );
            self.block(
                [side * 97.93, y, 4.59],
                [1.04, 1.04, 0.12],
                0.14,
                0.04,
                Grip,
            );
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
