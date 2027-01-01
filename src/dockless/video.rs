// OunceDVR 1.0.1 S2ST stream. Bulk transfer boundaries are independent of packets.
use super::*;
use std::io::{Read, Write};
use std::process::{Child, Command, Stdio};

fn short(p: &[u8], i: usize) -> usize {
    u16::from_le_bytes(p[i..i + 2].try_into().unwrap()) as usize
}
fn word(p: &[u8], i: usize) -> usize {
    u32::from_le_bytes(p[i..i + 4].try_into().unwrap()) as usize
}
fn jpeg(data: &[u8], w: usize, h: usize) -> Result<image::RgbImage> {
    let mut d =
        image::ImageReader::with_format(std::io::Cursor::new(data), image::ImageFormat::Jpeg);
    let mut limits = image::Limits::default();
    limits.max_image_width = Some(w as u32);
    limits.max_image_height = Some(h as u32);
    limits.max_alloc = Some(32000000);
    d.limits(limits);
    let pix = d.decode()?.into_rgb8();
    ensure!(
        pix.dimensions() == (w as u32, h as u32),
        "Unexpected JPEG dimensions"
    );
    Ok(pix)
}
#[derive(Default)]
pub(super) struct Video {
    bytes: Vec<u8>,
    canvas: Option<image::RgbImage>,
    decoder: Option<Decoder>,
    monitor: wifi::Monitor,
    last: Option<Instant>,
}
struct Decoder {
    child: Child,
    tx: mpsc::SyncSender<Vec<u8>>,
}
impl Drop for Decoder {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}
#[cfg(windows)]
pub(super) fn ffmpeg()->Result<&'static str>{Ok("ffmpeg.exe")}
#[cfg(unix)]
pub(super) fn ffmpeg() -> Result<&'static str> {
    use std::os::unix::fs::PermissionsExt;
    [
        #[cfg(target_os = "macos")]
        "/opt/homebrew/bin/ffmpeg",
        "/usr/local/bin/ffmpeg",
        "/usr/bin/ffmpeg",
    ]
    .into_iter()
    .find(|p| {
        std::fs::metadata(p).is_ok_and(|m| m.is_file() && m.permissions().mode() & 0o111 != 0)
    })
    .context("Install FFmpeg with H.264 support for game capture")
}
impl Decoder {
    fn new(state: Shared) -> Result<Self> {
        let preset = state.data.lock().unwrap().network.preset;
        let (w, h, fps) = match preset {
            Some(0) => (960, 540, 30),
            Some(1) => (1280, 720, 30),
            Some(2) => (1920, 1080, 60),
            _ => (960, 540, 15),
        };
        let filter = format!("fps={fps},scale={w}:{h}");
        let exe = ffmpeg()?;
        let mut child = Command::new(exe)
            .args([
                "-nostdin",
                "-loglevel",
                "error",
                "-protocol_whitelist",
                "pipe",
                "-f",
                "h264",
                "-probesize",
                "32768",
                "-analyzeduration",
                "0",
                "-threads",
                "2",
                "-flags",
                "low_delay",
                "-i",
                "pipe:0",
                "-an",
                "-vf",
                &filter,
                "-pix_fmt",
                "rgb24",
                "-f",
                "rawvideo",
                "pipe:1",
            ])
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()?;
        let mut input = child.stdin.take().unwrap();
        let mut output = child.stdout.take().unwrap();
        let (tx, rx) = mpsc::sync_channel::<Vec<u8>>(24);
        thread::spawn(move || {
            while let Ok(buf) = rx.recv() {
                if input.write_all(&buf).is_err() {
                    break;
                }
            }
        });
        thread::spawn(move || {
            let mut buf = vec![0; w * h * 3];
            while output.read_exact(&mut buf).is_ok() {
                let pic = image::RgbImage::from_raw(w as u32, h as u32, buf.clone()).unwrap();
                if state.data.lock().unwrap().studio.replay_on() {
                    let mut packet = vec![0u8; 16];
                    if image::codecs::jpeg::JpegEncoder::new_with_quality(&mut packet, 82)
                        .encode_image(&pic)
                        .is_ok()
                    {
                        let size = (packet.len() - 16) as u32;
                        packet[..8].copy_from_slice(b"S2ST\x01\0\x01\0");
                        packet[8..12].copy_from_slice(&size.to_le_bytes());
                        packet[12..14].copy_from_slice(&(h as u16).to_le_bytes());
                        packet[14..16].copy_from_slice(&(w as u16).to_le_bytes());
                        state.data.lock().unwrap().studio.packet(&packet, true);
                    }
                }
                state.publish(pic);
            }
        });
        Ok(Self { child, tx })
    }
}
impl Video {
    pub(super) fn push(&mut self, chunk: &[u8], s: &Shared) -> Result<()> {
        self.bytes.extend_from_slice(chunk);
        let mut offset = 0;
        s.data.lock().unwrap().studio.traffic(chunk.len());
        while self.bytes.len() - offset >= 8 {
            let rest = &self.bytes[offset..];
            if word(rest, 0) == 0x53573241 {
                let n = word(rest, 4);
                ensure!(
                    (4..=7680).contains(&n) && n.is_multiple_of(4),
                    "Invalid stereo audio packet"
                );
                if rest.len() < 8 + n {
                    break;
                }
                let pcm = &rest[8..8 + n];
                let (listen, buffer, delay) = {
                    let mut st = s.data.lock().unwrap();
                    st.studio.pcm(pcm);
                    (
                        st.wifi_input.is_some() && st.studio.listening() && !st.source_changed,
                        st.network.buffer_ms,
                        st.network.playback_delay(),
                    )
                };
                self.monitor.play(listen, pcm, buffer, delay);
                offset += 8 + n;
                continue;
            }
            if rest.len() < 16 {
                break;
            }
            let head = &self.bytes[offset..offset + 16];
            ensure!(&head[..4] == b"S2ST", "Invalid OunceDVR header");
            let codec = short(head, 4);
            let full = short(head, 6) & 1 != 0;
            let n = word(head, 8);
            let (w, h) = (short(head, 14), short(head, 12));
            ensure!(
                (1..=4194304).contains(&n) && (1..=1920).contains(&w) && (1..=1080).contains(&h),
                "Invalid video packet"
            );
            if self.bytes.len() - offset < n + 16 {
                break;
            }
            let data = &self.bytes[offset + 16..offset + 16 + n];
            offset += 16 + n;
            if codec == 2 {
                self.canvas = None;
                if self.decoder.is_none() {
                    self.decoder = Some(Decoder::new(s.clone())?);
                }
                self.decoder
                    .as_ref()
                    .unwrap()
                    .tx
                    .try_send(data.to_vec())
                    .map_err(|_| anyhow::anyhow!("H.264 decoder stalled"))?;
                continue;
            }
            if matches!(codec, 1 | 4) {
                s.data
                    .lock()
                    .unwrap()
                    .studio
                    .packet(&self.bytes[offset - n - 16..offset], full || codec == 1);
            }
            self.decoder = None;
            let decoding = Instant::now();
            match codec {
                1 => self.canvas = Some(jpeg(data, w, h)?),
                4 => {
                    if full {
                        self.canvas = Some(image::RgbImage::new(w as u32, h as u32));
                    }
                    let Some(canvas) = self.canvas.as_mut() else {
                        continue;
                    };
                    ensure!(
                        canvas.dimensions() == (w as u32, h as u32),
                        "Tile dimensions changed without refresh"
                    );
                    tiles(canvas, data, full)?;
                }
                _ => anyhow::bail!("Unsupported OunceDVR codec {codec}"),
            }
            {
                let mut st = s.data.lock().unwrap();
                let ms = decoding.elapsed().as_secs_f64() * 1000.;
                st.network.decode = Some(st.network.decode.map_or(ms, |d| d * 0.9 + ms * 0.1));
            }
            if let Some(img) = &self.canvas
                && (full
                    || self
                        .last
                        .is_none_or(|v| v.elapsed() >= Duration::from_millis(50))
                    || offset == self.bytes.len())
            {
                s.publish(img.clone());
                self.last = Some(Instant::now());
            } else {
                s.data.lock().unwrap().network.skipped += 1;
            }
        }
        self.bytes.drain(..offset);
        Ok(())
    }
}
fn tiles(canvas: &mut image::RgbImage, data: &[u8], full: bool) -> Result<()> {
    ensure!(data.len() >= 8, "Truncated tiles");
    let (count, hdr, sof) = (short(data, 0), short(data, 2), short(data, 4));
    ensure!(
        (1..=48).contains(&count) && sof + 2 <= hdr && 8 + hdr <= data.len(),
        "Invalid tile metadata"
    );
    let mut pos = 8 + hdr;
    let mut rects = Vec::new();
    let mut area = 0;
    for _ in 0..count {
        ensure!(pos + 12 <= data.len(), "Truncated tile");
        let (x, y, w, h, n) = (
            short(data, pos),
            short(data, pos + 2),
            short(data, pos + 4),
            short(data, pos + 6),
            word(data, pos + 8),
        );
        pos += 12;
        ensure!(
            n > 0
                && n <= data.len() - pos
                && w > 0
                && h > 0
                && x + w <= canvas.width() as usize
                && y + h <= canvas.height() as usize,
            "Tile outside frame"
        );
        for &(a, b, c, d) in &rects {
            ensure!(
                x + w <= a || y + h <= b || x >= c || y >= d,
                "Overlapping tiles"
            );
        }
        rects.push((x, y, x + w, y + h));
        area += w * h;
        let mut bytes = data[8..8 + hdr].to_vec();
        bytes[sof..sof + 2].copy_from_slice(&(h as u16).to_be_bytes());
        bytes.extend_from_slice(&data[pos..pos + n]);
        let tile = jpeg(&bytes, w, h)?;
        image::imageops::replace(canvas, &tile, x as i64, y as i64);
        pos += n;
    }
    ensure!(
        pos == data.len() && (!full || area == canvas.width() as usize * canvas.height() as usize),
        "Incomplete tile update"
    );
    Ok(())
}

#[test]
#[ignore = "Requires local FFmpeg with libx264"]
fn synthetic_game_stream() -> Result<()> {
    let generated = Command::new("ffmpeg")
        .args([
            "-loglevel",
            "error",
            "-f",
            "lavfi",
            "-i",
            "testsrc2=size=640x360:rate=30",
            "-frames:v",
            "50",
            "-vcodec",
            "libx264",
            "-preset",
            "ultrafast",
            "-f",
            "h264",
            "pipe:1",
        ])
        .output()?;
    ensure!(generated.status.success(), "No test generator");
    let data = generated.stdout;
    let mut packet = b"S2ST\x02\0\x01\0".to_vec();
    packet.extend_from_slice(&(data.len() as u32).to_le_bytes());
    packet.extend_from_slice(&[104, 1, 128, 2]);
    packet.extend(data);
    let mut v = Video::default();
    let s = Arc::new(Inner::default());
    for c in packet.chunks(4091) {
        v.push(c, &s)?;
    }
    for _ in 0..80 {
        if let Some((_, pic)) = &s.data.lock().unwrap().frame {
            assert_eq!(pic.dimensions(), (960, 540));
            assert!(pic.as_raw().iter().any(|&v| v > 100));
            return Ok(());
        }
        thread::sleep(Duration::from_millis(50));
    }
    bail!("No H264 frame")
}
