//! USB-C at the top of the tablet. All dimensions here are model estimates
//! from the top views. Coordinates are in the edge_details local frame.
use super::*;

pub(super) const CENTER: f32 = 38.5;
const STRAIGHT: f32 = 3.0;
const SEGMENTS: usize = 48;
const COUNT: usize = 2 * (SEGMENTS + 1);

// Capsule rings keep a straight section along each long edge. The wide
// molded surround is nearly flush at the front and fills in the rear roll.
fn outline(j: usize, r: f32) -> Vec2 {
    let sign = if j <= SEGMENTS { 1. } else { -1. };
    let a = PI * (j % (SEGMENTS + 1)) as f32 / SEGMENTS as f32 - FRAC_PI_2;
    // The stamped liner has squarer corners than the rolled housing.
    let d = Vec2::from_angle(a);
    let exponent = 0.80 + 0.20 * ((r - 1.87) / 1.36).clamp(0., 1.);
    let corner = Vec2::new(d.x.abs().powf(exponent), d.y.abs().powf(exponent)) * d.signum();
    sign * (Vec2::X * STRAIGHT + corner * r)
}

fn profile(r: f32, y: f32) -> f32 {
    let d = (y - DECK_CENTER).max(0.);
    let deck = (TOP_RADIUS * TOP_RADIUS - d * d).sqrt() - TOP_RADIUS;
    let k = ((r - 2.5) / 1.70).clamp(0., 1.);
    let blend = k * k * (3. - 2. * k);
    // Tuck the front under the flat deck before its display bevel begins.
    let front = ((-y - 2.42) / 1.03).clamp(0., 1.);
    let overlap = 0.006 - 0.014 * ((r - 4.24) / 0.6).clamp(0., 1.);
    (1. - blend) * 0.056 + blend * (deck + overlap) - 0.86 * front * front
}

impl Mesh {
    pub(super) fn top_usb(&mut self) {
        // Start within the shell, round over the mouth and return down
        // the inside of the socket. The last rings form the metal liner.
        let mut levels = Vec::new();
        for i in 0..=36 {
            let r = 4.9 - (4.9 - 2.14) * i as f32 / 36.;
            levels.push((r, None, Body));
        }
        for (r, z, m) in [
            (2.02, 0.046, Body),
            (1.94, 0.014, Body),
            (1.84, -0.072, Body),
            (1.80, -0.16, Gap),
            (1.75, -0.17, Gap),
            (1.70, -0.12, Socket),
            (1.65, -0.086, Socket),
            (1.55, -0.086, Socket),
            (1.47, -0.13, Socket),
            (1.40, -0.23, Socket),
            (1.38, -0.38, Socket),
            (1.38, -0.82, Socket),
            (1.38, -1.02, Port),
            (1.38, -1.96, Gap),
        ] {
            levels.push((r, Some(z), m));
        }
        let point = |k: usize, j: usize| {
            let (r, z, _) = levels[k];
            let a = outline(j, r);
            vec3(CENTER + a.x, a.y, z.unwrap_or_else(|| profile(r, a.y)))
        };
        let mut last = None;
        for (k, &(_, _, finish)) in levels.iter().enumerate() {
            let start = self.vertices.len() as u32;
            for j in 0..COUNT {
                let p = point(k, j);
                let along = (point(k, (j + 1) % COUNT) - p).normalize()
                    + (p - point(k, (j + COUNT - 1) % COUNT)).normalize();
                let slope = point((k + 1).min(levels.len() - 1), j) - point(k.saturating_sub(1), j);
                self.vertex(p, along.cross(slope).normalize(), finish, Vec2::ZERO);
            }
            if let Some(old) = last {
                self.join(old, start, COUNT as u32);
            }
            last = Some(start);
        }
        // A real cavity behind the lip keeps the tongue occluded at
        // grazing angles. Its top edge and contact tips sit below the rim.
        self.block([CENTER, 0., -1.95], [9.18, 3.34, 0.24], 1.53, 0.08, Gap);
        self.block([CENTER, 0., -1.24], [6.58, 0.74, 1.36], 0.32, 0.11, Port);
        self.block([CENTER, 0., -0.56], [6.24, 0.52, 0.14], 0.23, 0.06, Key);
        for side in [-1., 1.] {
            for i in 0..12 {
                self.block(
                    [CENTER + (i as f32 - 5.5) * 0.46, side * 0.364, -0.95],
                    [0.19, 0.045, 0.63],
                    0.02,
                    0.012,
                    Contact,
                );
            }
        }
    }
}

#[test]
fn molded_lip_blends_at_rear_and_recesses_connector() {
    assert!(profile(2.5, 2.5) > 0.05);
    assert!(profile(4.9, 4.9) < -1.5);
    assert!(profile(4.9, -4.9) < -0.7);
    let mut mesh = Mesh::default();
    mesh.top_usb();
    for finish in [Socket, Port, Contact] {
        let mut points = mesh
            .vertices
            .iter()
            .filter(|p| p.material == finish as u8 as f32)
            .peekable();
        assert!(points.peek().is_some());
        assert!(points.all(|p| p.pos[2] < 0. && (p.pos[0] - CENTER).abs() < 4.8));
    }
}
