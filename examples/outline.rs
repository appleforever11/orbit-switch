//! Reproduce the silhouette samples without distributing the reference PNG.
fn main() {
    let img = image::open(
        std::env::args_os()
            .nth(1)
            .expect("path to official Joy-Con 2 front PNG"),
    )
    .unwrap()
    .to_rgba8();
    assert_eq!(img.dimensions(), (2220, 1272));
    for sign in [1., -1.] {
        let mut points: Vec<(f32, f32)> = vec![];
        for row in 172..=1098 {
            let px = (720..1002).find(|&x| img[(x, row)].0[3] >= 128).unwrap();
            let x = (1001.5 - px as f32) / 8.;
            let y = (635.0 - row as f32) / 8. * sign;
            if y >= 0. {
                points.push((x, y));
            }
        }
        for col in 730..1002 {
            let mut range = (172..=1098).filter(|&y| img[(col, y)].0[3] >= 128);
            let row = if sign > 0. {
                range.next()
            } else {
                range.next_back()
            };
            if let Some(y) = row {
                points.push(((1001.5 - col as f32) / 8., (635. - y as f32) / 8. * sign));
            }
        }
        let mut line = vec![];
        for deg in (-35..=90).step_by(5) {
            let at = (deg as f32).to_radians();
            let (x, y) = *points
                .iter()
                .min_by_key(|(x, y)| (((y - 24.).atan2(*x) - at).abs() * 100000.) as i32)
                .unwrap();
            line.push(format!("({x:.2},{y:.2})"));
        }
        println!("[{}]", line.join(","));
    }
}
