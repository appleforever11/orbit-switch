//! Linux capture backend. One private, timestamped Matroska stream carries both
//! RGB frames and PCM to the system encoder. No raw media files, second USB
//! reader or wall-clock timestamps (replay exports run faster than real time).
use super::*;
use std::{

    process::{Child, Command, Stdio},
    sync::{atomic::AtomicI64, mpsc::Receiver},
};
use tempfile::NamedTempFile;

// EBML tags have a variable byte width. Four bytes suffice for every Matroska
// element size here, including the largest allowed console frame.
fn header(buf: &mut Vec<u8>, tag: u32, len: usize) {
    buf.extend_from_slice(&tag.to_be_bytes()[tag.leading_zeros() as usize / 8..]);
    buf.extend_from_slice(&(0x1000_0000 | len as u32).to_be_bytes());
}
fn element(tag: u32, bytes: &[u8]) -> Vec<u8> {
    let mut b = Vec::with_capacity(8 + bytes.len());
    header(&mut b, tag, bytes.len());
    b.extend_from_slice(bytes);
    b
}
fn number(tag: u32, n: u32) -> Vec<u8> {
    element(
        tag,
        &n.to_be_bytes()[(n.leading_zeros() as usize / 8).min(3)..],
    )
}
fn tracks(w: u32, h: u32, fps: u32, audio: bool) -> Vec<u8> {
    let mut stream = element(
        0x1a45dfa3,
        &[
            number(0x4286, 1),
            number(0x42f7, 1),
            number(0x42f2, 4),
            number(0x42f3, 8),
            element(0x4282, b"matroska"),
            number(0x4287, 4),
            number(0x4285, 2),
        ]
        .concat(),
    );
    // Unknown segment size for streaming. Timecode scale is 1 µs.
    stream.extend_from_slice(&[0x18, 0x53, 0x80, 0x67, 1, 255, 255, 255, 255, 255, 255, 255]);
    stream.extend(element(
        0x1549a966,
        &[
            number(0x2ad7b1, 1000),
            element(0x4d80, b"Orbit"),
            element(0x5741, b"Orbit"),
        ]
        .concat(),
    ));
    let mut entries = element(
        0xae,
        &[
            number(0xd7, 1),
            number(0x73c5, 1),
            number(0x83, 1),
            element(0x86, b"V_UNCOMPRESSED"),
            number(0x23e383, 1_000_000_000 / fps),
            element(
                0xe0,
                &[
                    number(0xb0, w),
                    number(0xba, h),
                    element(0x2eb524, b"RGB\x18"),
                ]
                .concat(),
            ),
        ]
        .concat(),
    );
    if audio {
        entries.extend(element(
            0xae,
            &[
                number(0xd7, 2),
                number(0x73c5, 2),
                number(0x83, 2),
                element(0x86, b"A_PCM/INT/LIT"),
                element(
                    0xe1,
                    &[
                        element(0xb5, &48000f64.to_be_bytes()),
                        number(0x9f, 2),
                        number(0x6264, 16),
                    ]
                    .concat(),
                ),
            ]
            .concat(),
        ));
    }
    stream.extend(element(0x1654ae6b, &entries));
    stream
}
fn block(sink: &mut impl Write, track: u8, us: i64, bytes: &[u8]) -> Result<()> {
    ensure!(
        us >= 0 && bytes.len() < 0x0fff_ffff - 22,
        "Invalid recording packet"
    );
    // One cluster per sample. Timecode (13 bytes), SimpleBlock header (5)
    // and track number, relative timecode zero, keyframe flag (4).
    let mut prefix = Vec::with_capacity(30);
    header(&mut prefix, 0x1f43b675, 22 + bytes.len());
    header(&mut prefix, 0xe7, 8);
    prefix.extend_from_slice(&us.to_be_bytes());
    header(&mut prefix, 0xa3, 4 + bytes.len());
    prefix.extend_from_slice(&[0x80 | track, 0, 0, 0x80]);
    sink.write_all(&prefix)?;
    sink.write_all(bytes)?;
    Ok(())
}

// Each USB timestamp marks the *end* of a stereo packet. Like the native
// writer, cut off samples before the start or overlapping a previous packet.
fn pcm<'a>(next: &mut i64, us: i64, data: &'a [u8]) -> Option<(i64, &'a [u8])> {
    if data.is_empty() || !data.len().is_multiple_of(4) {
        return None;
    }
    let count = (data.len() / 4) as i64;
    let start = (us * 48 + 500) / 1000 - count;
    let overlap = *next - start;
    let cut = if overlap > 1 { overlap } else { 0 };
    if cut >= count {
        return None;
    }
    let at = if overlap >= -1 { *next } else { start };
    *next = at + count - cut;
    Some(((at * 1000 + 24) / 48, &data[cut as usize * 4..]))
}

struct Process(Child);
impl Drop for Process {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

pub(super) struct Encoder {
    path: PathBuf,
    temp: NamedTempFile,
    #[cfg(unix)]
    input: UnixStream,
    #[cfg(windows)]
    input: std::process::ChildStdin,
    process: Process,
    dims: (u32, u32),
    frame_us: i64,
    audio: bool,
}
impl Encoder {
    pub(super) fn open(
        path: PathBuf,
        w: i32,
        h: i32,
        fps: i32,
        rate: i32,
        audio: bool,
    ) -> Result<Self> {
        ensure!(
            w > 0 && h > 0 && fps > 0 && rate > 0,
            "Invalid recording settings"
        );
        let exe = video::ffmpeg()?;
        let encoders = media_tools::run(
            Command::new(exe).args(["-hide_banner", "-encoders"]),
            None,
            256 * 1024,
            Duration::from_secs(3),
        )
        .context("Could not query FFmpeg encoders")?;
        let encoders = String::from_utf8_lossy(&encoders);
        let available = |name: &str| {
            encoders
                .lines()
                .any(|line| line.split_whitespace().nth(1) == Some(name))
        };
        ensure!(
            available("libx264") && (!audio || available("aac")),
            "Install FFmpeg with libx264 and AAC encoders to record"
        );
        let temp = NamedTempFile::new_in(path.parent().context("Invalid capture folder")?)?;
        #[cfg(unix)]
        let (mut input, reader) = UnixStream::pair()?;
        #[cfg(unix)]
        input.set_write_timeout(Some(Duration::from_secs(10)))?;
        let mut cmd = Command::new(exe);
        cmd.args([
            "-nostdin",
            "-hide_banner",
            "-loglevel",
            "error",
            "-protocol_whitelist",
            "pipe",
            "-f",
            "matroska",
            "-probesize",
            "32768",
            "-analyzeduration",
            "1",
            "-i",
            "pipe:0",
            "-map",
            "0:v:0",
            "-c:v",
            "libx264",
            "-preset",
            "ultrafast",
            "-bf",
            "0",
            "-vf",
            "pad=ceil(iw/2)*2:ceil(ih/2)*2",
            "-pix_fmt",
            "yuv420p",
            "-fps_mode:v",
            "vfr",
            "-enc_time_base:v",
            "1:1000000",
            "-g",
            &(fps * 2).to_string(),
            "-b:v",
            &rate.to_string(),
        ]);
        if audio {
            cmd.args([
                "-map",
                "0:a:0",
                "-c:a",
                "aac",
                "-b:a",
                "192k",
                "-af",
                "aresample=async=1:first_pts=0:min_hard_comp=0.005",
            ]);
        } else {
            cmd.arg("-an");
        }
        #[cfg(windows)]
        cmd.stdin(Stdio::piped());
        #[cfg(unix)]
        cmd.stdin(Stdio::from(std::os::fd::OwnedFd::from(reader)));
        #[allow(unused_mut)]
        let mut process = Process(
            cmd.args(["-y", "-f", "mp4", "-movflags", "+faststart"])
                .arg(temp.path())

                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .spawn()
                .context("Could not start FFmpeg")?,
        );
        drop(cmd);
        #[cfg(windows)]
        let mut input=process.0.stdin.take().context("Encoder pipe unavailable")?;
        let dims = (w as u32, h as u32);
        input.write_all(&tracks(dims.0, dims.1, fps as u32, audio))?;
        Ok(Self {
            path,
            temp,
            input,
            process,
            dims,
            frame_us: 1_000_000 / i64::from(fps),
            audio,
        })
    }

    pub(super) fn run(mut self, rx: Receiver<Sample>, duration: Arc<AtomicI64>) -> Result<Value> {
        let (mut frames, mut samples, mut skipped) = (0u64, 0u64, 0u64);
        let mut next = 0i64;
        let mut last: Option<(i64, Picture)> = None;
        loop {
            let sample = match rx.recv_timeout(Duration::from_millis(250)) {
                Ok(sample) => sample,
                Err(std::sync::mpsc::RecvTimeoutError::Disconnected) => break,
                Err(std::sync::mpsc::RecvTimeoutError::Timeout) => {
                    ensure!(
                        self.process.0.try_wait()?.is_none(),
                        "FFmpeg stopped during capture. Check disk space"
                    );
                    continue;
                }
            };
            match sample {
                Sample::Video(t, data)
                    if data.dimensions() == self.dims
                        && last.as_ref().is_none_or(|(ts, _)| t > *ts) =>
                {
                    block(&mut self.input, 1, t, data.as_raw())
                        .context("FFmpeg stopped receiving video. Check disk space")?;
                    frames += 1;
                    last = Some((t, data));
                }
                Sample::Sound(t, data) if self.audio => {
                    if let Some((at, pcm)) = pcm(&mut next, t, &data) {
                        block(&mut self.input, 2, at, pcm)
                            .context("FFmpeg stopped receiving audio. Check disk space")?;
                        samples += (pcm.len() / 4) as u64;
                    }
                }
                _ => skipped += 1,
            }
        }
        let us = duration.load(Ordering::Acquire);
        let (time, image) = last.context("Recording received no video")?;
        // Keep a static final scene visible until the requested end time.
        if us - time > self.frame_us * 2 {
            block(&mut self.input, 1, us - self.frame_us, image.as_raw())?;
        }
        drop(self.input);
        let start = Instant::now();
        let status = loop {
            if let Some(status) = self.process.0.try_wait()? {
                break status;
            }
            ensure!(
                start.elapsed() < Duration::from_secs(30),
                "FFmpeg took too long to finalize the recording"
            );
            thread::sleep(Duration::from_millis(20));
        };
        ensure!(
            status.success() && self.temp.as_file().metadata()?.len() > 0,
            "MP4 could not be finalized. Check FFmpeg and disk space"
        );
        self.temp.as_file().sync_all()?;
        self.temp
            .persist_noclobber(&self.path)
            .context("Could not save recording")?;
        Ok(
            json!({"file": self.path, "frames": frames, "duration_ms": us / 1000, "audio_samples": samples, "encoder_drops": skipped}),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn pcm_trims_at_capture_start_and_after_a_pause() {
        let buf = [0u8; 480 * 4];
        let mut next = 0;
        assert_eq!(pcm(&mut next, 0, &buf), None);
        assert_eq!(pcm(&mut next, 5000, &buf), Some((0, &buf[960..])));
        assert_eq!(pcm(&mut next, 15000, &buf), Some((5000, &buf[..])));
        assert_eq!(pcm(&mut next, 20000, &buf), Some((15000, &buf[960..])));
        assert_eq!(pcm(&mut next, 40000, &buf), Some((30000, &buf[..])));
        assert_eq!(next, 1920);
    }

    #[test]
    #[cfg_attr(not(target_os = "linux"), ignore = "requires FFmpeg and ffprobe")]
    fn linux_av_roundtrip() -> Result<()> {
        let dir = tempfile::tempdir()?;
        for audio in [true, false] {
            let dest = dir.path().join(format!("recording-{audio}.mp4"));
            let encoder = Encoder::open(dest.clone(), 320, 180, 30, 2_000_000, audio)?;
            let (tx, rx) = std::sync::mpsc::channel();
            let frame = Arc::new(image::RgbImage::from_pixel(
                320,
                180,
                image::Rgb([240, 12, 45]),
            ));
            // Left-only test pulse. Check the decoded samples below, so an
            // empty or silent AAC track cannot pass on metadata alone.
            let pulse = (0..1600)
                .flat_map(|i| {
                    let value: i16 = if i % 80 < 40 { 6000 } else { -6000 };
                    let [lo, hi] = value.to_le_bytes();
                    [lo, hi, 0, 0]
                })
                .collect::<Vec<_>>();
            for i in 0..15 {
                tx.send(Sample::Video(i * 100_000 / 3, frame.clone()))
                    .unwrap();
                if audio {
                    tx.send(Sample::Sound((i + 1) * 100_000 / 3, pulse.clone()))
                        .unwrap();
                }
            }
            drop(tx);
            let report = encoder.run(rx, Arc::new(AtomicI64::new(500_000)))?;
            assert_eq!(report["frames"], 15);
            assert_eq!(report["audio_samples"], if audio { 24000 } else { 0 });
            let output = Command::new("ffprobe")
                .args(["-v", "error", "-show_streams", "-of", "json"])
                .arg(&dest)
                .output()?;
            assert!(output.status.success());
            let info: Value = serde_json::from_slice(&output.stdout)?;
            let streams = info["streams"].as_array().unwrap();
            assert_eq!(streams.len(), if audio { 2 } else { 1 });
            assert_eq!(streams[0]["codec_name"], "h264");
            assert_eq!(streams[0]["width"], 320);
            assert_eq!(streams[0]["height"], 180);
            assert_eq!(streams[0]["nb_frames"], "15");
            for stream in streams {
                let seconds: f64 = stream["duration"].as_str().unwrap().parse()?;
                assert!(
                    (seconds - 0.5).abs() < 0.04,
                    "Incorrect media duration {seconds}"
                );
            }
            if audio {
                assert_eq!(streams[1]["codec_name"], "aac");
                assert_eq!(streams[1]["channels"], 2);
                assert_eq!(streams[1]["sample_rate"], "48000");
                let samples = media_tools::run(
                    Command::new(video::ffmpeg()?)
                        .args(["-nostdin", "-loglevel", "error", "-i"])
                        .arg(&dest)
                        .args(["-vn", "-f", "s16le", "pipe:1"]),
                    None,
                    128 * 1024,
                    Duration::from_secs(10),
                )?;
                let mut peaks = [0u16; 2];
                for [a, b, c, d] in samples.as_chunks::<4>().0 {
                    peaks[0] = peaks[0].max(i16::from_le_bytes([*a, *b]).unsigned_abs());
                    peaks[1] = peaks[1].max(i16::from_le_bytes([*c, *d]).unsigned_abs());
                }
                assert!(
                    peaks[0] > 3000 && peaks[1] < 1000,
                    "Unexpected channel peaks {peaks:?}"
                );
            }
        }
        Ok(())
    }
}
