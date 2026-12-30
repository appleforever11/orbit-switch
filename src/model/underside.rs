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
            self.top_inset([side * 95.9, 6.2, 0.42], [2.1, 5.6], 1.0, Key);
        }
    }
    // Distances run down the back and continue around the lower radius.
    // Local +Z points out of the back in this frame.
    fn stand_point(x: f32, along: f32, lift: f32) -> (Vec3, Vec3) {
        let flat = 58. - TOP_RADIUS;
        let a = ((along - flat) / TOP_RADIUS).max(0.);
        let n = vec3(0., -a.sin(), a.cos());
        let y = -along.min(flat);
        (vec3(x, y, DECK_CENTER) + n * (TOP_RADIUS + lift), n)
    }
    pub(super) fn stand(&mut self, extra: f32, lift: f32, m: Finish) {
        const FOOT: f32 = 58.55;
        const INNER: f32 = 44.72;
        // Pairs of inner and outer edge points for one half of the U.
        let mut half = Vec::new();
        let top = -2.5 - extra;
        for i in 0..=8 {
            let t = i as f32 / 8.;
            let r = 1.74;
            let a = FRAC_PI_2 * t;
            let d = r * (1. - a.cos());
            let w = 5. + extra - r * (1. - a.sin());
            half.push((vec2(86. - w, top + d), vec2(86. + w, top + d)));
        }
        for i in 1..=20 {
            let y = top + 1.74 + (40.72 - top - 1.74) * i as f32 / 20.;
            half.push((vec2(81. - extra, y), vec2(91. + extra, y)));
        }
        for i in 1..=24 {
            let a = FRAC_PI_2 * i as f32 / 24.;
            let d = Vec2::from_angle(a);
            // Both edges turn together, so the band has no pinched corner.
            half.push((
                vec2(77., 40.72) + d * (4. - extra),
                vec2(81., FOOT - 10.) + d * (10. + extra),
            ));
        }
        for i in 1..=12 {
            let t = 1. - i as f32 / 12.;
            half.push((vec2(77. * t, INNER - extra), vec2(81. * t, FOOT + extra)));
        }
        const ROWS: u32 = 24;
        for side in [-1., 1.] {
            let first = self.vertices.len() as u32;
            for (i, (p, q)) in half.iter().enumerate() {
                for k in 0..=ROWS {
                    let c = p.lerp(*q, k as f32 / ROWS as f32);
                    let (v, n) = Self::stand_point(side * c.x, c.y, lift);
                    self.vertex(v, n, m, Vec2::ZERO);
                    if i > 0 && k > 0 {
                        let b = first + i as u32 * (ROWS + 1) + k;
                        let a = b - ROWS - 1;
                        if side > 0. {
                            self.indices.extend([a - 1, b - 1, b, a - 1, b, a]);
                        } else {
                            self.indices.extend([a - 1, b, b - 1, a - 1, a, b]);
                        }
                    }
                }
            }
        }
    }
}
#[test]
fn lower_stand_follows_the_shell() {
    let mut mesh = Mesh::default();
    mesh.stand(0., 0.035, Body);
    let mut rolled = 0;
    for v in &mesh.vertices {
        if v.pos[1] < -51.65 {
            let radius = (v.pos[1] + 51.65).hypot(v.pos[2] - DECK_CENTER);
            assert!((radius - TOP_RADIUS - 0.035).abs() < 0.001);
            rolled += 1;
        } else {
            assert!((v.pos[2] - 6.985).abs() < 0.001);
        }
    }
    assert!(rolled > 300);
}
