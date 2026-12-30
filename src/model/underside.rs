use super::*;

impl Mesh {
    // Rotate the attachment plane so the back roll has the same local
    // coordinates as the top socket, with its own cutout at the midpoint.
    pub(super) fn underside(&mut self) {
        self.basis *= Quat::from_rotation_z(PI);
        self.origin.x = top_usb::CENTER;
        self.top_usb();
        self.origin.x = 0.;
        self.top_inset([0., 4.12, 0.19], [13.7, 2.37], 0.54, Gap);
        for side in [-1., 1.] {
            self.disc(16.5 * side, 0., 0.08, 1.94, 0.21, Gap);
            self.disc(16.5 * side, 0., 0.19, 1.19, 0.08, Key);
            self.disc(12. * side, 0., 0.06, 1.39, 0.17, Gap);
            self.disc(12. * side, 0., 0.17, 1.08, 0.12, Port);
            self.top_inset([side * 41., 1.26, 0.079], [41.2, 5.91], 1.48, Key);
            for row in 0..4 {
                let y = -0.73 + row as f32 * 1.31;
                for i in 0..29 {
                    let x = side * (22.1 + i as f32 * 1.32 + (row % 2) as f32 * 0.55);
                    let (p, n) = Self::top_point(x, y, 0.091);
                    let saved = (self.origin, self.basis);
                    self.origin += self.basis * p;
                    self.basis *= Quat::from_rotation_arc(Vec3::Z, n);
                    self.disc(0., 0., 0., 0.53, 0.04, Gap);
                    (self.origin, self.basis) = saved;
                }
            }
            self.block([side * 78., -4.68, 0.03], [16., 1.43, 0.39], 0.7, 0.16, Gap);
            self.top_inset([side * 98., 5.49, 0.40], [1.84, 4.73], 0.9, Grip);
        }
    }
    // Continue both edges of the stand around the tablet's lower radius.
    // Local +Z points out of the back in this frame.
    pub(super) fn stand_roll(&mut self, half: f32, extra: f32, z: f32, m: Finish) {
        let y0 = half - TOP_RADIUS;
        let width = 91. + extra;
        let start = 44.72 - extra;
        self.block(
            [0., -(y0 + start) * 0.5, z],
            [2. * width, y0 - start, 0.16],
            0.,
            0.,
            m,
        );
        let mut last = None;
        for i in 0..=40 {
            let a = (1.007 + extra * 0.11) * i as f32 / 40.;
            let n = vec3(0., -a.sin(), a.cos());
            let x = width - 6.7 * (1. - a.cos());
            let b = self.vertices.len() as u32;
            for side in [-1., 1.] {
                self.vertex(
                    vec3(side * x, -y0, DECK_CENTER) + n * (z + 0.08 - DECK_CENTER),
                    n,
                    m,
                    Vec2::ZERO,
                );
            }
            if let Some(j) = last {
                self.indices.extend([j, j + 1, b, b, j + 1, b + 1]);
            }
            last = Some(b);
        }
    }
}
#[test]
fn lower_stand_follows_the_shell() {
    let mut mesh = Mesh::default();
    mesh.stand_roll(58., 0., 7.12, Body);
    for v in mesh.vertices.iter().rev().take(82) {
        let radius = (v.pos[1] + 51.65).hypot(v.pos[2] - DECK_CENTER);
        assert!((radius - 6.6).abs() < 0.001);
    }
}
