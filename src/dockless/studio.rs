use super::*;
use agent::{AUDIO, CONFIG, RECORD, VIEW};
use std::os::unix::ffi::OsStrExt;
use std::{
    ffi::{CString, c_char, c_void},
    sync::mpsc::{SyncSender, sync_channel},
    time::Duration,
};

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
    let name = CString::new(path.as_os_str().as_bytes())?;
    let (tx, rx) = sync_channel::<Sample>(24);
    let (finish, report) = std::sync::mpsc::channel();
    let (notify, started) = std::sync::mpsc::channel();
    let end = Arc::new(std::sync::atomic::AtomicI64::new(0));
    let duration = end.clone();
    let (w, h) = (img.width() as i32, img.height() as i32);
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
    pub fn poll(&mut self) {
        if self
            .movie
            .as_ref()
            .is_some_and(|m| m.us() >= m.limit as i64 * 1000000)
        {
            self.stop();
        }
        if self.movie.is_some() {
            return;
        }
        if let Some(rx) = &self.finish {
            let result = match rx.try_recv() {
                Ok(v) => v,
                Err(std::sync::mpsc::TryRecvError::Empty) => return,
                _ => Err(anyhow::anyhow!("Encoder interrupted")),
            };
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
        send(self.out.as_mut().context("Disconnected")?, &cmd, self.auth)?;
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
        let path = location("png")?;
        let mut f = std::io::BufWriter::new(std::fs::File::create_new(&path)?);
        self.frame
            .as_ref()
            .unwrap()
            .1
            .write_to(&mut f, image::ImageFormat::Png)?;
        f.flush()?;
        Ok(path)
    }
}
pub(super) fn request(s: &Shared, op: &str, v: &Value) -> Result<Vec<u8>> {
    let mut st = s.data.lock().unwrap();
    st.access.check(VIEW)?;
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
            let (height, balanced) = match v["profile"].as_str() {
                Some("720p60") => (720, false),
                Some("720p30") => (720, true),
                Some("1080p") => (1080, false),
                _ => bail!("Invalid capture profile"),
            };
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
pub(super) fn controls(ui: &mut Ui, s: &mut State, error: &mut String) {
    s.studio.poll();
    let active = s.studio.finish.is_some();
    let dims = s
        .frame
        .as_ref()
        .map(|(_, p)| p.dimensions())
        .unwrap_or_default();
    let mut action: Result<()> = Ok(());
    ui.group(|ui|{
  ui.horizontal_wrapped(|ui|{
   ui.strong("Capture Studio");
   if dims.0>0 {ui.small(format!("{} × {}   ·   {:.0} fps   ·   {:.1} Mb/s",dims.0,dims.1,s.studio.fps,s.studio.mbps));}
   if let Some(m)=&s.studio.movie{
    let sec=m.us()/1000000;
    ui.colored_label(CORAL,format!("●  {:02}:{:02}   ·   {} dropped",sec/60,sec%60,m.drops)).on_hover_text(m.path.display().to_string());
   }
   if ui.button("Show captures").clicked(){
    action=agent::folder("Captures").and_then(|dir|{std::process::Command::new("/usr/bin/open").arg(dir).spawn()?;Ok(())});
   }
  });
  ui.horizontal_wrapped(|ui|{
   if let Some(m)=&mut s.studio.movie{
    let on=m.paused.is_none();
    if ui.button(if on{"Pause"}else{"Resume"}).clicked(){action=m.pause(on);}
    if ui.button("Stop recording").clicked(){s.studio.stop();}
   }else if active{ui.spinner();ui.label("Saving MP4…");}
   else{
    if ui.add_enabled(s.fresh(),egui::Button::new(RichText::new("● Record").color(CORAL))).clicked(){
     action=s.begin(false,!s.studio.muted,14400);
    }
    let mut audio=!s.studio.muted;
    if ui.checkbox(&mut audio,"Game audio").changed(){s.studio.muted = !audio;s.studio.replay.reset();}
   }
   if s.studio.audio_live(){
    ui.add(egui::ProgressBar::new(s.studio.peak as f32/32768.).desired_width(52.).desired_height(7.)).on_hover_text("Console input · 48 kHz stereo");
    if s.studio.peak==0{ui.small("Silent");}
   }else{ui.small("No audio signal");}
   if ui.button("Screenshot").clicked(){action=s.snapshot().map(|p|s.studio.last=json!({"file":p}));}
   if ui.button("Full screen").clicked(){s.studio.expanded=true;ui.ctx().send_viewport_cmd(egui::ViewportCommand::Fullscreen(true));}
  });
  ui.horizontal_wrapped(|ui|{
   ui.add_enabled_ui(!active,|ui|{
    for (label,h,b) in [("720p60",720,false),("720p30",720,true),("1080p",1080,false)]{
     if ui.selectable_label(dims.1==h&&s.studio.balanced==b,label).clicked(){action=s.profile(h,b);}
    }
    ui.separator();
    ui.checkbox(&mut s.studio.high,"High bitrate").on_hover_text("24 Mb/s target instead of 12 Mb/s");
   });
   if s.studio.replay.seconds!=0 && ui.add_enabled(!active,egui::Button::new("Save replay")).clicked(){
    action=s.studio.replay.save(s.studio.high).map(|rx|{s.studio.finish=Some(rx);s.studio.last=Value::Null;});
   }
   if let Some(p)=s.studio.last["file"].as_str(){ui.small("Saved").on_hover_text(p);}
   if let Some(msg)=s.studio.last["error"].as_str(){ui.colored_label(CORAL,msg);}
  });
  ui.collapsing("Audio level and instant replay",|ui|{
    ui.horizontal_wrapped(|ui|{
     ui.label("Recording level");
     ui.add(egui::Slider::new(s.studio.level.get_or_insert(100),0..=100).suffix("%"));
     for (n,label) in [(0,"Off"),(30,"30 s"),(60,"60 s"),(120,"120 s")]{
      if ui.selectable_label(s.studio.replay.seconds==n,label).clicked(){s.studio.replay.seconds=n;s.studio.replay.reset();}
     }
    });
    ui.small("Replay uses up to 256 MB of memory. Saving clears the buffer. Available time varies with motion.");
  });
 });
    if let Err(e) = action {
        *error = e.to_string();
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
    fn save(&mut self, high: bool) -> Result<Finish> {
        ensure!(
            self.packets
                .front()
                .is_some_and(|p| p.key && p.at.elapsed().as_secs() >= 1),
            "Waiting for a complete second of video"
        );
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
