//! Synthetic UI fixture for layout verification. No hardware access.
#[cfg(feature = "unified")]
fn main() {
    use orbit_link::screen::{H, Surface, W, bmp, dashboard::Dashboard};
    use std::{fs::File, io::Write};
    let mut pixels = vec![0; W * H * 4];
    let state = Dashboard {
        phase: 3,
        charge: 76,
        capacity: 256_000_000_000,
        free: 192_300_000_000,
        files: 11527,
        folders: 2049,
        sent: 1,
        colors: [0xffffc71b, 0xff131110, 0xff2936f1, 0xff090604],
        exchange: 1,
        ..Default::default()
    };
    let mut surface = Surface::new(&mut pixels, W * 4);
    if let Some(mode) = std::env::args().nth(2) {
        use orbit_link::screen::theme::{ThemeView, unpack};
        let mut bgr = vec![0; W * H * 3];
        for (index, band) in bgr
            .as_chunks_mut::<{ W * 60 * 3 }>()
            .0
            .iter_mut()
            .enumerate()
        {
            assert!(unpack(0, index, band));
        }
        let info = ThemeView {
            firmware: u32::MAX,
            appearance: 2,
            context: 2,
            details: u32::from(mode == "info"),
            exchange: 1,
            ..Default::default()
        };
        assert!(surface.theme(&bgr, info));
    } else {
        surface.dashboard(state);
    }
    let mut out = File::create(std::env::args().nth(1).expect("output.bmp")).unwrap();
    assert!(bmp(&pixels, W * 4, |b| out.write_all(b).is_ok()));
}
#[cfg(not(feature = "unified"))]
fn main() {
    eprintln!("Use --features unified to render the companion dashboard");
}
