//! Local layout check with synthetic readings. Not a device capture.
use orbit_link::screen::{Connection, H, State, Surface, W, bmp};
use std::{fs::File, io::Write};
fn main() {
    let mut pixels = vec![0; W * H * 4];
    let state = State {
        usb: Connection::Streaming,
        battery: Some(75),
        colors: Some([0xff323232, 0xffaaaaaa, 0xff323232, 0xffaaaaaa]),
        ..Default::default()
    };
    Surface::new(&mut pixels, W * 4).render(state);
    let mut out = File::create(std::env::args().nth(1).expect("output.bmp")).unwrap();
    assert!(bmp(&pixels, W * 4, |b| out.write_all(b).is_ok()));
}
