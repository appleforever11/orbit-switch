//! Make the bytes to sign or check a complete published update pair.
use orbit_link::update::*;
use std::{fs, io::Read};
fn main() {
    let paths: Vec<_> = std::env::args().collect();
    let model: u8 = paths[2].parse().unwrap();
    let bytes = fs::read(&paths[3]).unwrap();
    assert!((1..=2).contains(&model));
    assert!((128..=MAX_IMAGE).contains(&bytes.len()));
    assert_eq!(&bytes[16..20], b"NRO0");
    let base = u32::from_le_bytes(bytes[24..28].try_into().unwrap()) as usize;
    let asset = &bytes[base..];
    assert_eq!(&asset[..4], b"ASET");
    let offset = u64::from_le_bytes(asset[24..32].try_into().unwrap()) as usize;
    let nacp = &asset[offset..offset + 0x4000];
    let title = format!("Orbit Link - Switch {model}\0");
    assert!(nacp.starts_with(title.as_bytes()));
    assert!(nacp[0x3060..].starts_with(concat!(env!("CARGO_PKG_VERSION"), "\0").as_bytes()));
    match paths[1].as_str() {
        "prepare" => fs::write(&paths[4], payload(model, CURRENT, &bytes)).unwrap(),
        "verify" => {
            let release = verify(model, &fs::read(&paths[4]).unwrap()).unwrap();
            assert_eq!(release.version, CURRENT);
            let mut src = &bytes[..];
            release.validate(|buf| Ok(src.read(buf).unwrap())).unwrap();
            println!(
                "Switch {model} signature and {} bytes verified",
                release.size
            );
        }
        _ => panic!("Expected prepare or verify"),
    }
}
