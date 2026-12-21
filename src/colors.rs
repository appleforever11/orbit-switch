use crate::render::Rgb;
use anyhow::{Result, ensure};
use image::imageops::FilterType;
use std::path::Path;
pub fn load(path: &Path) -> Result<image::DynamicImage> {
    let mut reader = image::ImageReader::open(path)?.with_guessed_format()?;
    let mut limits = image::Limits::default();
    limits.max_image_width = Some(12000);
    limits.max_image_height = Some(12000);
    reader.limits(limits);
    let mut decoder = reader.into_decoder()?;
    use image::ImageDecoder;
    let orient = decoder.orientation()?;
    let mut img = image::DynamicImage::from_decoder(decoder)?;
    img.apply_orientation(orient);
    Ok(img)
}
pub fn rings(img: &image::DynamicImage) -> Result<[Rgb; 2]> {
    let img = img.thumbnail(1350, 1350);
    let mut groups = [vec![], vec![]];
    let rgb = img.to_rgb8();
    for (x, y, p) in rgb.enumerate_pixels() {
        let fx = x as f32 / rgb.width() as f32;
        let fy = y as f32 / rgb.height() as f32;
        if (0.165..0.81).contains(&fx) || !(0.14..0.84).contains(&fy) {
            continue;
        }
        let c = p.0;
        let hi = *c.iter().max().unwrap();
        let lo = *c.iter().min().unwrap();
        if hi >= 125 && hi - lo > 42 {
            groups[(fx > 0.5) as usize].push((hi - lo, c));
        }
    }
    let mut pair = [[0; 3]; 2];
    for (slot, vals) in pair.iter_mut().zip(groups.iter_mut()) {
        ensure!(
            vals.len() >= 12,
            "No clear accent on both sides. Try a straight-on photo with the display off."
        );
        vals.sort_unstable_by_key(|v| std::cmp::Reverse(v.0));
        let n = (vals.len() / 3).clamp(10, 1200);
        for (i, ch) in slot.iter_mut().enumerate() {
            let mut channel: Vec<_> = vals[..n].iter().map(|v| v.1[i]).collect();
            channel.sort_unstable();
            *ch = channel[n / 2];
        }
    }
    Ok(pair)
}
pub fn wallpaper(img: &image::DynamicImage) -> image::RgbaImage {
    img.resize_to_fill(1920, 1080, FilterType::Lanczos3)
        .into_rgba8()
}

#[test]
fn photo_rejects_empty_and_separates_sides() {
    let mut img = image::RgbImage::new(230, 100);
    assert!(rings(&image::DynamicImage::ImageRgb8(img.clone())).is_err());
    for y in 30..70 {
        for x in 10..24 {
            img.put_pixel(x, y, image::Rgb([20, 178, 241]));
            img.put_pixel(x + 188, y, image::Rgb([243, 92, 38]));
        }
    }
    assert_eq!(
        rings(&image::DynamicImage::ImageRgb8(img)).unwrap(),
        [[20, 178, 241], [243, 92, 38]]
    );
}
