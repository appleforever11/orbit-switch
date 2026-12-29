//! Compile the same gallery as the Mac editor into independent strips.
//! Inflate at most one strip between checks of the USB completion events.
#[path = "../src/themes/draw.rs"]
mod draw;
use crate::palettes::*;
use miniz_oxide::deflate::compress_to_vec_zlib;
use std::{fs, path::Path};
pub fn build(out: &Path) {
    let mut manifest = String::from("[");
    for style in STYLES {
        let art = draw::background(style, None, 22);
        let home = draw::home(&art, style.accent);
        let mut rgb = Vec::with_capacity((WIDTH * HEIGHT * 3) as usize);
        // Bottom-up BGR, the same format as a personal Preview.bmp.
        for row in home.rows().rev() {
            for p in row {
                rgb.extend_from_slice(&[p[2], p[1], p[0]]);
            }
        }
        for (band, chunk) in rgb.as_chunks::<{ 1280 * 60 * 3 }>().0.iter().enumerate() {
            let name = format!("{}-{band}.z", style.name);
            fs::write(out.join(&name), compress_to_vec_zlib(chunk, 6)).unwrap();
            manifest.push_str(&format!(
                "include_bytes!(concat!(env!(\"OUT_DIR\"), \"/{name}\")),"
            ));
        }
    }
    manifest.push(']');
    fs::write(out.join("themes.rs"), manifest).unwrap();
}
