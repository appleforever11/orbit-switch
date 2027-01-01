use super::*;
use agent::{AUDIO, CONFIG, RECORD, VIEW};
#[cfg(any(windows,target_os = "linux", test))]
mod linux;
#[cfg(target_os = "macos")]
use std::{
    ffi::{CString, c_char, c_void},
    os::unix::ffi::OsStrExt,
};
use std::{
    sync::mpsc::{SyncSender, sync_channel},
    time::Duration,
};

#[cfg(target_os = "macos")]
unsafe extern "C" {
    fn orbit_movie_open(
        path: *const c_char,
        w: i32,
        h: i32,
        fps: i32,
        rate: i32,
        audio: i32,
    ) -> *mut c_void;
    fn orbit_movie_video(p: *mut c_void, data: *const u8, w: i32, h: i32, us: i64) -> i32;
    fn orbit_movie_audio(p: *mut c_void, data: *const u8, n: usize, us: i64) -> i32;
    fn orbit_movie_finish(p: *mut c_void, us: i64) -> i32;
}

type Picture = Arc<image::RgbImage>;
enum Sample {
    Video(i64, Picture),
    Sound(i64, Vec<u8>),
}
struct Movie {
    tx: SyncSender<Sample>,
    start: Instant,
    paused: Option<Instant>,
    limit: u64,
    export_us: Option<i64>,
    dims: (u32, u32),
    audio: bool,
    agent: bool,
    last: i64,
    drops: u64,
    #[cfg(test)]
    path: PathBuf,
    end: Arc<std::sync::atomic::AtomicI64>,
}
impl Movie {
    fn us(&self) -> i64 {
        self.paused
            .unwrap_or_else(Instant::now)
            .saturating_duration_since(self.start)
            .as_micros() as i64
    }
    fn pause(&mut self, on: bool) -> Result<()> {
        ensure!(self.paused.is_some() != on, "Already in that state");
        if on {
            self.paused = Some(Instant::now())
        } else if let Some(at) = self.paused.take() {
            self.start += at.elapsed()
        }
        Ok(())
    }
    fn push(&mut self, x: Sample) {
        if self.tx.try_send(x).is_err() {
            self.drops += 1;
        }
    }
}
impl Drop for Movie {
    fn drop(&mut self) {
        self.end.store(
            self.export_us.unwrap_or_else(|| self.us()),
            Ordering::Release,
        );
    }
}
type Finish = std::sync::mpsc::Receiver<Result<Value>>;
#[derive(Default)]
pub(super) struct Studio {
    replay: Replay,
    level: Option<u8>,
    movie: Option<Movie>,
    finish: Option<Finish>,
    pub last: Value,
    tick: Option<Instant>,
    frames: u32,
    bytes: usize,
    fps: f32,
    mbps: f32,
    audio_at: Option<Instant>,
    audio_clock: AudioClock,
    packet_at: Option<Instant>,
    peak: u16,
    pcm: u64,
    muted: bool,
    balanced: bool,
    high: bool,
    pending: Option<(u32, Instant)>,
    pub expanded: bool,
}
fn location(ext: &str) -> Result<PathBuf> {
    #[cfg(not(test))]
    let dir = agent::folder("Captures")?;
    #[cfg(test)]
    let dir = std::env::temp_dir();
    let suffix = getrandom::u64().map_err(|_| anyhow::anyhow!("Random source unavailable"))?;
    Ok(dir.join(format!("Orbit-{:016x}.{ext}", suffix)))
}
fn launch(
    img: Picture,
    audio: bool,
    agent: bool,
    fps: i32,
    rate: i32,
    limit: u64,
) -> Result<(Movie, Finish)> {
    let path = location("mp4")?;
    let file = path.clone();
    #[cfg(target_os = "macos")]
    let name = CString::new(path.as_os_str().as_bytes())?;
    let (tx, rx) = sync_channel::<Sample>(24);
    let (finish, report) = std::sync::mpsc::channel();
    let (notify, started) = std::sync::mpsc::channel();
    let end = Arc::new(std::sync::atomic::AtomicI64::new(0));
    let duration = end.clone();
    let (w, h) = (img.width() as i32, img.height() as i32);
    #[cfg(any(windows,target_os = "linux"))]
    {
        thread::spawn(move || {
            let encoder = match linux::Encoder::open(file, w, h, fps, rate, audio) {
                Ok(encoder) => encoder,
                Err(error) => {
                    let _ = notify.send(Err(error));
                    return;
                }
            };
            if notify.send(Ok(())).is_ok() {
                let _ = finish.send(encoder.run(rx, duration));
            }
        });
        started
            .recv_timeout(Duration::from_secs(4))
            .context("FFmpeg did not start in time")??;
    }
    #[cfg(target_os = "macos")]
    thread::spawn(move || {
        // The encoder belongs to this thread. Pixel and PCM pointers live through each synchronous call.
        let p = unsafe { orbit_movie_open(name.as_ptr(), w, h, fps, rate, i32::from(audio)) };
        let _ = notify.send(!p.is_null());
        if p.is_null() {
            return;
        }
        let (mut frames, mut samples, mut skipped) = (0u64, 0u64, 0u64);
        for frame in rx {
            let ok = match frame {
                Sample::Video(t, data) => {
                    if data.dimensions() != (w as u32, h as u32) {
                        skipped += 1;
                        continue;
                    }
                    let ok = unsafe { orbit_movie_video(p, data.as_ptr(), w, h, t) };
                    frames += ok as u64;
                    ok
                }
                Sample::Sound(t, data) => {
                    let ok = unsafe { orbit_movie_audio(p, data.as_ptr(), data.len(), t) };
                    samples += ok as u64 * (data.len() / 4) as u64;
                    ok
                }
            };
            if ok == 0 {
                skipped += 1;
            }
        }
        let us = duration.load(Ordering::Acquire);
        let result = unsafe { orbit_movie_finish(p, us) };
        let _=finish.send(if result==1 && frames>0{
   Ok(json!({"file":file,"frames":frames,"duration_ms":us/1000,"audio_samples":samples,"encoder_drops":skipped}))
  }else{Err(anyhow::anyhow!("MP4 could not be finalized. Check disk space."))});
    });
    #[cfg(target_os = "macos")]
    ensure!(
        started.recv_timeout(Duration::from_secs(4))?,
        "Could not start the macOS encoder"
    );
    let mut m = Movie {
        tx,
        export_us: None,
        dims: img.dimensions(),
        start: Instant::now(),
        paused: None,
        limit,
        audio,
        agent,
        last: 0,
        drops: 0,
        #[cfg(test)]
        path,
        end,
    };
    m.push(Sample::Video(0, img));
    Ok((m, report))
}
// USB delivers PCM in bursts. Timestamp each packet once, before branching
// to live recording and the replay ring. Re-anchor after a stream interruption.
#[derive(Default)]
struct AudioClock {
    end: Option<Instant>,
}
impl AudioClock {
    fn stamp(&mut self, arrival: Instant, frames: usize) -> Instant {
        let span = Duration::from_nanos((frames as u64 * 1_000_000_000 + 24000) / 48000);
        let end = self
            .end
            .map(|t| t + span)
            .filter(|t| {
                t.saturating_duration_since(arrival)
                    .max(arrival.saturating_duration_since(*t))
                    <= Duration::from_millis(150)
            })
            .unwrap_or(arrival);
        self.end = Some(end);
        end
    }
}
impl Studio {
    pub(super) fn droplet_recording(&self) -> &'static str {
        match &self.movie {
            Some(m) if m.export_us.is_some() => "Saving replay",
            Some(m) if m.paused.is_some() => "Paused",
            Some(_) => "Recording",
            None if self.finish.is_some() => "Saving",
            _ => "Off",
        }
    }
    pub(super) fn changing_profile(&self) -> bool {
        self.pending.is_some()
    }
    pub(super) fn active(&self) -> bool {
        self.movie.is_some() || self.finish.is_some()
    }

    pub(super) fn disconnect(&mut self) {
        // Keep the finalizer alive for the last movie, but never mix one
        // console's live packets or replay consent with the next connection.
        self.stop();
        self.replay = Replay::default();
        self.pending = None;
        self.packet_at = None;
        self.audio_at = None;
        self.audio_clock = AudioClock::default();
        self.peak = 0;
        self.pcm = 0;
        self.tick = None;
        self.frames = 0;
        self.bytes = 0;
        self.fps = 0.;
        self.mbps = 0.;
    }

    pub(super) fn agent_capture(&self) -> bool {
        self.movie.as_ref().is_some_and(|m| m.agent)
            || self.movie.is_none() && self.finish.is_some()
    }
    pub(super) fn replay_audio(&self) -> bool {
        self.replay.packets.iter().any(|p| p.pcm)
    }

    pub fn poll(&mut self) {
        if self
            .movie
            .as_ref()
            .is_some_and(|m| m.us() >= m.limit as i64 * 1000000)
        {
            self.stop();
        }
        // The encoder can fail while recording (for example, a full disk).
        // Surface that report as soon as it arrives and stop feeding the queue.
        if let Some(rx) = &self.finish {
            let result = match rx.try_recv() {
                Ok(v) => v,
                Err(std::sync::mpsc::TryRecvError::Empty) => return,
                _ => Err(anyhow::anyhow!("Encoder interrupted")),
            };
            self.stop();
            self.last = result.unwrap_or_else(|e| json!({"error":e.to_string()}));
            self.finish = None;
        }
    }
    pub fn stop(&mut self) {
        self.movie.take();
    }
    pub fn revoke(&mut self, mask: u32) {
        if let Some(m) = &self.movie
            && m.agent
        {
            let need = VIEW | RECORD | if m.audio { AUDIO } else { 0 };
            if mask & need != need {
                self.stop();
            }
        }
    }
    pub fn traffic(&mut self, n: usize) {
        self.bytes += n;
    }
    pub(super) fn replay_on(&self) -> bool {
        self.replay.seconds > 0
    }
    pub fn packet(&mut self, bytes: &[u8], key: bool) {
        let at = Instant::now();
        self.packet_at = Some(at);
        self.replay.add(bytes, key, false, at);
    }
    pub fn picture(&mut self, img: Picture) {
        if self
            .movie
            .as_ref()
            .is_some_and(|m| m.dims != img.dimensions())
        {
            self.stop();
        }

        let at = self.packet_at.take().unwrap_or_else(Instant::now);
        let tick = self.tick.get_or_insert_with(Instant::now);
        self.frames += 1;
        if tick.elapsed().as_secs_f32() >= 1. {
            let dt = tick.elapsed().as_secs_f32();
            self.fps = self.frames as f32 / dt;
            self.mbps = self.bytes as f32 * 8. / dt / 1e6;
            self.frames = 0;
            self.bytes = 0;
            *tick = Instant::now();
        }
        if let Some((height, t)) = self.pending
            && (height == img.height() || t.elapsed().as_secs() > 4)
        {
            self.pending = None;
        }
        if let Some(m) = self.movie.as_mut()
            && m.paused.is_none()
        {
            let us = at.saturating_duration_since(m.start).as_micros() as i64;
            if us > m.last && (!self.balanced || us - m.last >= 30000) {
                m.push(Sample::Video(us, img));
                m.last = us;
            }
        }
        self.poll();
    }
    pub(super) fn listening(&self) -> bool {
        !self.muted
    }
    pub fn pcm(&mut self, pcm: &[u8]) {
        self.pcm += pcm.len() as u64 / 4;
        let now = Instant::now();
        self.audio_at = Some(now);
        let end = self.audio_clock.stamp(now, pcm.len() / 4);
        self.peak = pcm
            .as_chunks::<2>()
            .0
            .iter()
            .map(|p| i16::from_le_bytes([p[0], p[1]]).unsigned_abs())
            .max()
            .unwrap_or(0)
            .max(self.peak.saturating_sub(400));
        let mut adjusted = Vec::new();
        let level = self.level.unwrap_or(100);
        if level != 100 {
            for bytes in pcm.as_chunks::<2>().0 {
                let n = (i16::from_le_bytes(*bytes) as i32 * level as i32 / 100) as i16;
                adjusted.extend_from_slice(&n.to_le_bytes());
            }
        }
        let pcm = if level == 100 { pcm } else { &adjusted };
        if !self.muted {
            self.replay.add(pcm, false, true, end);
        }
        if let Some(m) = self.movie.as_mut()
            && m.audio
            && m.paused.is_none()
        {
            let us = end.saturating_duration_since(m.start).as_micros() as i64;
            m.push(Sample::Sound(us, pcm.to_vec()));
        }
    }
    fn audio_live(&self) -> bool {
        self.audio_at
            .is_some_and(|t| t.elapsed() < Duration::from_secs(1))
    }
}
impl State {
    fn profile(&mut self, height: u32, balanced: bool) -> Result<()> {
        ensure!(
            self.studio.finish.is_none(),
            "Finish recording before switching profiles"
        );
        ensure!(matches!(height, 720 | 1080), "Choose 720 or 1080");
        let mut cmd = *b"RES \0\0\0\0";
        cmd[4..].copy_from_slice(&height.to_le_bytes());
        if self.wifi_host.is_some() {
            self.send_preset(if height == 1080 {
                2
            } else if balanced {
                0
            } else {
                1
            })?;
        } else {
            send(self.out.as_mut().context("Disconnected")?, &cmd, self.auth)?;
        }
        self.studio.balanced = balanced;
        self.studio.pending = Some((height, Instant::now()));
        Ok(())
    }
    fn begin(&mut self, agent: bool, audio: bool, limit: u64) -> Result<()> {
        self.studio.poll();
        ensure!(
            self.studio.finish.is_none(),
            "Already recording or finishing"
        );
        ensure!(
            self.studio.pending.is_none() && self.fresh(),
            "Wait for fresh video in the selected mode"
        );
        ensure!(
            !audio || self.studio.audio_live(),
            "No recent game audio packets. Retry or choose video only"
        );
        let img = self.frame.as_ref().unwrap().1.clone();
        let fps = if self.studio.balanced { 30 } else { 60 };
        let rate = if self.studio.high { 24000000 } else { 12000000 };
        let (movie, finish) = launch(img, audio, agent, fps, rate, limit)?;
        self.studio.movie = Some(movie);
        self.studio.finish = Some(finish);
        self.studio.last = Value::Null;
        Ok(())
    }
    fn info(&self, agent: bool) -> Value {
        let s = &self.studio;
        let mut v = json!({"size":self.frame.as_ref().map(|(_,im)|im.dimensions()),"fps":s.fps.round(),"usb_mbps":s.mbps,"recording":s.movie.is_some(),"finishing":s.movie.is_none()&&s.finish.is_some(),"profile_pending":s.pending.is_some(),"frame_cap":if s.balanced{30}else{60}});
        if self.wifi_host.is_some() {
            v["wifi_mbps"] = json!(s.mbps);
            v["usb_mbps"] = json!(0.);
            v["video_source"] = json!("Wi-Fi");
        }
        v["replay_seconds"] = json!(s.replay.seconds);
        if !agent || self.access.mask & AUDIO != 0 {
            v["game_audio"] =
                json!({"receiving":s.audio_live(),"peak":s.peak,"sample_frames":s.pcm});
        }
        if let Some(m) = &s.movie {
            v["paused"] = json!(m.paused.is_some());
            v["elapsed_ms"] = json!(m.us() / 1000);
            v["dropped"] = json!(m.drops);
            v["audio"] = json!(m.audio);
            v["owner"] = json!(if m.agent { "agent" } else { "local" });
        }
        if !agent || self.access.mask & RECORD != 0 {
            v["last"] = s.last.clone();
        }
        v
    }
    fn snapshot(&self) -> Result<PathBuf> {
        ensure!(self.fresh(), "No fresh picture");
        write_picture(&self.frame.as_ref().unwrap().1)
    }
}
fn write_picture(img: &image::RgbImage) -> Result<PathBuf> {
    let path = location("png")?;
    let mut f = std::io::BufWriter::new(std::fs::File::create_new(&path)?);
    img.write_to(&mut f, image::ImageFormat::Png)?;
    f.flush()?;
    Ok(path)
}
fn parse_profile(v: &Value) -> Result<(u32, bool)> {
    Ok(match v["profile"].as_str() {
        Some("720p60") => (720, false),
        Some("720p30") => (720, true),
        Some("1080p") => (1080, false),
        _ => bail!("Invalid capture profile"),
    })
}
pub(super) fn request(s: &Shared, op: &str, v: &Value) -> Result<Vec<u8>> {
    let mut st = s.data.lock().unwrap();
    agent::current(&st, v)?;
    st.access.check(VIEW)?;
    if op == "save_replay" && st.studio.replay_audio() {
        ensure!(
            v["_mask"].as_u64().unwrap_or(0) as u32 & AUDIO != 0,
            "Audio grant required"
        );
    }
    st.studio.poll();
    let answer = match op {
        "capture_status" => st.info(true),
        "save_replay" => {
            st.access.check(RECORD)?;
            if st.studio.replay.packets.iter().any(|c| c.pcm) {
                st.access.check(AUDIO)?;
            }
            ensure!(st.studio.finish.is_none(), "A capture is active");
            let high = st.studio.high;
            st.studio.finish = Some(st.studio.replay.save(high)?);
            st.studio.last = Value::Null;
            st.info(true)
        }
        "capture_profile" => {
            st.access.check(CONFIG)?;
            let (height, balanced) = parse_profile(v)?;
            st.profile(height, balanced)?;
            st.info(true)
        }
        "save_screenshot" => {
            st.access.check(RECORD)?;
            json!({"file":st.snapshot()?})
        }
        "start_recording" => {
            st.access.check(RECORD)?;
            let audio = v
                .get("audio")
                .unwrap_or(&Value::Bool(false))
                .as_bool()
                .context("Expected audio boolean")?;
            if audio {
                st.access.check(AUDIO)?
            }
            let seconds = v
                .get("max_seconds")
                .map_or(Some(300), Value::as_u64)
                .context("Expected integer")?;
            ensure!((1..=3600).contains(&seconds), "Choose 1 to 3600 seconds");
            st.begin(true, audio, seconds)?;
            st.info(true)
        }
        "pause_recording" | "resume_recording" | "stop_recording" => {
            st.access.check(RECORD)?;
            let m = st.studio.movie.as_mut().context("No active recording")?;
            ensure!(m.agent, "Only the user can control their local recording");
            if op == "stop_recording" {
                st.studio.stop();
            } else {
                m.pause(op == "pause_recording")?;
            }
            st.info(true)
        }
        _ => bail!("Unknown capture operation"),
    };
    Ok(serde_json::to_vec(&answer)?)
}
#[cfg(test)]
mod desktop_tests;
pub(super) mod panel;

// Shared and direct panels use the same local controls. This path has no MCP
// dispatch, client registration, agent permissions or controller side effects.
pub(super) fn desktop_status(st: &State) -> Value {
    let mut v = st.info(false);
    let studio = &st.studio;
    v["fresh"] = json!(st.fresh());
    v["busy"] = json!(st.manager.locked() || st.browser_busy);
    v["game_audio_enabled"] = json!(!studio.muted);
    v["level"] = json!(studio.level.unwrap_or(100));
    v["high_bitrate"] = json!(studio.high);
    v["replay_ready"] = json!(studio.replay.ready());
    v
}

// Only called after the desktop transport has authenticated this request.
pub(super) fn desktop_action(s: &Shared, cmd: &Value) -> Result<Vec<u8>> {
    let mut st = s.data.lock().unwrap();
    ensure!(
        st.background && st.connected && !s.done.load(Ordering::Acquire),
        "Receiver unavailable"
    );
    ensure!(
        !st.desktop_token.is_empty() && st.desktop_token == cmd["token"].as_str().unwrap_or(""),
        "Desktop session changed"
    );
    st.studio.poll();
    let reply = if cmd["action"] == "save_screenshot" {
        // Encoding a full PNG must not hold up controller input or video.
        ensure!(st.fresh(), "No fresh picture");
        let picture = st.frame.as_ref().unwrap().1.clone();
        drop(st);
        let path = write_picture(&picture)?;
        let mut v = desktop_status(&s.data.lock().unwrap());
        v["file"] = json!(path);
        v
    } else {
        panel::perform(&mut st, cmd)?;
        desktop_status(&st)
    };
    Ok(serde_json::to_vec(&reply)?)
}

pub(super) fn controls(ui: &mut Ui, st: &mut State, error: &mut String) {
    st.studio.poll();
    let status = desktop_status(st);
    if let Some(cmd) = panel::draw(ui, &status, &mut st.studio.expanded, false, None) {
        let result = match cmd["action"].as_str() {
            Some("show_captures") => panel::open_captures(),
            Some("save_screenshot") => st.snapshot().map(|path| {
                if !st.studio.agent_capture() {
                    st.studio.last = json!({"file":path});
                }
            }),
            _ => panel::perform(st, &cmd),
        };
        if let Err(e) = result {
            *error = e.to_string();
        }
    }
}
// Retain compressed USB packets only while the local user has opted in.
// A replay begins on a complete picture, never on a partial tile update.
#[derive(Default)]
struct Replay {
    seconds: u32,
    bytes: usize,
    packets: std::collections::VecDeque<Chunk>,
    size: (usize, usize),
}
struct Chunk {
    at: Instant,
    key: bool,
    pcm: bool,
    bytes: Vec<u8>,
}
impl Replay {
    fn reset(&mut self) {
        self.bytes = 0;
        self.packets.clear();
    }
    fn add(&mut self, data: &[u8], key: bool, pcm: bool, at: Instant) {
        if self.seconds == 0 {
            return;
        }
        if !pcm {
            let dims = (
                u16::from_le_bytes([data[14], data[15]]) as usize,
                u16::from_le_bytes([data[12], data[13]]) as usize,
            );
            if dims != self.size {
                self.reset();
                self.size = dims;
            }
        }
        if !key && self.packets.is_empty() {
            return;
        }
        self.bytes += data.len();
        self.packets.push_back(Chunk {
            at,
            key,
            pcm,
            bytes: data.to_vec(),
        });
        while self.packets.front().is_some_and(|c| {
            !c.key
                || c.at.elapsed().as_secs() > self.seconds as u64 + 3
                || self.bytes > 256 * 1024 * 1024
                || self.packets.len() > 60000
        }) {
            self.bytes -= self.packets.pop_front().unwrap().bytes.len();
        }
    }
    fn ready(&self) -> bool {
        self.packets
            .front()
            .is_some_and(|p| p.key && p.at.elapsed().as_secs() >= 1)
    }
    fn save(&mut self, high: bool) -> Result<Finish> {
        ensure!(self.ready(), "Waiting for a complete second of video");
        let packets = std::mem::take(&mut self.packets);
        self.bytes = 0;
        let (tx, rx) = std::sync::mpsc::channel();
        let end = Instant::now();
        let start = packets.front().unwrap().at.max(
            end.checked_sub(Duration::from_secs(self.seconds as u64))
                .unwrap_or(packets.front().unwrap().at),
        );
        thread::spawn(move || {
            let result = (|| -> Result<Value> {
                let audio = packets.iter().any(|c| c.pcm);
                let data = Arc::new(Inner::default());
                let mut decoder = video::Video::default();
                let mut encoder: Option<(Movie, Finish)> = None;
                for chunk in packets {
                    let us = chunk.at.saturating_duration_since(start).as_micros() as i64;
                    if chunk.pcm {
                        if let Some((m, _)) = &encoder {
                            m.tx.send(Sample::Sound(us, chunk.bytes))
                                .map_err(|_| anyhow::anyhow!("Audio export stopped"))?;
                        }
                        continue;
                    }
                    decoder.push(&chunk.bytes, &data)?;
                    if chunk.at < start {
                        continue;
                    }
                    let img = data
                        .data
                        .lock()
                        .unwrap()
                        .frame
                        .as_ref()
                        .context("Incomplete replay")?
                        .1
                        .clone();
                    if let Some((m, _)) = &encoder {
                        m.tx.send(Sample::Video(us, img))
                            .map_err(|_| anyhow::anyhow!("Video export stopped"))?;
                    } else {
                        encoder = Some(launch(
                            img,
                            audio,
                            false,
                            60,
                            if high { 24000000 } else { 12000000 },
                            0,
                        )?);
                    }
                }
                let (mut movie, result) = encoder.context("No pictures in replay")?;
                movie.export_us = Some(end.duration_since(start).as_micros() as i64);
                drop(movie);
                result.recv().context("Replay interrupted")?
            })();
            let _ = tx.send(result);
        });
        Ok(rx)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn shared_clock_ignores_usb_bursts_and_recovers_after_gaps() {
        let mut clock = AudioClock::default();
        let t = Instant::now();
        assert_eq!(clock.stamp(t, 960), t);
        for i in 1..=5 {
            assert_eq!(
                clock.stamp(t + Duration::from_millis(110), 960),
                t + Duration::from_millis(i * 20)
            );
        }
        let reconnect = t + Duration::from_secs(1);
        assert_eq!(clock.stamp(reconnect, 960), reconnect);
    }
    #[test]
    fn native_mp4() {
        let image = Arc::new(image::RgbImage::new(320, 180));
        let (mut movie, result) = launch(image.clone(), true, true, 30, 2000000, 5).unwrap();
        for _ in 1..=8 {
            thread::sleep(Duration::from_millis(36));
            movie.push(Sample::Video(movie.us(), image.clone()));
            movie.push(Sample::Sound(movie.us(), vec![0; 6400]));
        }
        movie.pause(true).unwrap();
        let frozen = movie.us();
        thread::sleep(Duration::from_millis(50));
        assert_eq!(frozen, movie.us());
        movie.pause(false).unwrap();
        let path = movie.path.clone();
        drop(movie);
        let report = result
            .recv_timeout(Duration::from_secs(10))
            .unwrap()
            .unwrap();
        assert!(
            report["frames"].as_u64().unwrap() > 1 && report["audio_samples"].as_u64().unwrap() > 0
        );
        assert!(std::fs::metadata(&path).unwrap().len() > 500);
        std::fs::remove_file(path).unwrap();
    }
    #[test]
    fn fragmented_audio() {
        let session = Arc::new(Inner::default());
        let mut v = video::Video::default();
        let mut bytes = 0x53573241u32.to_le_bytes().to_vec();
        bytes.extend([4, 0, 0, 0, 0, 128, 0, 0]);
        for chunk in bytes.chunks(3) {
            v.push(chunk, &session).unwrap();
        }
        assert_eq!(session.data.lock().unwrap().studio.peak, 32768);
    }
}

#[cfg(test)]
mod recorder_tests {
    use super::*;
    #[test]
    fn reject_ungranted_media() {
        let s = Arc::new(Inner::default());
        for op in [
            "capture_status",
            "capture_profile",
            "save_screenshot",
            "start_recording",
            "pause_recording",
            "resume_recording",
            "stop_recording",
            "save_replay",
        ] {
            assert!(request(&s, op, &json!({"audio":true,"profile":"720p60"})).is_err());
        }
        let mut st = s.data.lock().unwrap();
        st.access.mask = VIEW | RECORD;
        drop(st);
        assert!(
            request(&s, "start_recording", &json!({"audio":true}))
                .unwrap_err()
                .to_string()
                .contains("Permission")
        );
    }
    #[test]
    fn replay_requires_keyframe_and_manual_opt_in() {
        let mut r = Replay::default();
        r.add(&[0; 16], true, false, Instant::now());
        assert_eq!(r.bytes, 0);
        r.seconds = 30;
        r.add(&[0; 16], false, false, Instant::now());
        assert_eq!(r.bytes, 0);
        r.add(&[0; 16], true, false, Instant::now());
        assert_eq!(r.bytes, 16);
        r.reset();
        assert!(r.packets.is_empty());
    }
    #[test]
    #[ignore = "Local timestamped USB video fixture required"]
    fn usb_replay_fixture() {
        let mut input = BufReader::new(
            std::fs::File::open(std::env::var_os("ORBIT_TEST_STREAM").unwrap()).unwrap(),
        );
        let mut replay = Replay {
            seconds: 30,
            ..Default::default()
        };
        let mut header = [0; 24];
        let start = Instant::now() - Duration::from_secs(4);
        let mut next = 0u64;
        while input.read_exact(&mut header).is_ok() {
            let stamp = u64::from_le_bytes(header[..8].try_into().unwrap());
            let n = u32::from_le_bytes(header[16..20].try_into().unwrap()) as usize;
            assert!(n < 4194305);
            let mut data = header[8..].to_vec();
            data.resize(16 + n, 0);
            input.read_exact(&mut data[16..]).unwrap();
            if stamp < 12000000 {
                continue;
            }
            let t = stamp - 12000000;
            if t > 3999000 {
                break;
            }
            replay.add(&data, data[6] & 1 != 0, false, Instant::now());
            if replay.packets.is_empty() {
                continue;
            }
            replay.packets.back_mut().unwrap().at = start + Duration::from_micros(t);
            if next == 0 {
                next = t - t % 20000;
            }
            while next < t {
                let mut buf = vec![0u8; 3840];
                if next.is_multiple_of(500000) {
                    buf[..4].copy_from_slice(&[0, 100, 0, 100]);
                }
                replay.add(&buf, false, true, Instant::now());
                replay.packets.back_mut().unwrap().at = start + Duration::from_micros(next);
                next += 20000;
            }
        }
        let report = replay
            .save(false)
            .unwrap()
            .recv_timeout(Duration::from_secs(40))
            .unwrap()
            .unwrap();
        println!("Replay {report}");
        assert!(report["frames"].as_u64().unwrap() > 100);
    }
}

#[test]
fn wireless_replay_exports_video_and_audio() -> Result<()> {
    let mut replay = Replay {
        seconds: 15,
        ..Default::default()
    };
    let start = Instant::now() - Duration::from_millis(1400);
    let mut jpeg = vec![];
    image::codecs::jpeg::JpegEncoder::new(&mut jpeg).encode_image(&image::RgbImage::from_pixel(
        320,
        180,
        image::Rgb([10, 46, 78]),
    ))?;
    let mut packet = b"S2ST\x01\0\x01\0".to_vec();
    packet.extend((jpeg.len() as u32).to_le_bytes());
    packet.extend([180, 0, 64, 1]);
    packet.extend(jpeg);
    for i in 0..65 {
        let t = start + Duration::from_millis(20 * i);
        replay.add(&packet, true, false, t);
        replay.add(&[0; 3840], false, true, t);
    }
    let report = replay
        .save(false)?
        .recv_timeout(Duration::from_secs(30))??;
    ensure!(
        report["frames"].as_u64().unwrap_or_default() > 15,
        "empty export: {report}"
    );
    if let Some(path) = report["file"].as_str() {
        let p = std::path::Path::new(path);
        if p.parent() == Some(std::env::temp_dir().as_path())
            && p.file_name()
                .unwrap()
                .to_string_lossy()
                .starts_with("Orbit-")
        {
            ensure!(p.metadata()?.len() > 512, "empty output");
            std::fs::remove_file(p)?;
        }
    }
    Ok(())
}

#[cfg(windows)]
pub(crate) fn verify_media()->Result<()>{
 use std::sync::atomic::AtomicI64;
 let dir=tempfile::tempdir()?;
 let dest=dir.path().join("orbit-test.mp4");
 let encoder=linux::Encoder::open(dest.clone(),320,180,30,2_000_000,true)?;
 let(tx,rx)=std::sync::mpsc::channel();
 let img=Arc::new(image::RgbImage::from_pixel(320,180,image::Rgb([160,50,190])));
 for i in 0..15{
 tx.send(Sample::Video(i*100_000/3,img.clone()))?;
 tx.send(Sample::Sound((i+1)*100_000/3,vec![0;6400]))?;
 }
 drop(tx);
 let report=encoder.run(rx,Arc::new(AtomicI64::new(500_000)))?;
 ensure!(report["frames"]==15&&report["audio_samples"]==24000,"Media count mismatch");
 let info=std::process::Command::new("ffprobe.exe").args(["-v","error","-show_streams","-of","json"]).arg(&dest).output()?;
 let v:Value=serde_json::from_slice(&info.stdout)?;
 ensure!(v["streams"][0]["codec_name"]=="h264"&&v["streams"][1]["codec_name"]=="aac","Movie tracks missing");
 println!("H.264 + AAC MP4 verified with 15 frames and 24000 audio samples");
 Ok(())
}
