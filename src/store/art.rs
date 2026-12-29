use super::*;
use base64::{Engine, engine::general_purpose::STANDARD};
use sha2::{Digest, Sha256};

#[derive(Default)]
pub(super) struct Art {
    cache: HashMap<String, Option<TextureHandle>>,
    saved: HashMap<[u8; 32], Option<TextureHandle>>,
    active: usize,
    pub details: HashMap<String, Details>,
}
#[derive(Default)]
pub(crate) struct Details {
    pub notes: String,
    pub images: Vec<String>,
    pub loading: bool,
}

// Only the already-decoded, downsampled app icon is saved. Re-encoding
// strips original metadata and keeps local art separate from publisher URLs.
const ICON_PX: u32 = 72;
const MAX_ICON: usize = 16 * 1024;
const MAX_THUMBNAILS: usize = 2 * 1024 * 1024;

pub(super) fn thumbnails(apps: &[Installed]) -> BTreeMap<String, String> {
    let mut images = BTreeMap::new();
    let mut remaining = MAX_THUMBNAILS;
    for app in apps {
        let Some(bytes) = app.icon.as_deref() else {
            continue;
        };
        if bytes.len() != (ICON_PX * ICON_PX * 4) as usize {
            continue;
        }
        let mut jpeg = Vec::new();
        let rgb: Vec<_> = bytes
            .chunks_exact(4)
            .flat_map(|rgba| rgba[..3].iter().copied())
            .collect();
        if image::codecs::jpeg::JpegEncoder::new_with_quality(&mut jpeg, 86)
            .encode(&rgb, ICON_PX, ICON_PX, image::ExtendedColorType::Rgb8)
            .is_err()
        {
            continue;
        }
        let data = STANDARD.encode(jpeg);
        if data.len() > MAX_ICON {
            continue;
        }
        let Some(next) = remaining.checked_sub(app.path.len() + data.len()) else {
            break;
        };
        remaining = next;
        images.insert(app.path.clone(), data);
    }
    images
}

impl Saved {
    pub(super) fn limit_thumbnails(&mut self) {
        // Favor the active scan and then recent scans. Only thumbnails can
        // be evicted here. App and profile metadata are always preserved.
        let mut budget = MAX_THUMBNAILS;
        let mut order: Vec<_> = (0..self.profiles.len()).collect();
        order.sort_by_key(|&i| (i != self.selected, std::cmp::Reverse(self.profiles[i].date)));
        for i in order {
            self.profiles[i].thumbnails.retain(|path, data| {
                if data.is_empty() || data.len() > MAX_ICON {
                    return false;
                }
                let Some(next) = budget.checked_sub(path.len() + data.len()) else {
                    return false;
                };
                budget = next;
                true
            });
        }
    }
}

fn decode_thumbnail(text: &str) -> Option<ColorImage> {
    if text.len() > MAX_ICON {
        return None;
    }
    let bytes = STANDARD.decode(text).ok()?;
    use image::{ImageDecoder, codecs::jpeg::JpegDecoder};
    let decoder = JpegDecoder::new(std::io::Cursor::new(bytes)).ok()?;
    if decoder.dimensions() != (ICON_PX, ICON_PX) {
        return None;
    }
    let rgb = image::DynamicImage::from_decoder(decoder).ok()?.into_rgb8();
    Some(ColorImage::from_rgb([ICON_PX as usize; 2], rgb.as_raw()))
}

impl Art {
    pub(super) fn saved_icon(&mut self, ctx: &Context, encoded: &str) -> Option<TextureHandle> {
        let key: [u8; 32] = Sha256::digest(encoded.as_bytes()).into();
        if self.saved.len() >= 256 && !self.saved.contains_key(&key) {
            self.saved.clear();
        }
        self.saved
            .entry(key)
            .or_insert_with(|| {
                decode_thumbnail(encoded)
                    .map(|img| ctx.load_texture("Saved app icon", img, TextureOptions::LINEAR))
            })
            .clone()
    }
}

fn trusted(url: &str) -> bool {
    [
        "https://raw.githubusercontent.com/",
        "https://github.com/",
        "https://gitlab.com/",
        "https://user-images.githubusercontent.com/",
    ]
    .iter()
    .any(|base| url.starts_with(base))
        && url.len() < 1500
        && !url.contains("..")
}
fn get(url: &str, limit: u64) -> Option<Vec<u8>> {
    let agent = ureq::Agent::new_with_config(
        ureq::Agent::config_builder()
            .https_only(true)
            .timeout_global(Some(Duration::from_secs(8)))
            .build(),
    );
    agent
        .get(url)
        .header("User-Agent", "Orbit-Switch")
        .call()
        .ok()?
        .body_mut()
        .with_config()
        .limit(limit)
        .read_to_vec()
        .ok()
}
fn load(url: &str, large: bool, local: bool) -> Option<ColorImage> {
    if !trusted(url) {
        return None;
    }
    let root = homebrew::cache().join("Artwork");
    let path = root.join(format!("{:x}", Sha256::digest(url.as_bytes())));
    let saved = fs::read(&path).ok().filter(|b| b.len() <= 6_000_000);
    let save = saved.is_none();
    let bytes = saved.or_else(|| if local { None } else { get(url, 6_000_000) })?;
    let mut reader = image::ImageReader::new(std::io::Cursor::new(&bytes))
        .with_guessed_format()
        .ok()?;
    let mut limits = image::Limits::default();
    limits.max_image_width = Some(4096);
    limits.max_image_height = Some(4096);
    limits.max_alloc = Some(64000000);
    reader.limits(limits);
    let size = if large { 1000 } else { 160 };
    let image = reader.decode().ok()?.thumbnail(size, size).into_rgba8();
    if save && fs::create_dir_all(root).is_ok() {
        let _ = fs::write(path, bytes);
    }
    Some(ColorImage::from_rgba_unmultiplied(
        [image.width() as usize, image.height() as usize],
        image.as_raw(),
    ))
}
impl Art {
    pub fn received(&mut self, ctx: &Context, url: String, pixels: Option<ColorImage>) {
        self.active = self.active.saturating_sub(1);
        self.cache.insert(
            url,
            pixels.map(|img| ctx.load_texture("Publisher artwork", img, TextureOptions::LINEAR)),
        );
    }
}
impl App {
    pub(super) fn artwork(&mut self, url: &str, large: bool) -> Option<TextureHandle> {
        if url.is_empty() {
            return None;
        }
        if let Some(t) = self.store.art.cache.get(url) {
            return t.clone();
        }
        if self.store.art.active >= 5 {
            return None;
        }
        self.store.art.cache.insert(url.into(), None);
        self.store.art.active += 1;
        let url = url.to_owned();
        let local = self.shot.is_some() && std::env::var_os("ORBIT_STORE_ART").is_none();
        self.background(move || {
            let img = load(&url, large, local);
            Message::Store(Event::Art(url, img))
        });
        None
    }
    pub(super) fn publisher_details(&mut self, p: &Package) {
        if self.store.art.details.contains_key(p.id()) || self.shot.is_some() {
            return;
        }
        let id = p.id().to_string();
        let url = p.website().to_owned();
        let tag = p.asset.release_tag.clone();
        self.store.art.details.insert(
            id.clone(),
            Details {
                loading: true,
                ..Default::default()
            },
        );
        self.background(move || {
            let mut result = Details::default();
            if let Some(repo) = url.strip_prefix("https://github.com/") {
                if tag
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b"._-+".contains(&b))
                    && let Some(bytes) = get(
                        &format!("https://api.github.com/repos/{repo}/releases/tags/{tag}"),
                        1_000_000,
                    )
                    && let Ok(json) = serde_json::from_slice::<serde_json::Value>(&bytes)
                {
                    result.notes = json["body"]
                        .as_str()
                        .unwrap_or_default()
                        .chars()
                        .take(8000)
                        .collect();
                }
                let root = format!("https://raw.githubusercontent.com/{repo}/HEAD");
                if let Some(bytes) = get(&format!("{root}/README.md"), 512000) {
                    for line in String::from_utf8_lossy(&bytes).lines() {
                        let Some(path) = line
                            .split_once("![")
                            .and_then(|(_, t)| t.split_once("]("))
                            .and_then(|(_, t)| t.split_once(')'))
                            .map(|(path, _)| path)
                            .or_else(|| {
                                line.split_once("src=\"")
                                    .and_then(|(_, t)| t.split_once('"'))
                                    .map(|(path, _)| path)
                            })
                        else {
                            continue;
                        };
                        let lower = path.to_lowercase();
                        if ["badge", "logo", "icon", "shield"]
                            .iter()
                            .any(|s| lower.contains(s))
                        {
                            continue;
                        }
                        if ![".jpg", ".jpeg", ".png"].iter().any(|s| lower.ends_with(s))
                            && !lower.contains("user-attachments/assets/")
                        {
                            continue;
                        }
                        let image = if path.starts_with("https://") {
                            path.to_owned()
                        } else {
                            format!("{root}/{}", path.trim_start_matches("./"))
                        };
                        if trusted(&image) && !result.images.contains(&image) {
                            result.images.push(image);
                        }
                        if result.images.len() == 4 {
                            break;
                        }
                    }
                }
            }
            Message::Store(Event::Details(id, result))
        })
    }
}
