//! Build a fresh hbmenu ZIP or a fixed-size console preview. Imported themes
//! contribute artwork only. Ignore their layouts, scripts and system files.
use anyhow::{Context, Result, ensure};
use image::{ImageFormat, RgbaImage, imageops::FilterType};
use std::{
    fs::File,
    io::{Cursor, Read, Write},
    path::Path,
};
use zip::{CompressionMethod, ZipArchive, ZipWriter, write::SimpleFileOptions};
mod draw;
pub use draw::{background, home};

mod palettes;
pub use palettes::*;

fn read_entry(zip: &mut ZipArchive<File>, key: &str, max: u64) -> Result<Vec<u8>> {
    let entry = zip.by_name(key)?;
    ensure!(
        entry.name_raw() == key.as_bytes()
            && entry.is_file()
            && !entry.encrypted()
            && entry.size() <= max,
        "Invalid or oversized {key}"
    );
    let size = entry.size();
    let mut data = Vec::new();
    entry.take(max + 1).read_to_end(&mut data)?;
    ensure!(data.len() as u64 == size, "Incomplete {key}");
    Ok(data)
}

pub fn import(path: &Path) -> Result<RgbaImage> {
    let file = File::open(path)?;
    ensure!(
        file.metadata()?.len() <= 32 * 1024 * 1024,
        "Choose a file under 32 MiB"
    );
    let is_nx = path
        .extension()
        .is_some_and(|e| e.eq_ignore_ascii_case("nxtheme"));
    let data = if is_nx {
        let mut zip = ZipArchive::new(file).context(
            "Only ZIP-based .nxtheme files are supported. For older themes choose the original wallpaper.",
        )?;
        ensure!(zip.len() <= 64, "Too many files in this theme");
        let manifest: serde_json::Value =
            serde_json::from_slice(&read_entry(&mut zip, "info.json", 65536)?)?;
        ensure!(manifest.is_object(), "Invalid theme manifest");
        let name = ["image.dds", "image.jpg", "image.png"]
            .into_iter()
            .find(|k| zip.index_for_name(k).is_some())
            .context("This theme has no supported background image. Layouts cannot be imported.")?;
        read_entry(&mut zip, name, 16 << 20)?
    } else {
        let mut data = Vec::new();
        file.take((32 << 20) + 1).read_to_end(&mut data)?;
        ensure!(data.len() <= 32 << 20, "File too large");
        data
    };
    let format = image::guess_format(&data)?;
    ensure!(
        matches!(format, ImageFormat::Jpeg | ImageFormat::Png)
            || (is_nx && format == ImageFormat::Dds),
        "Unsupported background format"
    );
    let mut reader = image::ImageReader::with_format(Cursor::new(data), format);
    let mut limits = image::Limits::default();
    limits.max_image_width = Some(8192);
    limits.max_image_height = Some(8192);
    limits.max_alloc = Some(192 << 20);
    reader.limits(limits);
    use image::ImageDecoder;
    let mut decoder = reader.into_decoder()?;
    let (w, h) = decoder.dimensions();
    ensure!(
        w > 0 && h > 0 && u64::from(w) * u64::from(h) <= 32_000_000,
        "Choose an image up to 32 megapixels"
    );
    let orient = decoder.orientation()?;
    let mut input = image::DynamicImage::from_decoder(decoder)?;
    input.apply_orientation(orient);
    // Crop before resampling so a tall panorama cannot allocate a huge
    // intermediate image when filling the 16:9 preview.
    let (w, h) = (input.width(), input.height());
    let (cw, ch) = (w.min((h * 16 / 9).max(1)), h.min((w * 9 / 16).max(1)));
    Ok(input
        .crop_imm((w - cw) / 2, (h - ch) / 2, cw, ch)
        .resize_exact(WIDTH, HEIGHT, FilterType::Lanczos3)
        .into_rgba8())
}

pub fn validate_name(name: &str) -> Result<()> {
    ensure!(
        (1..=36).contains(&name.len())
            && name.trim() == name
            && name
                .bytes()
                .all(|c| c.is_ascii_alphanumeric() || b" -_".contains(&c)),
        "Use 1–36 letters, numbers, spaces, dashes or underscores for the theme name."
    );
    Ok(())
}

fn hb_config(name: &str, [r, g, b]: Color) -> Result<String> {
    validate_name(name)?;
    let mut cfg =
        format!("themeInfo = {{ name = \"{name}\"; author = \"Orbit\"; version = \"1.0\"; }};\n");
    for mode in ["lightTheme", "darkTheme"] {
        cfg += &format!(
            r#"{mode} = {{
    textColor=(247,248,255,255);
    logoColor=(247,248,255,255);
    attentionTextColor=(255,213,153,255);
    backgroundColor=(16,17,34,255);
    highlightColor=({r},{g},{b},255);
    highlightGradientEdgeColor=(247,245,255,255);
    separatorColor=(144,152,178,255);
    borderColor=(35,37,59,255);
    borderTextColor=(255,255,255,255);
    progressBarColor=({r},{g},{b},255);
}};
"#
        );
    }
    cfg += include_str!("layout.cfg");
    Ok(cfg)
}

pub fn hb_zip(name: &str, art: &RgbaImage, accent: Color) -> Result<Vec<u8>> {
    let cfg = hb_config(name, accent)?;
    ensure!(
        art.dimensions() == (WIDTH, HEIGHT),
        "Invalid background size"
    );
    let mut zip = ZipWriter::new(Cursor::new(Vec::new()));
    let opts = SimpleFileOptions::default().compression_method(CompressionMethod::Stored);
    zip.start_file("theme.cfg", opts)?;
    zip.write_all(cfg.as_bytes())?;
    let rgb = image::DynamicImage::ImageRgba8(art.clone()).into_rgb8();
    for (path, image, format) in [
        (
            "icon.jpg",
            image::imageops::resize(
                &image::imageops::crop_imm(&rgb, 560, 0, 720, 720).to_image(),
                256,
                256,
                FilterType::Triangle,
            ),
            ImageFormat::Jpeg,
        ),
        ("background.png", rgb, ImageFormat::Png),
    ] {
        zip.start_file(path, opts)?;
        let mut cursor = Cursor::new(Vec::new());
        image.write_to(&mut cursor, format)?;
        zip.write_all(cursor.get_ref())?;
    }
    Ok(zip.finish()?.into_inner())
}

// Read by the NRO as an opaque, fixed-size 24-bit bitmap. No theme scripts,
// archive parsing, file names or executable content travel to the companion.
pub fn preview_bmp(screen: &RgbaImage) -> Result<Vec<u8>> {
    ensure!(screen.dimensions() == (WIDTH, HEIGHT));
    let mut data = Vec::with_capacity(54 + WIDTH as usize * HEIGHT as usize * 3);
    let len = WIDTH * HEIGHT * 3;
    data.extend(b"BM");
    for field in [
        len + 54,
        0,
        54,
        40,
        WIDTH,
        HEIGHT,
        24 << 16 | 1,
        0,
        len,
        0,
        0,
        0,
        0,
    ] {
        data.extend(field.to_le_bytes());
    }
    for row in screen.rows().rev() {
        for p in row {
            data.extend([p[2], p[1], p[0]]);
        }
    }
    Ok(data)
}

pub fn save_new(path: &Path, bytes: &[u8]) -> Result<()> {
    let mut out = tempfile::NamedTempFile::new_in(path.parent().context("Choose a folder")?)?;
    out.write_all(bytes)?;
    out.as_file_mut().sync_all()?;
    out.persist_noclobber(path)
        .context("Could not save. Choose an unused file name in a writable folder.")?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    use tempfile::tempdir;

    fn fixture(path: &Path, entries: &[(&str, &[u8])]) -> Result<()> {
        let mut z = ZipWriter::new(File::create(path)?);
        for &(name, bytes) in entries {
            z.start_file(
                name,
                SimpleFileOptions::default().compression_method(CompressionMethod::Deflated),
            )?;
            z.write_all(bytes)?;
        }
        z.finish()?;
        Ok(())
    }

    #[test]
    fn nxtheme_art_only_and_hbmenu_round_trip() -> Result<()> {
        let d = tempdir()?;
        let path = d.path().join("test.nxtheme");
        let image = include_bytes!("../../assets/Link.jpg");
        fixture(
            &path,
            &[
                (
                    "info.json",
                    br#"{"Version":20,"Target":"home","ThemeName":"Example"}"#,
                ),
                ("image.jpg", image),
                ("layout.json", b"ignored"),
                ("other.nro", b"ignored"),
                ("../settings.cfg", b"do not extract"),
            ],
        )?;
        let photo = import(&path)?;
        assert_eq!(photo.dimensions(), (WIDTH, HEIGHT));
        assert!(!d.path().join("layout.json").exists());
        assert!(!d.path().join("settings.cfg").exists());
        let art = background(STYLES[2], Some(&photo), 36);
        let zip = hb_zip("Night Test", &art, [1, 2, 3])?;
        let mut pkg = ZipArchive::new(Cursor::new(zip))?;
        assert_eq!(pkg.len(), 3);
        let mut cfg = String::new();
        pkg.by_name("theme.cfg")?.read_to_string(&mut cfg)?;
        assert!(cfg.contains("Night Test") && !cfg.contains("ignored"));
        assert_eq!(cfg.matches("highlightColor=(1,2,3,255)").count(), 2);
        let mut png = Vec::new();
        pkg.by_name("background.png")?.read_to_end(&mut png)?;
        assert_eq!(image::load_from_memory(&png)?.to_rgba8(), art);
        let mut jpg = Vec::new();
        pkg.by_name("icon.jpg")?.read_to_end(&mut jpg)?;
        assert_eq!(
            image::load_from_memory(&jpg)?.to_rgb8().dimensions(),
            (256, 256)
        );
        Ok(())
    }

    #[test]
    fn nxtheme_uses_dds_artwork() -> Result<()> {
        let d = tempdir()?;
        let path = d.path().join("blocks.NXTHEME");
        // A single solid-red, 4x4 DXT1 block.
        let mut dds = [0u8; 136];
        dds[..4].copy_from_slice(b"DDS ");
        for (offset, field) in [
            (4, 124u32),
            (8, 0x81007),
            (12, 4),
            (16, 4),
            (20, 8),
            (76, 32),
            (80, 4),
            (108, 0x1000),
        ] {
            dds[offset..offset + 4].copy_from_slice(&field.to_le_bytes());
        }
        dds[84..88].copy_from_slice(b"DXT1");
        dds[128..130].copy_from_slice(&0xf800u16.to_le_bytes());
        fixture(&path, &[("info.json", b"{}"), ("image.dds", &dds)])?;
        let image = import(&path)?;
        assert_eq!(image[(330, 200)].0, [255, 0, 0, 255]);
        Ok(())
    }

    #[test]
    fn reject_bad_packs_and_keep_prior_files() -> Result<()> {
        let d = tempdir()?;
        let path = d.path().join("test.nxtheme");
        fs::write(&path, b"Yaz0")?;
        assert!(import(&path).is_err());
        for entries in [
            vec![("info.json", &b"{}"[..]), ("layout.json", &b"{}"[..])],
            vec![("info.json", b"{}"), ("image.jpg", b"garbage")],
            vec![
                ("info.json", b"{}"),
                ("sub/image.jpg", include_bytes!("../../assets/Link.jpg")),
            ],
            vec![
                ("info.json", &[b' '; 65537]),
                ("image.jpg", include_bytes!("../../assets/Link.jpg")),
            ],
        ] {
            fixture(&path, &entries)?;
            assert!(import(&path).is_err());
        }
        for name in ["", "a/b", "ask\"", "a;evil", "..", " hi", "a\nb"] {
            assert!(validate_name(name).is_err());
        }
        let file = d.path().join("Preview.bmp");
        save_new(&file, b"prior")?;
        assert!(save_new(&file, b"new").is_err());
        assert_eq!(fs::read(file)?, b"prior");
        Ok(())
    }

    #[test]
    fn preview_uses_fixed_bgr_rows_and_opaque_pixels() -> Result<()> {
        let art = background(STYLES[0], None, 22);
        let view = home(&art, STYLES[0].accent);
        assert_ne!(art.get_pixel(71, 59), view.get_pixel(71, 59));
        let bmp = preview_bmp(&view)?;
        assert_eq!(&bmp[0..2], b"BM");
        assert_eq!(bmp.len(), 2764854);
        for (x, y) in [(0, 0), (479, 528), (1279, 719)] {
            let p = view[(x, y)].0;
            let offset = (54 + ((HEIGHT - y - 1) * WIDTH + x) * 3) as usize;
            assert_eq!(&bmp[offset..offset + 3], &[p[2], p[1], p[0]]);
        }
        assert!(preview_bmp(&RgbaImage::new(1, 1)).is_err());
        Ok(())
    }
}
