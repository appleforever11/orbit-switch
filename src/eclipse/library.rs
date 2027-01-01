//! Read-only local library. Scan only Orbit's private capture folder, never the
//! user's movie library. Decode at most one poster at a time, for visible rows.
#[cfg(unix)] use std::os::unix::fs::MetadataExt;
use crate::ui::{INK, MUTED, hit, icon, txt};
use eframe::egui::*;
use std::{
    cmp::Reverse,
    collections::{BinaryHeap, VecDeque},
    fs, io,

    path::{Path, PathBuf},
    sync::mpsc::{self, Receiver, TryRecvError},
    time::{Duration, Instant, SystemTime},
};

const GOLD: Color32 = Color32::from_rgb(255, 210, 147);
const MAX_ITEMS: usize = 2048;
const MAX_POSTERS: usize = 40;
const WIDTH: usize = 320;
const HEIGHT: usize = 180;
const POLL: Duration = Duration::from_secs(6);

#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
struct Item {
    modified: SystemTime,
    path: PathBuf,
    size: u64,
    inode: u64,
}

fn supported(path: &Path) -> bool {
    let Some(id) = path
        .file_stem()
        .and_then(|s| s.to_str())
        .and_then(|s| s.strip_prefix("Orbit-"))
    else {
        return false;
    };
    id.len() == 16
        && id.bytes().all(|b| b.is_ascii_hexdigit())
        && matches!(
            path.extension().and_then(|s| s.to_str()),
            Some("png" | "mp4")
        )
}

impl Item {
    fn inspect(path: PathBuf) -> Option<Self> {
        if !supported(&path) {
            return None;
        }
        let meta = path.symlink_metadata().ok()?;
        if !meta.is_file() || meta.len() == 0 {
            return None;
        }
        Some(Self {
            modified: meta.modified().ok()?,
            path,
            size: meta.len(),
            #[cfg(unix)]
            inode: meta.ino(),
            #[cfg(windows)]
            inode:meta.created().ok()?.duration_since(SystemTime::UNIX_EPOCH).ok()?.as_nanos() as u64,
        })
    }
    fn still(&self) -> bool {
        self.path.extension().is_some_and(|ext| ext == "png")
    }
    fn label(&self) -> String {
        let date = chrono::DateTime::<chrono::Local>::from(self.modified);
        date.format("%b %-d · %-I:%M %p").to_string()
    }
    fn current(&self) -> bool {
        Self::inspect(self.path.clone()).as_ref() == Some(self)
    }
}

#[derive(Default)]
struct Scan {
    items: Vec<Item>,
    total: usize,
}

fn scan(dir: &Path) -> io::Result<Scan> {
    let mut newest = BinaryHeap::new();
    let mut total = 0;
    for entry in fs::read_dir(dir)? {
        let Some(item) = entry.ok().and_then(|e| Item::inspect(e.path())) else {
            continue;
        };
        total += 1;
        newest.push(Reverse(item));
        if newest.len() > MAX_ITEMS {
            newest.pop();
        }
    }
    Ok(Scan {
        items: newest.into_sorted_vec().into_iter().map(|i| i.0).collect(),
        total,
    })
}

fn private_folder() -> io::Result<Option<PathBuf>> {
    let home = std::env::var_os("HOME")
        .map(PathBuf::from)
        .ok_or(io::ErrorKind::NotFound)?;
    let mut path = home.clone();
    #[cfg(unix)] let uid = home.metadata()?.uid();
    for name in [".orbit-usb", "Captures"] {
        path.push(name);
        let meta = match fs::symlink_metadata(&path) {
            Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(None),
            result => result?,
        };
        #[cfg(unix)]
        let invalid=!meta.is_dir() || meta.uid()!=uid || meta.mode()&0o077!=0;
        #[cfg(windows)]
        let invalid=!meta.is_dir()||!crate::platform::ordinary(&meta);
        if invalid {
            return Err(io::Error::new(
                io::ErrorKind::PermissionDenied,
                "Orbit needs a private captures folder.",
            ));
        }
    }
    Ok(Some(path))
}

struct Preview {
    image: ColorImage,
    duration: Option<u64>,
}

fn still_image(item: &Item) -> Option<Preview> {
    if item.size > 64 * 1024 * 1024 {
        return None;
    }
    let mut decoder = image::ImageReader::with_format(
        io::BufReader::new(fs::File::open(&item.path).ok()?),
        image::ImageFormat::Png,
    );
    let mut limits = image::Limits::default();
    limits.max_image_width = Some(3840);
    limits.max_image_height = Some(2160);
    limits.max_alloc = Some(96 * 1024 * 1024);
    decoder.limits(limits);
    let img = decoder
        .decode()
        .ok()?
        .thumbnail(WIDTH as u32, HEIGHT as u32)
        .into_rgba8();
    Some(Preview {
        image: ColorImage::from_rgba_unmultiplied(
            [img.width() as usize, img.height() as usize],
            img.as_raw(),
        ),
        duration: None,
    })
}

#[cfg(target_os = "macos")]
fn movie_frame(path: &Path) -> Option<Preview> {
    use std::{
        ffi::{CString, c_char},
        os::unix::ffi::OsStrExt,
    };
    unsafe extern "C" {
        fn orbit_movie_poster(path: *const c_char, pixels: *mut u8, width: i32, height: i32)
        -> i64;
    }
    let name = CString::new(path.as_os_str().as_bytes()).ok()?;
    let mut pixels = vec![0; WIDTH * HEIGHT * 4];
    // SAFETY: the immutable C string and RGBA buffer live through the
    // synchronous decoder. No pointer is retained by AVFoundation.
    let ms = unsafe {
        orbit_movie_poster(
            name.as_ptr(),
            pixels.as_mut_ptr(),
            WIDTH as i32,
            HEIGHT as i32,
        )
    };
    (ms > 0).then(|| Preview {
        image: ColorImage::from_rgba_premultiplied([WIDTH, HEIGHT], &pixels),
        duration: Some(ms as u64),
    })
}
#[cfg(any(windows,target_os = "linux"))]
fn movie_frame(path: &Path) -> Option<Preview> {
    use crate::dockless::media_tools::run;
    use std::process::Command;
    // Force the local MOV/MP4 demuxer. A downloaded file cannot redirect
    // thumbnail extraction to a URL or a playlist.
    let input = ["-v", "error", "-protocol_whitelist", "file", "-f", "mov"];
    let probe = run(
        Command::new("ffprobe")
            .args(input)
            .args([
                "-select_streams",
                "v:0",
                "-show_entries",
                "stream=width,height:format=duration",
                "-of",
                "json",
                "-i",
            ])
            .arg(path),
        None,
        4096,
        Duration::from_secs(4),
    )
    .ok()?;
    let metadata: serde_json::Value = serde_json::from_slice(&probe).ok()?;
    let video = &metadata["streams"][0];
    let seconds = metadata["format"]["duration"]
        .as_str()?
        .parse::<f64>()
        .ok()?;
    if !seconds.is_finite()
        || seconds <= 0.
        || seconds > 604800.
        || !(1..=3840).contains(&video["width"].as_u64()?)
        || !(1..=2160).contains(&video["height"].as_u64()?)
    {
        return None;
    }
    let bytes = WIDTH * HEIGHT * 4;
    let vf = format!(
        "scale={WIDTH}:{HEIGHT}:force_original_aspect_ratio=decrease,pad={WIDTH}:{HEIGHT}:(ow-iw)/2:(oh-ih)/2:black"
    );
    let pixels = run(
        Command::new("ffmpeg")
            .args(input)
            .args(["-nostdin", "-threads", "1", "-filter_threads", "1", "-ss"])
            .arg(format!("{:.6}", (seconds * 0.25).min(1.)))
            .arg("-i")
            .arg(path)
            .args([
                "-map",
                "0:v:0",
                "-frames:v",
                "1",
                "-an",
                "-sn",
                "-dn",
                "-vf",
                &vf,
                "-pix_fmt",
                "rgba",
                "-threads",
                "1",
                "-f",
                "rawvideo",
                "pipe:1",
            ]),
        None,
        bytes,
        Duration::from_secs(8),
    )
    .ok()?;
    (pixels.len() == bytes).then(|| Preview {
        image: ColorImage::from_rgba_unmultiplied([WIDTH, HEIGHT], &pixels),
        duration: Some(((seconds * 1000.).round() as u64).max(1)),
    })
}

fn preview(item: &Item) -> Option<Preview> {
    if !item.current() {
        return None;
    }
    let thumb = if item.still() {
        still_image(item)
    } else {
        movie_frame(&item.path)
    }?;
    item.current().then_some(thumb)
}

fn duration(ms: u64) -> String {
    let secs = ms.div_ceil(1000);
    if secs >= 3600 {
        format!("{}:{:02}:{:02}", secs / 3600, secs / 60 % 60, secs % 60)
    } else {
        format!("{:02}:{:02}", secs / 60, secs % 60)
    }
}

enum Reply {
    Index(io::Result<Scan>),
    Image(Item, Option<Preview>),
}
struct Poster {
    key: Item,
    display: Option<TextureHandle>,
    duration: Option<u64>,
}

#[derive(Default)]
pub(super) struct Library {
    scan: Scan,
    pending: Option<Receiver<Reply>>,
    next: Option<Instant>,
    posters: VecDeque<Poster>,
    error: String,
}

impl Library {
    pub(super) fn refresh(&mut self) {
        self.next = None;
    }
    fn spawn(&mut self, ui: &Ui, job: impl FnOnce() -> Reply + Send + 'static) {
        let ctx = ui.ctx().clone();
        let (tx, rx) = mpsc::channel();
        match std::thread::Builder::new()
            .name("Orbit Library".into())
            .spawn(move || {
                let _ = tx.send(job());
                ctx.request_repaint()
            }) {
            Ok(_) => self.pending = Some(rx),
            Err(_) => self.error = "Could not start the capture reader.".into(),
        }
    }
    fn poll(&mut self, ui: &Ui) {
        if cfg!(test) || std::env::var_os("ORBIT_CAPTURE").is_some() {
            return;
        }
        if let Some(rx) = &self.pending {
            match rx.try_recv() {
                Err(TryRecvError::Empty) => {
                    ui.ctx().request_repaint_after(Duration::from_secs(1));
                    return;
                }
                Err(TryRecvError::Disconnected) => {
                    self.error = "Capture reader interrupted.".into()
                }
                Ok(Reply::Index(Err(_))) => {
                    self.scan = Scan::default();
                    self.posters.clear();
                    self.error = "Could not read the private Captures folder.".into();
                }
                Ok(Reply::Index(Ok(index))) => {
                    self.error.clear();
                    self.posters.retain(|p| index.items.contains(&p.key));
                    self.scan = index;
                }
                Ok(Reply::Image(key, preview)) => {
                    let duration = preview.as_ref().and_then(|p| p.duration);
                    let display = preview.map(|p| {
                        ui.ctx()
                            .load_texture("Orbit capture", p.image, TextureOptions::LINEAR)
                    });
                    self.posters.push_front(Poster {
                        key,
                        display,
                        duration,
                    });
                    self.posters.truncate(MAX_POSTERS);
                }
            }
            self.pending = None;
        }
        let now = Instant::now();
        if self.next.is_none_or(|n| now >= n) {
            self.next = Some(now + POLL);
            self.spawn(ui, || {
                Reply::Index(private_folder().and_then(|path| {
                    path.as_deref()
                        .map(scan)
                        .unwrap_or_else(|| Ok(Scan::default()))
                }))
            });
        }
        if let Some(next) = self.next {
            ui.ctx()
                .request_repaint_after(next.saturating_duration_since(now));
        }
    }
    fn poster(&mut self, ui: &Ui, item: &Item) -> (Option<TextureHandle>, Option<u64>) {
        if let Some(index) = self.posters.iter().position(|p| p.key == *item) {
            let value = self.posters.remove(index).unwrap();
            let result = (value.display.clone(), value.duration);
            self.posters.push_front(value);
            return result;
        }
        if self.pending.is_none() && !cfg!(test) && std::env::var_os("ORBIT_CAPTURE").is_none() {
            let key = item.clone();
            self.spawn(ui, move || {
                let data = preview(&key);
                Reply::Image(key, data)
            });
        }
        (None, None)
    }
    fn open(&mut self, item: &Item, folder: bool) {
        let result = (|| -> io::Result<()> {
            let dir = private_folder()?.ok_or(io::ErrorKind::NotFound)?;
            if !item.current() || item.path.parent() != Some(&dir) {
                return Err(io::ErrorKind::NotFound.into());
            }
            #[cfg(target_os = "macos")]
            let mut cmd = std::process::Command::new("/usr/bin/open");
            #[cfg(not(target_os = "macos"))]
            let mut cmd = std::process::Command::new(if cfg!(windows){"explorer.exe"}else{"xdg-open"});
            let mut child = cmd.arg(if folder { &dir } else { &item.path }).spawn()?;
            std::thread::spawn(move || {
                let _ = child.wait();
            });
            Ok(())
        })();
        if result.is_err() {
            self.error = "Capture unavailable. Refresh the library.".into();
            self.refresh();
        }
    }
}

fn panel(ui: &Ui, rect: Rect) {
    ui.painter()
        .rect_filled(rect, 19, Color32::from_rgba_unmultiplied(34, 32, 54, 205));
    ui.painter().rect_stroke(
        rect,
        19,
        Stroke::new(1_f32, Color32::from_white_alpha(35)),
        StrokeKind::Inside,
    );
}

fn pill(ui: &Ui, rect: Rect, sym: &str, title: &str) -> bool {
    let hit = hit(ui, rect, title);
    let p = ui.painter();
    p.rect_filled(
        rect,
        10,
        Color32::from_white_alpha(if hit.hovered() { 38 } else { 16 }),
    );
    p.rect_stroke(
        rect,
        10,
        Stroke::new(1_f32, Color32::from_white_alpha(26)),
        StrokeKind::Inside,
    );
    icon(p, rect.left_center() + vec2(20., 0.), sym, 16., INK);
    txt(
        p,
        rect.left_center() + vec2(35., 0.),
        Align2::LEFT_CENTER,
        title,
        13.,
        INK,
        true,
    );
    hit.clicked()
}

fn poster_rect(
    ui: &Ui,
    r: Rect,
    texture: Option<&TextureHandle>,
    still: bool,
    badge: Option<&str>,
    hover: bool,
) {
    let p = ui.painter();
    p.rect_filled(r, 11, Color32::from_rgb(21, 20, 36));
    if let Some(tex) = texture {
        let src = tex.size_vec2();
        let size = src * (r.width() / src.x).max(r.height() / src.y);
        let uv = Rect::from_center_size(pos2(0.5, 0.5), r.size() / size);
        Image::new(tex).uv(uv).corner_radius(11).paint_at(ui, r);
    } else {
        icon(
            p,
            r.center(),
            if still { "image" } else { "play" },
            22.,
            MUTED,
        );
    }
    if let Some(text) = badge {
        let size = vec2(15. + 7. * text.chars().count() as f32, 20.);
        let label = Rect::from_min_size(r.max - vec2(6., 6.) - size, size);
        p.rect_filled(label, 6, Color32::from_black_alpha(186));
        txt(
            p,
            label.center(),
            Align2::CENTER_CENTER,
            text,
            11.,
            Color32::WHITE,
            true,
        );
    }
    p.rect_stroke(
        r,
        11,
        Stroke::new(
            if hover { 1.5_f32 } else { 1_f32 },
            if hover {
                GOLD
            } else {
                Color32::from_white_alpha(42)
            },
        ),
        StrokeKind::Inside,
    );
}

impl Library {
    fn draw_one(&mut self, ui: &Ui, area: Rect, index: usize, compact: bool) {
        if !ui.is_rect_visible(area) {
            return;
        }
        let Some(item) = self.scan.items.get(index).cloned() else {
            return;
        };
        let name = item.label();
        let still = item.still();
        let kind = if still { "Screenshot" } else { "Clip" };
        let file = item.path.file_name().unwrap_or_default().to_string_lossy();
        let r = hit(ui, area, &format!("Open {kind} {name} · {file}")).on_hover_text(format!(
            "{file}  ·  {}\nOpen {kind}",
            crate::library::units(item.size)
        ));
        let (preview, ms) = self.poster(ui, &item);
        let badge = ms
            .map(duration)
            .unwrap_or_else(|| if still { "Still" } else { "MP4" }.to_owned());
        let p = ui.painter().with_clip_rect(ui.clip_rect().intersect(area));
        let text = if r.hovered() { GOLD } else { INK };
        if compact {
            let width = (area.width() * 0.34).min(93.);
            let image = Rect::from_center_size(
                area.left_center() + vec2(width * 0.5, 0.),
                vec2(width, (width * 0.605).min(area.height() - 2.)),
            );
            poster_rect(ui, image, preview.as_ref(), still, None, r.hovered());
            let start = image.right_center() + vec2(11., 0.);
            txt(
                &p,
                start - vec2(0., 10.),
                Align2::LEFT_CENTER,
                kind,
                13.,
                text,
                true,
            );
            txt(
                &p,
                start + vec2(0., 10.),
                Align2::LEFT_CENTER,
                &badge,
                11.,
                MUTED,
                false,
            );
            icon(
                &p,
                area.right_center() - vec2(10., 0.),
                if still { "image" } else { "play" },
                14.,
                text,
            );
        } else {
            let image = Rect::from_min_max(area.min, area.max - vec2(0., 25.));
            poster_rect(
                ui,
                image,
                preview.as_ref(),
                still,
                Some(&badge),
                r.hovered(),
            );
            txt(
                &p,
                image.left_bottom() + vec2(0., 14.),
                Align2::LEFT_CENTER,
                name,
                12.5,
                text,
                true,
            );
        }
        if r.clicked() {
            self.open(&item, false);
        }
    }

    fn empty(&self, ui: &Ui, area: Rect, compact: bool) {
        let p = ui.painter().with_clip_rect(ui.clip_rect().intersect(area));
        let label = if !self.error.is_empty() {
            self.error.as_str()
        } else if self.pending.is_some() {
            "Checking captures…"
        } else {
            "No captures yet"
        };
        txt(
            &p,
            area.center() - vec2(0., 12.),
            Align2::CENTER_CENTER,
            label,
            if compact { 13. } else { 15. },
            INK,
            true,
        );
        if self.error.is_empty() {
            txt(
                &p,
                area.center() + vec2(0., 12.),
                Align2::CENTER_CENTER,
                if compact {
                    "Record a clip in Studio."
                } else {
                    "Screenshots, recordings and replays appear here."
                },
                12.,
                MUTED,
                false,
            );
        }
    }

    pub(super) fn strip(&mut self, ui: &mut Ui, rect: Rect) -> bool {
        self.poll(ui);
        let head = Rect::from_min_size(rect.min, vec2(rect.width(), 25.));
        let p = ui.painter();
        txt(
            p,
            head.left_center(),
            Align2::LEFT_CENTER,
            "Recent captures",
            if rect.width() < 680. { 16. } else { 19. },
            INK,
            true,
        );
        let more = hit(
            ui,
            Rect::from_min_size(head.right_top() - vec2(85., 0.), vec2(85., head.height())),
            "View all local captures",
        );
        let color = if more.hovered() { Color32::WHITE } else { GOLD };
        txt(
            p,
            head.right_center() - vec2(18., 0.),
            Align2::RIGHT_CENTER,
            "View all",
            13.,
            color,
            true,
        );
        icon(
            p,
            head.right_center() - vec2(7., 0.),
            "chevron-right",
            14.,
            color,
        );
        let area = Rect::from_min_max(rect.min + vec2(0., 32.), rect.max);
        if self.scan.items.is_empty() {
            panel(ui, area);
            self.empty(ui, area, false);
        } else {
            let gap = 12.;
            let width = (area.width() - 3. * gap) / 4.;
            for i in 0..4 {
                let r = Rect::from_min_size(
                    area.min + vec2(i as f32 * (width + gap), 0.),
                    vec2(width, area.height().min(width * 0.625 + 25.)),
                );
                self.draw_one(ui, r, i, false)
            }
        }
        more.clicked()
    }

    pub(super) fn latest(&mut self, ui: &Ui, rect: Rect) {
        self.poll(ui);
        if self.scan.items.is_empty() {
            self.empty(ui, rect, true);
            return;
        }
        let height = (rect.height() - 6.) * 0.5;
        for i in 0..2 {
            let r = Rect::from_min_size(
                rect.min + vec2(0., (height + 6.) * i as f32),
                vec2(rect.width(), height),
            );
            self.draw_one(ui, r, i, true);
        }
    }

    pub(super) fn show(&mut self, ui: &mut Ui, rect: Rect) -> bool {
        self.poll(ui);
        let compact = rect.width() < 990. || rect.height() < 565.;
        let pad = if compact { 17. } else { 25. };
        let heading = if compact { 57. } else { 72. };
        let p = ui.painter();
        txt(
            p,
            rect.min + vec2(0., 19.),
            Align2::LEFT_CENTER,
            "Capture library",
            if compact { 30. } else { 37. },
            INK,
            true,
        );
        let count = self.scan.total;
        let host = if cfg!(target_os = "macos") {
            "On this Mac"
        } else {
            "On this computer"
        };
        let summary = if !self.error.is_empty() {
            self.error.clone()
        } else if count > MAX_ITEMS {
            format!("{host} · Latest {MAX_ITEMS} of {count}")
        } else if count == 1 {
            format!("{host} · 1 item")
        } else {
            format!("{host} · {count} items")
        };
        txt(
            p,
            rect.right_top() + vec2(0., 24.),
            Align2::RIGHT_CENTER,
            summary,
            13.,
            MUTED,
            false,
        );
        let surface = Rect::from_min_max(rect.min + vec2(0., heading), rect.max);
        panel(ui, surface);
        let inner = surface.shrink(pad);
        let height = if compact { 35. } else { 40. };
        let at = inner.min + vec2(0., height * 0.5);
        txt(
            ui.painter(),
            at,
            Align2::LEFT_CENTER,
            "Recent captures",
            18.,
            INK,
            true,
        );
        let right = inner.right_top();
        let open = pill(
            ui,
            Rect::from_min_size(right - vec2(127., 0.), vec2(127., height)),
            "monitor",
            "Open Studio",
        );
        if let Some(item) = self.scan.items.first().cloned()
            && pill(
                ui,
                Rect::from_min_size(right - vec2(267., 0.), vec2(130., height)),
                "folder-open",
                "Open folder",
            )
        {
            self.open(&item, true);
        }
        let area = Rect::from_min_max(inner.min + vec2(0., height + 16.), inner.max);
        if self.scan.items.is_empty() {
            self.empty(ui, area, false);
            return open;
        }
        let mut grid = ui.new_child(
            UiBuilder::new()
                .max_rect(area)
                .id_salt("local_capture_library")
                .layout(Layout::top_down(Align::Min)),
        );
        grid.set_clip_rect(area.intersect(ui.clip_rect()));
        grid.spacing_mut().item_spacing.y = if compact { 13. } else { 19. };
        let columns = if area.width() < 780. { 3 } else { 4 };
        let rows = self.scan.items.len().div_ceil(columns);
        let gap = 15.;
        let width = (area.width() - 15. - (columns - 1) as f32 * gap) / columns as f32;
        let row_height = width * 9. / 16. + 25.;
        ScrollArea::vertical()
            .id_salt("recent_grid")
            .auto_shrink([false, false])
            .show_rows(&mut grid, row_height, rows, |ui, range| {
                for row in range {
                    let full = ui
                        .allocate_exact_size(vec2(ui.available_width(), row_height), Sense::hover())
                        .0;
                    for col in 0..columns {
                        let r = Rect::from_min_size(
                            full.min + vec2(col as f32 * (width + gap), 0.),
                            vec2(width, row_height),
                        );
                        self.draw_one(ui, r, row * columns + col, false);
                    }
                }
            });
        open
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn captures_only_and_newest_first() -> io::Result<()> {
        let tmp = tempfile::tempdir()?;
        let path = |s: &str| tmp.path().join(s);
        let older = path("Orbit-0123456789abcdef.png");
        let latest = path("Orbit-cafe002f0123abcd.mp4");
        fs::write(&older, b"image")?;
        fs::File::open(&older)?
            .set_modified(SystemTime::UNIX_EPOCH + Duration::from_secs(1_690_000_000))?;
        fs::write(&latest, b"movie")?;
        for other in [
            "thumbnail.png",
            "Orbit-abcdefghijklmnop.png",
            "Orbit-0000000000000000.mkv",
            "Orbit-cafe002f0123abcd.mp4.part",
            "Orbit-00000000000000000.mp4",
        ] {
            fs::write(path(other), b"other")?;
        }
        fs::write(path("Orbit-0000000000000001.mp4"), b"")?;
        fs::create_dir(path("Orbit-0000000000000002.mp4"))?;
        std::os::unix::fs::symlink(&older, path("Orbit-0000000000000003.png"))?;
        let index = scan(tmp.path())?;
        assert_eq!(index.total, 2);
        assert_eq!(index.items[0].path, latest);
        assert_eq!(index.items[1].path, older);
        assert!(index.items[0].current());
        fs::write(&latest, b"movie replaced")?;
        assert!(!index.items[0].current());
        assert!(preview(&index.items[0]).is_none());
        Ok(())
    }

    #[test]
    fn poster_decoding_is_bounded_and_identified() -> anyhow::Result<()> {
        let tmp = tempfile::tempdir()?;
        let path = tmp.path().join("Orbit-b000000000000001.png");
        let image = image::RgbImage::from_pixel(640, 360, image::Rgb([40, 50, 100]));
        image.save(&path)?;
        let valid = Item::inspect(path.clone()).unwrap();
        let poster = preview(&valid).unwrap();
        assert_eq!(poster.image.size, [WIDTH, HEIGHT]);
        assert!(poster.duration.is_none());
        fs::write(&path, b"truncated")?;
        assert!(preview(&valid).is_none());
        assert!(preview(&Item::inspect(path).unwrap()).is_none());
        assert_eq!(duration(1_000), "00:01");
        assert_eq!(duration(68_000), "01:08");
        assert_eq!(duration(3_723_000), "1:02:03");
        Ok(())
    }

    #[test]
    fn strip_and_workspace_show_real_counts_without_device_access() {
        let ctx = Context::default();
        crate::ui::set_style(&ctx);
        let mut library = Library::default();
        let render = |library: &mut Library, full: bool| {
            let result =
                ctx.run(
                    RawInput {
                        screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(940., 610.))),
                        ..Default::default()
                    },
                    |ctx| {
                        CentralPanel::default().show(ctx, |ui| {
                            if full {
                                assert!(!library.show(
                                    ui,
                                    Rect::from_min_size(pos2(18., 22.), vec2(872., 501.))
                                ));
                            } else {
                                assert!(!library.strip(
                                    ui,
                                    Rect::from_min_size(pos2(18., 22.), vec2(580., 133.))
                                ));
                                library.latest(
                                    ui,
                                    Rect::from_min_size(pos2(620., 22.), vec2(228., 114.)),
                                );
                            }
                        });
                    },
                );
            result
                .shapes
                .iter()
                .filter_map(|s| match &s.shape {
                    Shape::Text(t) => Some(t.galley.text().to_owned()),
                    _ => None,
                })
                .collect::<Vec<_>>()
        };
        let empty = render(&mut library, false);
        assert!(empty.iter().any(|s| s == "No captures yet"));
        let item = Item {
            modified: SystemTime::now(),
            path: PathBuf::from("Orbit-0123456789abcdef.png"),
            size: 100,
            inode: 1,
        };
        library.scan.items.push(item.clone());
        library.scan.total = 1;
        let full = render(&mut library, true);
        assert!(full.iter().any(|s| s == "Open Studio"));
        assert!(full.iter().any(|s| s.ends_with("1 item")));
        assert!(full.iter().any(|s| s == "Still"));
        assert!(library.pending.is_none());
    }
}
