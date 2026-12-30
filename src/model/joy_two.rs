//! Joy-Con 2 shell, shoulder controls and release housing. Measured from
//! Nintendo's orthographic views and checked against photos of a real pair.
//! `u` is the distance from the tablet seam, so both sides share one shape.
use super::*;

const SEAM: f32 = 101.;
const BACK: f32 = -6.95;
const FRONT: f32 = 6.95;
/// Depth of the widest point of the rounded side wall.
const CREST: f32 = 1.8;
/// The outline is straight below this height, then a superellipse corner.
const CORNER: f32 = 18.;
const POWER: f32 = 2.87;
const BODY: Vec2 = vec2(35.0, 40.);
const BUMPER: Vec2 = vec2(35.65, 41.);
const BUMPER_Z: f32 = 1.15;
const BUMPER_HALF: f32 = 3.8;
const LETTER_U: f32 = 17.4;

fn ease(v: f32) -> f32 {
    let t = v.clamp(0., 1.);
    t * t * (3. - 2. * t)
}
/// Drop from a flat face to a rounded edge of radius r at distance e.
fn roll(e: f32, r: f32) -> f32 {
    let k = (r - e).clamp(0., r);
    r - (r * r - k * k).sqrt()
}

/// Upper outline sampled by arc length, from the seam toward the grip.
struct Arc {
    points: Vec<(f32, Vec2, Vec2)>,
}
impl Arc {
    fn new(size: Vec2) -> Self {
        let at = |i: usize| {
            let a = FRAC_PI_2 * (1. - i as f32 / 600.);
            let e = 2. / POWER;
            vec2(
                size.x * a.cos().max(0.).powf(e),
                CORNER + size.y * a.sin().max(0.).powf(e),
            )
        };
        let mut length = 0.;
        let points = (0..=600)
            .map(|i| {
                let p = at(i);
                if i > 0 {
                    length += p.distance(at(i - 1));
                }
                // Implicit gradient, stable at both ends of the corner.
                let q = vec2(p.x, p.y - CORNER) / size;
                let n = vec2(
                    q.x.max(0.).powf(POWER - 1.) / size.x,
                    q.y.max(0.).powf(POWER - 1.) / size.y,
                );
                (length, p, n.normalize())
            })
            .collect();
        Self { points }
    }
    fn length(&self) -> f32 {
        self.points[600].0
    }
    /// Point and outward normal at a distance from the seam.
    fn at(&self, s: f32) -> (Vec2, Vec2) {
        let i = self.points.partition_point(|p| p.0 < s).clamp(1, 600);
        let (a, b) = (self.points[i - 1], self.points[i]);
        let t = ((s - a.0) / (b.0 - a.0).max(1e-6)).clamp(0., 1.);
        (a.1.lerp(b.1, t), a.2.lerp(b.2, t).normalize())
    }
    fn find(&self, test: impl Fn(Vec2) -> bool) -> f32 {
        self.points.iter().find(|p| test(p.1)).unwrap().0
    }
    /// Distance in from the outline and the direction of its normal.
    fn inset(&self, p: Vec2) -> (f32, Vec2) {
        if p.y <= CORNER {
            return (self.points[600].1.x - p.x, Vec2::X);
        }
        let (_, q, n) = self
            .points
            .iter()
            .min_by(|a, b| a.1.distance_squared(p).total_cmp(&b.1.distance_squared(p)))
            .unwrap();
        ((*q - p).dot(*n), *n)
    }
}

fn rear_reach(n: Vec2) -> f32 {
    9. + 2. * n.x * n.x
}
fn front_inset(n: Vec2) -> f32 {
    0.45 + 1.1 * n.y.abs().powf(2.5)
}
/// How far the side wall falls inside the outline at depth z.
fn drop_at(z: f32, n: Vec2) -> f32 {
    if z < CREST {
        let t = ((CREST - z) / (CREST - BACK)).min(1.);
        rear_reach(n) * (1. - (1. - t * t).max(0.).sqrt())
    } else {
        front_inset(n) * ((z - CREST) / (FRONT - CREST)).powi(2)
    }
}
fn rear_z(d: f32, n: Vec2) -> f32 {
    let k = 1. - (d / rear_reach(n)).clamp(0., 1.);
    CREST - (CREST - BACK) * (1. - k * k).sqrt()
}

/// Evenly refined Catmull-Rom curve.
fn spline(points: &[Vec2], per: usize) -> Vec<Vec2> {
    let last = points.len() - 1;
    let mut out = Vec::new();
    for i in 0..last {
        let [a, b, c, d] = [
            points[i.saturating_sub(1)],
            points[i],
            points[i + 1],
            points[(i + 2).min(last)],
        ];
        for j in 0..per {
            let t = j as f32 / per as f32;
            out.push(
                b + 0.5
                    * t
                    * (c - a + t * (2. * a - 5. * b + 4. * c - d + t * (3. * b - a - 3. * c + d))),
            );
        }
    }
    out.push(points[last]);
    out
}
/// Walks a polyline at the requested distances.
fn along(line: &[Vec2], stops: &[f32]) -> Vec<Vec2> {
    let mut out = Vec::with_capacity(stops.len());
    let (mut i, mut base) = (0, 0.);
    for &s in stops {
        while i + 2 < line.len() && base + line[i].distance(line[i + 1]) < s {
            base += line[i].distance(line[i + 1]);
            i += 1;
        }
        let t = (s - base) / line[i].distance(line[i + 1]).max(1e-6);
        out.push(line[i].lerp(line[i + 1], t.clamp(0., 1.)));
    }
    out
}
fn span(line: &[Vec2]) -> f32 {
    line.windows(2).map(|w| w[0].distance(w[1])).sum()
}
/// Stops with fine steps inside a window and coarse steps outside it.
fn stops(length: f32, coarse: f32, window: (f32, f32), fine: f32) -> Vec<f32> {
    let mut out = vec![0.];
    let mut s = 0.;
    while s < length - 1e-3 {
        // Spacing grows gradually away from detail to avoid shading bands.
        let away = (window.0 - s).max(s - window.1).max(0.);
        s = (s + (fine + away * 0.35).min(coarse)).min(length);
        out.push(s);
    }
    out
}
/// Adds tight steps at both ends for a rolled edge.
fn with_edges(mut s: Vec<f32>, r: f32) -> Vec<f32> {
    let end = *s.last().unwrap();
    for k in [0.02, 0.07, 0.16, 0.3, 0.5, 0.75, 1.] {
        s.push(r * k);
        s.push(end - r * k);
    }
    s.sort_by(f32::total_cmp);
    s.dedup_by(|a, b| (*a - *b).abs() < 1e-4);
    s
}

/// Depth of the inset lettering. a reads to the right, b toward the back.
fn legend(side: f32, trigger: bool, a: f32, b: f32) -> f32 {
    const Z: &[[f32; 4]] = &[
        [-0.8, 1.25, 0.8, 1.25],
        [0.8, 1.25, -0.8, -1.25],
        [-0.8, -1.25, 0.8, -1.25],
    ];
    const L: &[[f32; 4]] = &[[-0.7, 1.25, -0.7, -1.25], [-0.7, -1.25, 0.75, -1.25]];
    const R: &[[f32; 4]] = &[
        [-0.75, -1.25, -0.75, 1.25],
        [-0.75, 1.25, 0.2, 1.25],
        [0.2, 1.25, 0.62, 1.08],
        [0.62, 1.08, 0.78, 0.65],
        [0.78, 0.65, 0.62, 0.22],
        [0.62, 0.22, 0.2, 0.05],
        [0.2, 0.05, -0.75, 0.05],
        [0.12, 0.05, 0.8, -1.25],
    ];
    let near = |lines: &[[f32; 4]], x: f32| {
        lines
            .iter()
            .map(|&[x0, y0, x1, y1]| {
                let (p, q, r) = (vec2(x, b), vec2(x0, y0), vec2(x1, y1));
                let t = ((p - q).dot(r - q) / (r - q).length_squared()).clamp(0., 1.);
                p.distance(q.lerp(r, t))
            })
            .fold(f32::INFINITY, f32::min)
    };
    let letter = if side < 0. { L } else { R };
    let d = if trigger {
        near(Z, a + 1.12).min(near(letter, a - 1.12))
    } else {
        near(letter, a)
    };
    0.15 * (1. - ease((d - 0.10) / 0.16))
}

/// Cap outline across the trigger as (inset, depth), at full size.
const TRIGGER: [(f32, f32); 20] = [
    (1.7, -2.3),
    (1.16, -2.86),
    (1.18, -3.08),
    (1.75, -3.6),
    (2.5, -4.35),
    (3.9, -6.0),
    (5.4, -8.05),
    (6.8, -10.4),
    (8.0, -12.75),
    (8.85, -14.55),
    (9.45, -15.6),
    (10.05, -16.2),
    (10.6, -16.35),
    (11.0, -16.05),
    (11.12, -15.45),
    (11.0, -14.7),
    (10.7, -13.6),
    (10.3, -12.),
    (9.9, -9.6),
    (9.6, -7.2),
];
/// Seam to seam length of the cap, tapering as it wraps down the grip.
fn trigger_width(t: f32) -> f32 {
    11.1 - 0.3 * t - 2.9 * ease((t - 0.5) / 0.5)
}

impl Mesh {
    /// Height of the release housing above the flat back of the grip.
    pub(super) fn joy_two_relief(p: Vec3) -> f32 {
        let (d, _) = Arc::new(BODY).inset(vec2(p.x.abs() - SEAM, p.y));
        Self::housing(p.x.abs() - SEAM, p.y, d) * ease(-p.z / 6.95)
    }
    fn housing(u: f32, y: f32, d: f32) -> f32 {
        9.85 * ease((y - 24.2) / 15.2) * ease((u - 4.) / 9.) * ease(d / 9.)
    }

    /// Smooth surface through a grid in seam space. Each strip takes the
    /// finish of its far row. `hint` orients the normal at the middle.
    fn sheet(
        &mut self,
        side: f32,
        grid: &[Vec<Vec3>],
        finish: impl Fn(usize) -> Finish,
        hint: Vec3,
        uv: impl Fn(usize, usize) -> Vec2,
    ) {
        let normals = Self::sheet_normals(grid, hint);
        let (rows, count) = (grid[0].len(), grid.len() as u32);
        let mirror = vec3(side, 1., 1.);
        let mut last = None;
        for k in 0..rows {
            let emit = |mesh: &mut Self, m: Finish| {
                let start = mesh.vertices.len() as u32;
                for (i, line) in grid.iter().enumerate() {
                    let p = (line[k] + Vec3::X * SEAM) * mirror;
                    mesh.vertex(p, normals[i][k] * mirror, m, uv(i, k));
                }
                start
            };
            let m = finish(k);
            if let Some((prev, old)) = last {
                let prev = if old == m as u8 {
                    prev
                } else {
                    let start = self.vertices.len() as u32;
                    for i in 0..count {
                        let mut v = self.vertices[(prev + i) as usize];
                        v.material = m as u8 as f32;
                        self.vertices.push(v);
                    }
                    start
                };
                let start = emit(self, m);
                for i in 0..count - 1 {
                    let (a, b) = (prev + i, start + i);
                    let [p, q, r] =
                        [a, a + 1, b + 1].map(|j| Vec3::from(self.vertices[j as usize].pos));
                    let n = Vec3::from(self.vertices[a as usize].normal);
                    if (q - p).cross(r - p).dot(n) >= 0. {
                        self.indices.extend([a, a + 1, b + 1, a, b + 1, b]);
                    } else {
                        self.indices.extend([a, b + 1, a + 1, a, b, b + 1]);
                    }
                }
                last = Some((start, m as u8));
            } else {
                last = Some((emit(self, m), m as u8));
            }
        }
    }
    fn sheet_normals(grid: &[Vec<Vec3>], hint: Vec3) -> Vec<Vec<Vec3>> {
        let (n, rows) = (grid.len(), grid[0].len());
        let raw = |i: usize, k: usize| {
            let a = grid[(i + 1).min(n - 1)][k] - grid[i.saturating_sub(1)][k];
            let b = grid[i][(k + 1).min(rows - 1)] - grid[i][k.saturating_sub(1)];
            a.normalize_or_zero().cross(b.normalize_or_zero())
        };
        let sign = if raw(n / 2, rows / 2).dot(hint) < 0. {
            -1.
        } else {
            1.
        };
        (0..n)
            .map(|i| {
                (0..rows)
                    .map(|k| {
                        (raw(i, k) * sign)
                            .try_normalize()
                            .unwrap_or(hint.normalize())
                    })
                    .collect()
            })
            .collect()
    }
    fn engrave(grid: &mut [Vec<Vec3>], hint: Vec3, depth: impl Fn(usize, usize) -> f32) {
        let normals = Self::sheet_normals(grid, hint);
        for (i, line) in grid.iter_mut().enumerate() {
            for (k, p) in line.iter_mut().enumerate() {
                *p -= normals[i][k] * depth(i, k);
            }
        }
    }

    pub(super) fn joy_two_body(&mut self, side: f32) {
        let body = Arc::new(BODY);
        self.joy_two_shell(side, &body);
        self.joy_two_strip(side, &body);
        let cap = Arc::new(BUMPER);
        self.joy_two_bumper(side, &cap);
        self.joy_two_trigger(side, &cap);
        self.joy_two_housing(side, &body, &cap);
        self.joy_two_release(side);
        self.rail(side);
    }

    /// Flat front plate, narrow edge break, crowned side and round back.
    fn joy_two_shell(&mut self, side: f32, body: &Arc) {
        let mut ring: Vec<(Vec2, Vec2)> = Vec::new();
        for s in with_edges(stops(body.length(), 0.9, (0., 0.), 0.3), 0.3) {
            ring.push(body.at(s));
        }
        let count = ring.len();
        // The lower corner mirrors the upper one.
        let place = |i: usize| {
            let (p, n) = ring[i.min(2 * count - 1 - i)];
            let y = if i < count { -1. } else { 1. };
            (vec2(p.x, p.y * y), vec2(n.x, n.y * y))
        };
        // (inset, z, normal) along the section, back to front.
        let section = |i: usize| {
            let (p, n) = place(i);
            let ease_in = roll(p.x, 0.22);
            let mut rows = Vec::with_capacity(36);
            for k in 0..=20 {
                let a = FRAC_PI_2 * k as f32 / 20.;
                let (r, h) = (rear_reach(n), CREST - BACK);
                let z = CREST - h * a.cos();
                let normal = vec2(a.sin() / r, -a.cos() / h).normalize();
                rows.push((r * (1. - a.sin()), z, normal));
            }
            let f = front_inset(n);
            let curve = |t: f32| (f * t * t, CREST + (FRONT - CREST) * t);
            for k in 1..=8 {
                let t = k as f32 / 8. * 0.94;
                let (d, z) = curve(t);
                rows.push((d, z, vec2(FRONT - CREST, 2. * f * t).normalize()));
            }
            // The edge break is a short arc between the side and the plate.
            let (a, b, c) = (curve(0.94), (f, FRONT), (f + 0.42, FRONT));
            let start = rows[28].2;
            for k in 1..=6 {
                let t = k as f32 / 6.;
                let mix = |a: f32, b: f32, c: f32| {
                    (1. - t) * (1. - t) * a + 2. * t * (1. - t) * b + t * t * c
                };
                rows.push((
                    mix(a.0, b.0, c.0),
                    mix(a.1, b.1, c.1),
                    start.lerp(Vec2::Y, t).normalize(),
                ));
            }
            rows.into_iter()
                .map(|(d, z, m)| {
                    let q = p - n * (d + ease_in);
                    let limit = FRONT - ease_in;
                    let round = Vec3::NEG_X * (1. - p.x / 0.22).max(0.);
                    let normal = (n * m.x).extend(m.y) + round;
                    (q.extend(z.clamp(-limit, limit)), normal.normalize())
                })
                .collect::<Vec<_>>()
        };
        let mirror = vec3(side, 1., 1.);
        let put = |mesh: &mut Self, p: Vec3, n: Vec3| {
            mesh.vertex((p + Vec3::X * SEAM) * mirror, n * mirror, Shell, Vec2::ZERO)
        };
        let first = self.vertices.len() as u32;
        let mut rows = 0;
        for i in 0..2 * count {
            let line = section(i);
            rows = line.len() as u32;
            for (p, n) in line {
                put(self, p, n);
            }
        }
        let quad = |mesh: &mut Self, v: [u32; 4]| {
            let [a, b, c, d] = v;
            let p = v.map(|i| Vec3::from(mesh.vertices[i as usize].pos));
            let n = Vec3::from(mesh.vertices[a as usize].normal);
            if (p[2] - p[0]).cross(p[3] - p[1]).dot(n) >= 0. {
                mesh.indices.extend([a, b, c, a, c, d]);
            } else {
                mesh.indices.extend([a, c, b, a, d, c]);
            }
        };
        let total = 2 * count as u32;
        for i in 0..total - 1 {
            for k in 0..rows - 1 {
                let a = first + i * rows + k;
                quad(self, [a, a + rows, a + rows + 1, a + 1]);
            }
        }
        // Both faces are flat. Pair matching points above and below so the
        // plates never fan into slivers that could catch the light.
        for k in [0, rows - 1] {
            for i in 0..count as u32 - 1 {
                let j = total - 1 - i;
                let at = |v: u32| first + v * rows + k;
                quad(self, [at(i), at(i + 1), at(j - 1), at(j)]);
            }
        }
        // The attachment face closes the open ends of the section.
        let start = self.vertices.len() as u32;
        for i in [0, total - 1] {
            for k in 0..rows {
                let p = Vec3::from(self.vertices[(first + i * rows + k) as usize].pos);
                self.vertex(p, -Vec3::X * side, Shell, Vec2::ZERO);
            }
        }
        for k in 0..rows - 1 {
            quad(
                self,
                [
                    start + k,
                    start + k + 1,
                    start + rows + k + 1,
                    start + rows + k,
                ],
            );
        }
    }

    /// The outer grip carries a separate trim piece. It starts under the
    /// bumper and ends in a half round just short of the tablet.
    fn joy_two_strip(&mut self, side: f32, body: &Arc) {
        let corner = body.length();
        let top = corner - body.find(|p| p.y < 31.3);
        let straight = 2. * CORNER;
        let tip = corner - body.find(|p| p.x > 3.9);
        let total = top + straight + tip;
        let place = |s: f32| {
            if s < top {
                body.at(corner - top + s)
            } else if s < top + straight {
                (vec2(BODY.x, CORNER - (s - top)), Vec2::X)
            } else {
                let (p, n) = body.at(corner - (s - top - straight));
                (vec2(p.x, -p.y), vec2(n.x, -n.y))
            }
        };
        for (grow, lift, finish) in [(0.13, 0.012, Gap), (0., 0.04, Button)] {
            let half = 3.72 + grow;
            let end = total + grow;
            let mut line = stops(end, 1.2, (end, end), 0.04);
            line[0] = 0.;
            let grid = line
                .iter()
                .map(|&s| {
                    let (p, n) = place(s.min(total));
                    let over = (half - (end - s)).max(0.);
                    let h = (half * half - over * over).max(0.).sqrt();
                    (0..=24)
                        .map(|k| {
                            let z = 0.65 + h * (k as f32 / 12. - 1.);
                            // Ride up with the pod where the two overlap.
                            let d = drop_at(z, n);
                            let q = p - n * d;
                            let rise = if z < CREST {
                                Self::housing(q.x, q.y, d)
                            } else {
                                0.
                            };
                            (q + n * lift).extend(z - rise)
                        })
                        .collect()
                })
                .collect::<Vec<_>>();
            self.sheet(side, &grid, |_| finish, Vec3::X, |_, _| Vec2::ZERO);
        }
        // The two shell halves meet on a fine line at each short end.
        for (lower, reach) in [(1., 4.3), (-1., 3.9)] {
            let grid = (0..=8)
                .map(|i| {
                    let (p, n) = body.at(0.24 + (reach - 0.24) * i as f32 / 8.);
                    (0..2)
                        .map(|k| {
                            let q = p + n * 0.012;
                            vec3(q.x, q.y * lower, 1.4 + 0.09 * k as f32)
                        })
                        .collect()
                })
                .collect::<Vec<_>>();
            self.sheet(side, &grid, |_| Gap, Vec3::Y * lower, |_, _| Vec2::ZERO);
            let face =
                [51.8, 57.75].map(|y| [1.4, 1.49].map(|z| vec3(-0.012, y * lower, z)).to_vec());
            self.sheet(side, &face, |_| Gap, Vec3::NEG_X, |_, _| Vec2::ZERO);
        }
    }

    /// L and R: a crowned band standing one millimetre off the shell.
    fn joy_two_bumper(&mut self, side: f32, cap: &Arc) {
        let start = cap.find(|p| p.x > 4.25);
        let end = cap.find(|p| p.y < 31.8);
        let mark = cap.find(|p| p.x > LETTER_U) - start;
        let mut line = stops(end - start, 0.9, (mark - 1.3, mark + 1.3), 0.1);
        line.extend([0.004, 0.03, 0.1, 0.22, 0.4, 0.65, 0.95, 1.35, 1.8, 2.4, 3.1]);
        let line = with_edges(line, 0.3);
        let last = line.len() - 1;
        // Rows hold their depth across the face and bunch at the edges.
        let mut rows = vec![-1.];
        rows.extend(
            (1..=9)
                .rev()
                .map(|k| -1. + 0.16 * (k as f32 / 9.).powi(2))
                .rev(),
        );
        rows.extend((1..52).map(|k| -0.84 + 1.68 * k as f32 / 52.));
        rows.extend((1..=9).rev().map(|k| 1. - 0.16 * (k as f32 / 9.).powi(2)));
        rows.push(1.);
        let count = rows.len();
        let grid = |i: usize| {
            let s = line[i];
            let (p, n) = cap.at(start + s);
            let into = (BUMPER_HALF - s).max(0.);
            let half = (BUMPER_HALF * BUMPER_HALF - into * into).max(0.).sqrt();
            let mut out = Vec::with_capacity(count + 4);
            let point = |v: f32, sink: f32| {
                let z = BUMPER_Z + half * v;
                let edge = (BUMPER_HALF - (half * v).hypot(into)).max(0.);
                let tail = roll(line[last] - s, 0.3);
                (p - n * (drop_at(z, n) + roll(edge, 0.55) + tail + sink)).extend(z)
            };
            out.extend([point(-1., 1.3), point(-1., 0.55)]);
            out.extend(rows.iter().map(|&v| point(v, 0.)));
            out.extend([point(1., 0.55), point(1., 1.3)]);
            out
        };
        let mut cells = (0..=last).map(grid).collect::<Vec<_>>();
        let hint = vec3(0.7, 0.7, 0.);
        Self::engrave(&mut cells, hint, |i, k| {
            if (2..count + 2).contains(&k) {
                let b = -(BUMPER_HALF * rows[k - 2]);
                legend(side, false, side * (line[i] - mark), b)
            } else {
                0.
            }
        });
        let finish = |k: usize| match k {
            0 | 1 => Gap,
            _ if k >= count + 3 => Gap,
            _ => Button,
        };
        // UVs stay below one here, since the lettering is in the mesh.
        self.sheet(side, &cells, finish, hint, |_, k| {
            vec2(0.82 + 0.15 * k as f32 / count as f32, 0.)
        });
        // Close the squared lower end where it meets the grip trim.
        let foot = cells[last]
            .iter()
            .map(|p| vec![*p, *p - vec3(1.35, 0.2, 0.)])
            .collect::<Vec<_>>();
        self.sheet(side, &foot, |_| Button, Vec3::NEG_Y, |_, _| Vec2::ZERO);
    }

    /// Inward direction across the cap. Both ends are cut square.
    fn trigger_station(cap: &Arc, start: f32, end: f32, s: f32) -> (Vec2, Vec2, f32) {
        let (p, n) = cap.at(start + s);
        let t = s / (end - start);
        let square = Vec2::Y
            .lerp(n, ease(t / 0.2))
            .lerp(Vec2::X, ease((t - 0.75) / 0.25));
        (p, -square.normalize(), t)
    }

    /// ZL and ZR flare back from the bumper to a rolled lip.
    fn joy_two_trigger(&mut self, side: f32, cap: &Arc) {
        let start = cap.find(|p| p.x > 7.6);
        let end = cap.find(|p| p.y < 31.95);
        let mark = cap.find(|p| p.x > LETTER_U) - start;
        let line = with_edges(stops(end - start, 0.9, (mark - 2.4, mark + 2.4), 0.1), 0.5);
        let profile = spline(&TRIGGER.map(|(d, z)| vec2(d, z)), 12);
        let length = span(&profile);
        // Middle of the lettering, about two thirds of the way up the flare.
        let middle = profile
            .windows(2)
            .take_while(|w| w[0].y > -10.9)
            .map(|w| w[0].distance(w[1]))
            .sum::<f32>();
        let rows = stops(length, 0.42, (middle - 1.6, middle + 1.6), 0.1);
        let shape = along(&profile, &rows);
        let last = line.len() - 1;
        let mut grid = line
            .iter()
            .map(|&s| {
                let (p, inward, t) = Self::trigger_station(cap, start, end, s);
                // The front edge always tucks just inside the bumper above it.
                let lead = drop_at(BUMPER_Z - BUMPER_HALF, inward) + 0.38;
                let width = (trigger_width(t) - lead) / (11.12 - 1.16);
                let near = roll(s, 0.45) + roll(line[last] - s, 0.45);
                // Large radius on the inboard corner, smaller one outboard.
                let k = (1. - s / 5.6).max(0.);
                let m = (1. - (line[last] - s) / 5.).max(0.);
                let crown = 1. - 0.27 * ease((t - 0.45) / 0.55);
                let corner = 0.60 + 0.40 * (1. - k.powf(2.3)).max(0.).powf(1. / 2.3);
                let corner = corner * (0.72 + 0.28 * (1. - m * m).max(0.).sqrt());
                shape
                    .iter()
                    .map(|q| {
                        let tuck = 1.3 * roll(s, 1.6) / 1.6 * ease((q.x - 7.) / 4.);
                        let d = lead + (q.x - 1.16) * width - tuck
                            + near * if q.x > 9.6 { -0.7 } else { 0.7 };
                        let z = -2.9 + (q.y + 2.9) * crown * corner;
                        (p + inward * d).extend(z + near * ease((-z - 3.) / 3.))
                    })
                    .collect::<Vec<_>>()
            })
            .collect::<Vec<_>>();
        let hint = vec3(0.6, 0.6, -0.5);
        Self::engrave(&mut grid, hint, |i, k| {
            legend(side, true, side * (line[i] - mark), rows[k] - middle)
        });
        // The first UV runs from the lip to the bumper. The second stays
        // below one because the shader stamps its own ZL/ZR from one up.
        let band = |k: usize| 0.74 - 0.62 * rows[k] / length;
        let count = grid.len() as f32;
        self.sheet(
            side,
            &grid,
            |k| match k {
                _ if rows[k] < 0.85 => Gap,
                _ if rows[k] > length - 5. => Key,
                _ => Button,
            },
            hint,
            |i, k| vec2(band(k), 0.99 * i as f32 / count),
        );
        // Square ends drop straight into the cradle.
        for (i, out) in [(0, Vec3::NEG_X), (last, Vec3::NEG_Y)] {
            let wall = grid[i]
                .iter()
                .map(|p| {
                    let into = if i == 0 { Vec3::X } else { Vec3::Y } * 0.1;
                    vec![*p, vec3(p.x, p.y, p.z.max(-4.)) + into]
                })
                .collect::<Vec<_>>();
            self.sheet(side, &wall, |_| Key, out, |_, _| Vec2::ZERO);
        }
    }

    /// Edge of the opening that the trigger moves in.
    fn cradle(cap: &Arc) -> Vec<Vec2> {
        let start = cap.find(|p| p.x > 7.6);
        let end = cap.find(|p| p.y < 31.95);
        let mut line = vec![
            vec2(6.5, 57.4),
            vec2(6.5, 54.),
            vec2(6.5, 51.),
            vec2(6.5, 48.8),
        ];
        line.extend([vec2(6.78, 47.4), vec2(7.7, 46.45)]);
        for i in 0..=9 {
            let s = (end - start) * (0.075 + 0.81 * i as f32 / 9.);
            let (p, inward, t) = Self::trigger_station(cap, start, end, s);
            line.push(p + inward * (trigger_width(t) + 1.55 + 0.3 * t));
        }
        let foot = *line.last().unwrap();
        line.push(vec2(foot.x + 1.5, 30.9));
        line.push(vec2(foot.x + 3.6, 30.35));
        line.push(vec2(33.9, 30.3));
        let smooth = spline(&line, 12);
        let length = span(&smooth);
        let stops = (0..=170)
            .map(|i| length * i as f32 / 170.)
            .collect::<Vec<_>>();
        along(&smooth, &stops)
    }

    /// Raised pod behind the trigger, its rim, and the dark cradle floor.
    fn joy_two_housing(&mut self, side: f32, body: &Arc, cap: &Arc) {
        let rim = Self::cradle(cap);
        let last = rim.len() - 1;
        let surface = |p: Vec2| {
            let (d, n) = body.inset(p);
            rear_z(d, n) - Self::housing(p.x, p.y, d)
        };
        // Lines fan out from the rim to the flat back below and beside it.
        let turn = rim.iter().position(|p| p.x > 8.).unwrap();
        let foot = |j: usize| {
            if j < turn {
                vec2(
                    3.4,
                    57.2 + (23.6 - 57.2) * (j as f32 / turn as f32).powf(1.6),
                )
            } else {
                let t = (j - turn) as f32 / (last - turn) as f32;
                vec2(3.4 + 31.0 * t, 23.6)
            }
        };
        const EDGE: f32 = 0.5;
        const STEPS: usize = 46;
        let grid = (0..=last)
            .map(|j| {
                let tangent = (rim[(j + 1).min(last)] - rim[j.saturating_sub(1)]).normalize();
                let into = tangent.perp();
                let mut out = Vec::with_capacity(STEPS + 12);
                for k in 0..=STEPS {
                    let t = 1. - (k as f32 / STEPS as f32);
                    let near = rim[j] - into * EDGE;
                    let p = near.lerp(foot(j), t * (0.55 + 0.45 * t));
                    // Settle just under the grip so no edge shows.
                    let blend = 0.03 * ease((t - 0.9) / 0.1);
                    out.push(p.extend(surface(p) + blend - 0.004));
                }
                for k in 1..=6 {
                    let a = FRAC_PI_2 * k as f32 / 6.;
                    let p = rim[j] - into * EDGE * (1. - a.sin());
                    out.push(p.extend(surface(p) + EDGE * (1. - a.cos())));
                }
                let z = surface(rim[j]) + EDGE;
                // Stop just below the grip so the wall never leaves the shell.
                let (d, n) = body.inset(rim[j]);
                let floor = (rear_z(d, n) + 0.25).max(z + 0.01);
                for depth in [0.7, 1.5, 1.6, 20.] {
                    out.push(rim[j].extend((z + depth).min(floor)));
                }
                out
            })
            .collect::<Vec<_>>();
        self.sheet(
            side,
            &grid,
            |k| if k > STEPS + 8 { Gap } else { Shell },
            Vec3::NEG_Z,
            |_, _| Vec2::ZERO,
        );
        let floor = (0..=last)
            .map(|j| {
                let t = j as f32 / last as f32;
                let from = cap.find(|p| p.x > 6.5);
                let to = cap.find(|p| p.y < 30.6);
                let (p, n) = cap.at(from + (to - from) * t);
                (0..=28)
                    .map(|k| {
                        // The grip is steep here, so step finely outboard.
                        let k = 1. - (1. - k as f32 / 28.).powi(2);
                        let q = rim[j].lerp(p - n * 2.3, k);
                        let (d, m) = body.inset(q);
                        q.extend(rear_z(d, m) - 0.14)
                    })
                    .collect()
            })
            .collect::<Vec<_>>();
        self.sheet(side, &floor, |_| Gap, Vec3::NEG_Z, |_, _| Vec2::ZERO);
        // A narrow shadow line follows the lever across the rising pod.
        let seat = (0..=96)
            .map(|i| {
                let a = TAU * i as f32 / 96.;
                [0., 0.12, 0.3]
                    .map(|grow| {
                        let p = Self::lever_outline(a, grow);
                        p.extend(surface(p) - 0.02)
                    })
                    .to_vec()
            })
            .collect::<Vec<_>>();
        self.sheet(side, &seat, |_| Gap, Vec3::NEG_Z, |_, _| Vec2::ZERO);
    }

    /// Lever seen from behind: tight corners at the seam, softer outboard.
    fn lever_outline(a: f32, grow: f32) -> Vec2 {
        let d = Vec2::from_angle(a);
        let power = if d.x > 0. { 3.6 } else { 9. };
        let r = (d.x.abs().powf(power) + d.y.abs().powf(power)).powf(-1. / power);
        vec2(6.975, 39.) + d * r * (vec2(4.425, 3.95) + grow)
    }

    pub(super) fn joy_two_release(&mut self, side: f32) {
        const N: usize = 96;
        // The rear edge is a half round in side view. Stack outlines that
        // close toward the crest, with a small bevel at the attachment end.
        let mut layers = vec![(0., 6.)];
        for k in 0..=22 {
            layers.push((k as f32 / 22., 12.6));
        }
        let grid = (0..=N)
            .map(|i| {
                let edge = Self::lever_outline(TAU * i as f32 / N as f32, 0.);
                layers
                    .iter()
                    .map(|&(t, z)| {
                        let a = t * FRAC_PI_2;
                        let y = 39. + (edge.y - 39.) * a.cos();
                        // Ends keep their width until the last of the crest.
                        let x = 6.975 + (edge.x - 6.975) * (1. - 0.10 * t.powi(6));
                        vec3(x, y, -z - 3.55 * a.sin())
                    })
                    .collect()
            })
            .collect::<Vec<_>>();
        self.sheet(
            side,
            &grid,
            |_| Button,
            vec3(-0.9, 0., -0.3),
            |_, _| Vec2::ZERO,
        );
    }
}

#[test]
fn joy_two_matches_measured_envelope() {
    for side in [-1., 1.] {
        let mut mesh = Mesh {
            side,
            ..Default::default()
        };
        mesh.joy(Generation::Two, side, 101., 116., 35.);
        let range = |axis: usize| {
            mesh.vertices
                .iter()
                .map(|v| v.pos[axis])
                .fold((f32::MAX, f32::MIN), |(a, b), v| (a.min(v), b.max(v)))
        };
        // Nintendo publishes 30.7 mm from the stick to the back of ZL/ZR.
        let (back, front) = range(2);
        assert!((front - back - 30.7).abs() < 0.4, "{}", front - back);
        let (low, high) = range(1);
        assert!((-58.1..-57.8).contains(&low) && (58.7..59.2).contains(&high));
    }
}

#[test]
fn joy_two_normals_agree_with_the_surface() {
    let mut mesh = Mesh {
        side: 1.,
        ..Default::default()
    };
    mesh.joy_two_body(1.);
    let mut folded = 0.;
    let mut total = 0.;
    for t in mesh.indices.chunks_exact(3) {
        let v = [t[0], t[1], t[2]].map(|i| mesh.vertices[i as usize]);
        if v[0].material == Gap as u8 as f32 {
            continue;
        }
        let p = v.map(|v| Vec3::from(v.pos));
        let area = (p[1] - p[0]).cross(p[2] - p[0]);
        let n = v.map(|v| Vec3::from(v.normal)).iter().sum::<Vec3>();
        total += area.length();
        if area.length() > 1e-5 && area.normalize().dot(n).abs() < 0.6 {
            folded += area.length();
        }
    }
    assert!(folded / total < 0.004, "{}", folded / total);
}

#[test]
fn joy_two_front_plate_is_flat() {
    let mut mesh = Mesh::default();
    mesh.joy_two_shell(1., &Arc::new(BODY));
    let top = mesh.vertices.iter().filter(|v| v.normal[2] > 0.9999);
    assert!(top.clone().count() > 50);
    assert!(top.into_iter().all(|v| (v.pos[2] - FRONT).abs() < 0.23));
}

#[test]
fn shoulder_letters_are_only_in_the_mesh() {
    // The shader engraves its own legend in this window wherever the second
    // UV reaches one, which would double the modelled letters.
    let mut mesh = Mesh::default();
    mesh.joy_two_body(1.);
    let mut seen = 0;
    for v in &mesh.vertices {
        if v.pos[1] > 50. && (v.pos[0] - 116.4).abs() < 4. {
            assert!(v.uv[1] < 1.);
            seen += 1;
        }
    }
    assert!(seen > 1000);
}
