// Local desktop client. Only the receiver opens USB. A valid session ID alone
// never confers authority. Both peer roles are verified on each socket.
use super::*;
use std::sync::mpsc::{self, Receiver, TryRecvError};
#[cfg(target_os = "macos")]
pub(super) fn verify(stream: &UnixStream, receiver: bool) -> Result<()> {
    use std::os::fd::AsRawFd;
    unsafe extern "C" {
        fn orbit_desktop_peer(fd: i32, receiver: bool) -> bool;
    }
    ensure!(
        unsafe { orbit_desktop_peer(stream.as_raw_fd(), receiver) },
        "Orbit and its USB receiver must be running the same signed build."
    );
    Ok(())
}
#[cfg(any(windows,target_os = "linux"))]
pub(super) fn verify(stream: &UnixStream, receiver: bool) -> Result<()> {
    use manager::linux::{Role, peer};
    peer(
        stream,
        &[if receiver {
            Role::Receiver
        } else {
            Role::Desktop
        }],
    )
    .map(|_| ())
}
pub(super) fn attached(st: &State, cmd: &Value) -> Result<()> {
    ensure!(
        st.background
            && st.connected
            && !st.desktop_token.is_empty()
            && cmd["token"].as_str() == Some(st.desktop_token.as_str()),
        "Connection changed. Check the destination before retrying."
    );
    Ok(())
}
fn snapshot(st: &State) -> Value {
    json!({"network":st.network.stats(),"wifi_host":st.wifi_host.map(|ip|ip.to_string()),"switching":st.source_changed,"connected":st.connected && !st.source_changed,"fresh":st.fresh(),"status":st.status,
        "native_touch":st.native_touch, "wifi_duplex":st.wifi_input.is_some(),"local_capable":st.capable||st.wifi_input.is_some(),"paired_peer":st.paired_peer,"revision":st.service_revision,"card_checked":st.checked_card,"wifi_full":st.wifi_full,"wifi_files":st.wifi_files.is_some(),"combo":st.combo.is_some(),"legacy":st.auth.is_none(),"token":st.desktop_token,
        "studio":studio::desktop_status(st),"transfer":st.manager.transfer(),"dashboard":manager::service::desktop_dashboard(st)})
}
fn reply(s: &Shared, cmd: &Value) -> Result<Vec<u8>> {
    {
        let st = s.data.lock().unwrap();
        ensure!(
            st.background && !s.done.load(Ordering::Acquire),
            "USB is open in another Orbit window."
        );
        if cmd["op"] == "_desktop_stream" {
            let mut st = st;
            ensure!(
                cmd["token"].as_str() == Some(&st.desktop_token),
                "Connection changed"
            );
            st.set_stream(cmd)?;
            return Ok(b"null".to_vec());
        }
        if cmd["op"] == "_desktop_source" {
            let mut st = st;
            ensure!(
                cmd["token"].as_str() == Some(&st.desktop_token),
                "Source changed. Try again."
            );
            let ip = wifi::parse_host(cmd["address"].as_str().context("Missing source")?)?;
            wifi::select(&mut st, ip)?;
            return Ok(b"null".to_vec());
        }
        if cmd["op"] == "_desktop_status" {
            return Ok(serde_json::to_vec(&snapshot(&st))?);
        }
        #[cfg(any(windows,target_os = "linux"))]
        if cmd["op"] == "_desktop_agents" && cmd["action"] == "forget_native" {
            let mut st = st;
            manager::service::forget_native(&mut st, cmd)?;
            return Ok(serde_json::to_vec(&manager::service::desktop_dashboard(
                &st,
            ))?);
        }
        #[cfg(any(windows,target_os = "linux"))]
        if cmd["op"] == "_desktop_agents" && cmd["action"] == "pause_receiver" {
            // Pausing must work while the receiver is waiting for USB as well.
            let mut st = st;
            manager::service::pause(s, &mut st, cmd)?;
            return Ok(b"null".to_vec());
        }
        attached(&st, cmd)?;
    }
    match cmd["op"].as_str() {
        Some("_desktop_pad") => {
            let mut st = s.data.lock().unwrap();
            attached(&st, cmd)?;
            ensure!(!s.done.load(Ordering::Acquire), "Receiver stopped");
            st.local_report(cmd)?;
            Ok(vec![])
        }
        Some("_desktop_agents") => {
            let result = (|| {
                let mut st = s.data.lock().unwrap();
                attached(&st, cmd)?;
                ensure!(!s.done.load(Ordering::Acquire), "Receiver disconnected");
                manager::service::desktop_action(&mut st, cmd)?;
                Ok(serde_json::to_vec(&manager::service::desktop_dashboard(
                    &st,
                ))?)
            })();
            manager::desktop_log(
                cmd["action"].as_str().unwrap_or("agents"),
                cmd,
                result.is_ok(),
            );
            result
        }
        Some("_desktop_studio") => {
            let result = studio::desktop_action(s, cmd);
            if let Some(action) = cmd["action"].as_str().filter(|a| *a != "capture_status") {
                manager::desktop_log(action, cmd, result.is_ok());
            }
            result
        }
        Some("_desktop_files") => manager::desktop_file(s, cmd),
        _ => bail!("Unsupported desktop request"),
    }
}
pub(super) fn serve(peer: &mut UnixStream, s: &Shared, cmd: &Value) -> Result<()> {
    verify(peer, false)?;
    if cmd["op"] == "_desktop_homebrew" {
        return browser::homebrew::serve(peer, s, cmd);
    }
    if cmd["op"] == "_desktop_preview" {
        return preview(peer, s, cmd);
    }
    match reply(s, cmd) {
        Ok(bytes) => {
            peer.write_all(&[1])?;
            peer.write_all(&bytes)?
        }
        Err(e) => {
            peer.write_all(&[0])?;
            write!(peer, "{e}")?
        }
    }
    Ok(())
}
// No video work while Studio is hidden. The consumer requests each frame,
// allowing at most one outstanding frame. Capture/recording stays at source rate.
fn preview(peer: &mut UnixStream, s: &Shared, cmd: &Value) -> Result<()> {
    peer.set_read_timeout(Some(Duration::from_secs(2)))?;
    // The initial command uses a buffered line reader. Acknowledge it before
    // the client sends any binary requests, or its first byte can be read ahead.
    attached(&s.data.lock().unwrap(), cmd)?;
    peer.write_all(b"READY")?;
    let mut last = None;
    let mut request = [0u8];
    while peer.read_exact(&mut request).is_ok() && request == [1] {
        let frame = {
            let st = s.data.lock().unwrap();
            attached(&st, cmd)?;
            st.frame
                .as_ref()
                .filter(|(time, _)| st.fresh() && Some(*time) != last)
                .cloned()
        };
        if let Some((time, img)) = frame {
            last = Some(time);
            peer.write_all(&img.width().to_le_bytes())?;
            peer.write_all(&img.height().to_le_bytes())?;
            peer.write_all(img.as_raw())?;
        } else {
            peer.write_all(&[0; 8])?;
        }
    }
    Ok(())
}
pub(in crate::dockless) fn open(token: &str, op: &str, mut args: Value) -> Result<UnixStream> {
    let mut sock = UnixStream::connect(manager::service::root().join("agent.sock"))?;
    sock.set_write_timeout(Some(Duration::from_secs(2)))?;
    sock.set_read_timeout(Some(Duration::from_secs(match op {
        "_desktop_files" => 14400,
        "_desktop_studio" => 30,
        _ => 2,
    })))?;
    verify(&sock, true)?;
    ensure!(args.is_object(), "Expected desktop request");
    args["op"] = json!(op);
    args["token"] = json!(token);
    let mut line = serde_json::to_vec(&args)?;
    line.push(b'\n');
    ensure!(line.len() <= 32768, "Request too large");
    sock.write_all(&line)?;
    Ok(sock)
}
pub(super) fn call(token: &str, op: &str, args: Value) -> Result<Vec<u8>> {
    let mut sock = open(token, op, args)?;
    let mut ok = [0];
    sock.read_exact(&mut ok)
        .context("Receiver did not accept the desktop connection")?;
    let mut out = vec![];
    let limit = 16 * 1024 * 1024;
    sock.take(limit + 1).read_to_end(&mut out)?;
    ensure!(out.len() <= limit as usize, "Receiver reply too large");
    ensure!(ok == [1], "{}", String::from_utf8_lossy(&out));
    Ok(out)
}
fn wait_ready(sock: &mut UnixStream) -> Result<()> {
    let mut ack = [0; 5];
    sock.read_exact(&mut ack)?;
    ensure!(&ack == b"READY", "Invalid preview handshake");
    Ok(())
}
fn next_picture(sock: &mut UnixStream) -> Result<Option<ColorImage>> {
    sock.write_all(&[1])?;
    let mut size = [0; 8];
    sock.read_exact(&mut size)?;
    let w = u32::from_le_bytes(size[..4].try_into().unwrap()) as usize;
    let h = u32::from_le_bytes(size[4..].try_into().unwrap()) as usize;
    if w == 0 && h == 0 {
        return Ok(None);
    }
    ensure!(
        (1..=3840).contains(&w) && (1..=2160).contains(&h),
        "Invalid preview dimensions"
    );
    let mut rgb = vec![0; w * h * 3];
    sock.read_exact(&mut rgb)?;
    Ok(Some(ColorImage::from_rgb([w, h], &rgb)))
}
type Pictures = Receiver<Result<Option<(Instant, ColorImage)>>>;
fn pictures(token: String, ctx: egui::Context) -> Pictures {
    let (tx, rx) = mpsc::sync_channel(1);
    thread::spawn(move || {
        let run = || -> Result<()> {
            let mut sock = open(&token, "_desktop_preview", json!({}))?;
            wait_ready(&mut sock)?;
            loop {
                let start = Instant::now();
                let frame = next_picture(&mut sock)?.map(|image| (start, image));
                if tx.send(Ok(frame)).is_err() {
                    return Ok(());
                }
                ctx.request_repaint();
                thread::sleep(Duration::from_millis(33).saturating_sub(start.elapsed()));
            }
        };
        if let Err(e) = run() {
            let _ = tx.send(Err(e));
            ctx.request_repaint();
        }
    });
    rx
}
struct LocalRequest {
    action: String,
    result: Receiver<Result<Value>>,
}
fn agent_action(action: &str) -> bool {
    matches!(action, "give_control" | "stop_agents")
        || cfg!(any(windows,target_os = "linux"))
            && matches!(
                action,
                "session_access" | "session_input" | "forget_native" | "pause_receiver"
            )
}
fn action_notice(action: &str) -> &'static str {
    match action {
        "probe" => "Temporary file verified and removed",
        "video_source" => "Connecting to the selected video source…",
        "start_recording" => "Recording started",
        "pause_recording" => "Recording paused",
        "resume_recording" => "Recording resumed",
        "stop_recording" => "Finishing recording…",
        "save_replay" => "Saving replay…",
        "save_screenshot" => "Screenshot saved",
        "capture_profile" => "Video profile requested",
        "configure" => "Capture settings applied",
        "give_control" => "Control handed off",
        "stop_agents" if cfg!(any(windows,target_os = "linux")) => "Agent access revoked and input disabled",
        "stop_agents" => "Agents stopped and saved access forgotten",
        "session_access" => "Session permissions updated",
        "session_input" => "Controller input updated",
        "forget_native" => "Saved access revoked",
        "pause_receiver" => "Receiver paused. Start it again from Orbit.",
        _ => "",
    }
}

#[derive(Default)]
pub(crate) struct Client {
    status: Value,
    attachment: String,
    paired_peer: Option<String>,
    recovery: Option<(String, browser::Pending)>,
    issue: String,
    checked: Option<Instant>,
    pending: Option<Receiver<Result<Value>>>,
    command: Option<LocalRequest>,
    stop: Option<LocalRequest>,
    notice: Option<(Instant, String)>,
    screenshot: Option<String>,
    command_error: String,
    browser: browser::Browser,
    frames: Option<Pictures>,
    latest: Option<(Instant, u64, Arc<ColorImage>)>,
    retry: Option<Instant>,
    preview_error: String,
    texture: Option<TextureHandle>,
    expanded: bool,
}
impl Client {
    #[cfg(test)]
    pub(super) fn set_fixture(&mut self, status: Value, queue: bool) {
        self.status = status;
        self.attachment = "offline".to_string();
        self.browser = browser::Browser::fixture(queue);
    }
    fn update_attachment(&mut self, status: &Value) {
        if let Some(tag) = self.paired_peer.take()
            && let Some(pending) = self.browser.interrupt_queue()
        {
            self.recovery = Some((tag, pending));
        }
        self.browser = Default::default();
        self.paired_peer = status["paired_peer"].as_str().map(str::to_owned);
        if let Some(tag) = &self.paired_peer
            && let Some((prior, pending)) = self.recovery.take()
            && *tag == prior
        {
            self.browser.resume_review(&self.attachment, pending);
        }
    }
    pub(super) fn connected(&self) -> bool {
        self.status["connected"] == true
    }
    pub(super) fn wireless_files(&self) -> bool {
        self.connected() && self.status["wifi_files"] == true
    }
    pub(super) fn combo(&self) -> bool {
        self.connected() && self.status["combo"] == true
    }
    pub(super) fn homebrew_token(&self) -> Option<String> {
        (((self.combo() && self.status["legacy"] == false)
            || (self.wireless_files() && self.status["wifi_full"] == true))
            && !self.attachment.is_empty()
            && self.status["token"].as_str() == Some(&self.attachment))
        .then(|| self.attachment.clone())
    }
    pub(super) fn transferring(&self) -> bool {
        self.browser.busy()
    }
    fn clear_preview(&mut self, ctx: &egui::Context) {
        self.frames = None;
        self.latest = None;
        self.texture = None;
        self.retry = None;
        self.preview_error.clear();
        if std::mem::take(&mut self.expanded) {
            ctx.send_viewport_cmd(egui::ViewportCommand::Fullscreen(false));
        }
    }
    pub(super) fn poll(&mut self, ctx: &egui::Context, mode: u8) {
        let visible = matches!(mode, 1..=3) && !ctx.input(|i| i.viewport().minimized == Some(true));
        if let Some(rx) = &self.pending
            && let reply = rx.try_recv()
            && !matches!(reply, Err(TryRecvError::Empty))
        {
            let reply = reply.unwrap_or_else(|_| Err(anyhow::anyhow!("Checking USB receiver…")));
            self.pending = None;
            let status = match reply {
                Ok(v) => {
                    self.issue.clear();
                    v
                }
                Err(e) => {
                    self.issue = if e.downcast_ref::<std::io::Error>().is_some_and(|io| {
                        matches!(
                            io.kind(),
                            std::io::ErrorKind::NotFound | std::io::ErrorKind::ConnectionRefused
                        )
                    }) {
                        String::new()
                    } else {
                        e.to_string()
                    };
                    Value::Null
                }
            };
            // A missed status poll hides the preview, but isn't evidence of
            // a different device. Preserve pending commands until revalidation.
            if let Some(token) = status["token"].as_str()
                && self.attachment != token
            {
                self.attachment = token.to_owned();
                self.clear_preview(ctx);
                self.command = None;
                self.stop = None;
                self.screenshot = None;
                self.command_error.clear();
                self.notice = None;
                self.update_attachment(&status);
            }
            self.status = status;
        }
        self.poll_commands(ctx);
        if !visible || !self.connected() || self.status["fresh"] != true {
            self.clear_preview(ctx);
        } else {
            self.read_picture(ctx, mode != 1);
        }
        let interval = Duration::from_millis(if visible { 400 } else { 950 });
        if self.pending.is_none() && self.checked.is_none_or(|t| t.elapsed() >= interval) {
            self.checked = Some(Instant::now());
            let (tx, rx) = mpsc::channel();
            self.pending = Some(rx);
            let ctx = ctx.clone();
            thread::spawn(move || {
                let result = call("", "_desktop_status", json!({}))
                    .and_then(|b| Ok(serde_json::from_slice(&b)?));
                let _ = tx.send(result);
                ctx.request_repaint();
            });
        }
        ctx.request_repaint_after(interval);
    }
    fn read_picture(&mut self, ctx: &egui::Context, flat: bool) {
        if self.frames.is_none() && self.retry.is_none_or(|t| Instant::now() >= t) {
            let token = self.status["token"].as_str().unwrap_or_default();
            self.frames = Some(pictures(token.into(), ctx.clone()));
        }
        let mut changed = false;
        if let Some(rx) = &self.frames {
            match rx.try_recv() {
                Ok(Ok(Some((stamp, image)))) if stamp.elapsed() < Duration::from_secs(2) => {
                    self.preview_error.clear();
                    static SEQUENCE: std::sync::atomic::AtomicU64 =
                        std::sync::atomic::AtomicU64::new(1);
                    self.latest = Some((
                        stamp,
                        SEQUENCE.fetch_add(1, Ordering::Relaxed),
                        Arc::new(image),
                    ));
                    changed = true;
                }
                Ok(Err(_)) | Err(TryRecvError::Disconnected) => {
                    self.clear_preview(ctx);
                    self.preview_error = "Reconnecting preview…".into();
                    self.retry = Some(Instant::now() + Duration::from_secs(1));
                }
                _ => {}
            }
        }
        if self
            .latest
            .as_ref()
            .is_some_and(|(t, _, _)| t.elapsed() >= Duration::from_secs(2))
        {
            self.latest = None;
            self.texture = None;
        }
        if !flat {
            // In Console the model renderer consumes the pixels directly.
            self.texture = None;
        } else if let Some((_, _, image)) = &self.latest {
            if let Some(tex) = &mut self.texture {
                if changed {
                    tex.set(image.clone(), TextureOptions::LINEAR);
                }
            } else {
                self.texture =
                    Some(ctx.load_texture("Shared USB", image.clone(), TextureOptions::LINEAR));
            }
        }
    }
    pub(crate) fn frame(&self) -> Option<(u64, &ColorImage)> {
        self.latest
            .as_ref()
            .filter(|(stamp, _, _)| stamp.elapsed() < Duration::from_secs(2))
            .map(|(_, serial, image)| (*serial, image.as_ref()))
    }
    pub(crate) fn texture(&self) -> Option<&TextureHandle> {
        self.frame().and(self.texture.as_ref())
    }
    pub(crate) fn status(&self) -> &Value {
        &self.status
    }
    pub(crate) fn pending(&self) -> bool {
        self.command.is_some() || self.stop.is_some()
    }
    pub(crate) fn issue(&self) -> &str {
        [&self.issue, &self.command_error, &self.preview_error]
            .into_iter()
            .find(|s| !s.is_empty())
            .map(String::as_str)
            .unwrap_or_default()
    }
    pub(crate) fn notice(&self) -> &str {
        self.notice
            .as_ref()
            .filter(|(time, _)| time.elapsed() < Duration::from_secs(5))
            .map(|(_, text)| text.as_str())
            .unwrap_or_default()
    }
    pub(crate) fn send(&mut self, ctx: &egui::Context, mut cmd: Value) {
        let Some(action) = cmd["action"].as_str().map(str::to_owned) else {
            self.command_error = "Missing desktop action".into();
            return;
        };
        let emergency = action == "stop_agents";
        // Do not let a pending media operation delay the user's stop request.
        if self.stop.is_some() || !emergency && self.command.is_some() {
            return;
        }
        if action != "show_captures"
            && !matches!(action.as_str(), "video_source" | "stream_settings")
            && !(cfg!(any(windows,target_os = "linux"))
                && matches!(action.as_str(), "pause_receiver" | "forget_native")
                && self.status.is_object())
            && (!self.connected() || self.attachment.is_empty())
        {
            self.command_error = "Connect the Orbit USB receiver first.".into();
            return;
        }
        if action == "give_control" {
            cmd["revision"] = self.status["dashboard"]["revision"].clone();
        }
        let local = action == "show_captures";
        let op = if action == "probe" {
            "_desktop_files"
        } else if action == "stream_settings" {
            "_desktop_stream"
        } else if action == "video_source" {
            "_desktop_source"
        } else if agent_action(action.as_str()) {
            "_desktop_agents"
        } else {
            "_desktop_studio"
        };
        let token = if matches!(action.as_str(), "video_source" | "stream_settings") {
            self.status["token"].as_str().unwrap_or_default().to_owned()
        } else {
            self.attachment.clone()
        };
        let (tx, rx) = mpsc::channel();
        let ctx = ctx.clone();
        self.notice = None;
        self.command_error.clear();
        let req = LocalRequest { action, result: rx };
        if emergency {
            self.stop = Some(req)
        } else {
            self.command = Some(req)
        }
        thread::spawn(move || {
            let reply = if local {
                studio::panel::open_captures().map(|_| Value::Null)
            } else {
                call(&token, op, cmd).and_then(|bytes| Ok(serde_json::from_slice(&bytes)?))
            };
            let _ = tx.send(reply);
            ctx.request_repaint();
        });
    }

    fn poll_commands(&mut self, ctx: &egui::Context) {
        if self
            .notice
            .as_ref()
            .is_some_and(|(t, _)| t.elapsed() >= Duration::from_secs(5))
        {
            self.notice = None
        }
        for slot in [&mut self.command, &mut self.stop] {
            let Some(job) = slot else { continue };
            let answer = match job.result.try_recv() {
                Err(TryRecvError::Empty) => {
                    ctx.request_repaint_after(Duration::from_millis(60));
                    continue;
                }
                Err(TryRecvError::Disconnected) => Err(anyhow::anyhow!(
                    "Receiver did not confirm the action. Check status before trying again."
                )),
                Ok(reply) => reply,
            };
            let action = job.action.as_str();
            // Discard the previous poll, which might predate the action.
            // Refresh from the receiver after every result, including errors.
            self.pending = None;
            self.checked = None;
            match answer {
                Ok(v) => {
                    if self.status.is_object() && v.is_object() {
                        if agent_action(action) {
                            self.status["dashboard"] = v;
                        } else {
                            self.screenshot = v["file"].as_str().map(str::to_owned);
                            self.status["studio"] = v;
                        }
                    }
                    let notice = action_notice(action);
                    if !notice.is_empty() {
                        self.notice = Some((Instant::now(), notice.into()));
                    }
                }
                Err(e) => self.command_error = e.to_string(),
            }
            *slot = None;
        }
    }
    fn picture(&mut self, ui: &mut Ui) {
        if self.status["fresh"] != true {
            ui.label("Waiting for live video…");
            return;
        }
        if let Some(tex) = &self.texture {
            ui.add(
                egui::Image::new(tex)
                    .max_width(ui.available_width())
                    .max_height((ui.ctx().content_rect().height() - 402.).max(150.))
                    .corner_radius(14),
            );
        } else if self.preview_error.is_empty() {
            ui.spinner();
        } else {
            ui.label(&self.preview_error);
        }
        theater(ui, &mut self.expanded, self.texture.as_ref());
    }
    pub(super) fn eclipse_files(&mut self, ui: &mut Ui, rect: Rect) -> bool {
        let Some(token) = self.homebrew_token() else {
            return false;
        };
        self.browser
            .eclipse(ui, rect, &token, &self.status["transfer"]);
        true
    }
    pub(super) fn files(&mut self, ui: &mut Ui) -> bool {
        if self.wireless_files() && self.status["wifi_full"] != true {
            self.browser
                .wireless(ui, self.status["token"].as_str().unwrap_or_default());
            return true;
        }
        if !self.combo() && !self.wireless_files() {
            return false;
        }
        let token = self.status["token"].as_str().unwrap_or_default();
        let t = &self.status["transfer"];
        let agent = t["desktop"] == false;
        if agent {
            let what = match t["op"].as_str() {
                Some("download_file") => "downloading",
                Some("upload_file" | "replace_file") => "uploading",
                Some("list_directory") => "browsing",
                _ => "updating",
            };
            let who = t["actor"].as_str().unwrap_or("Agent");
            ui.label(format!(
                "{who} is {what} · File controls resume when finished"
            ));
            if let (Some(done), Some(total)) = (
                t["bytes"][0].as_u64(),
                t["bytes"][1].as_u64().filter(|v| *v > 0),
            ) {
                ui.add(egui::ProgressBar::new(done as f32 / total as f32).show_percentage());
            }
        }
        ui.add_enabled_ui(!agent, |ui| {
            self.browser.shared(
                ui,
                token,
                self.status["legacy"] == true && self.status["wifi_full"] != true,
            )
        });
        true
    }
    pub(super) fn show(&mut self, ui: &mut Ui) -> bool {
        if self.status.is_null() {
            if !self.issue.is_empty() {
                ui.colored_label(CORAL, &self.issue);
                return true;
            }
            return false;
        }
        let d = &self.status["dashboard"];
        ui.horizontal_wrapped(|ui| {
            ui.colored_label(
                if self.connected() { OK } else { SKY },
                if self.connected() && self.status["wifi_host"].is_string() {
                    "Switch 2 · Wi-Fi"
                } else if self.connected() {
                    "Switch 2 · Shared USB-C"
                } else {
                    "Orbit receiver · Waiting for Switch 2"
                },
            );
            ui.label(d["summary"].as_str().unwrap_or_default());
        });
        if self.connected() {
            self.files(ui);
            let pending = self.pending();
            if self.status["studio"]["recording"].is_boolean() {
                if let Some(cmd) = studio::panel::draw(
                    ui,
                    &self.status["studio"],
                    &mut self.expanded,
                    pending,
                    self.screenshot.as_deref(),
                ) {
                    self.send(ui.ctx(), cmd);
                }
                if !self.command_error.is_empty() {
                    ui.colored_label(CORAL, &self.command_error);
                }
            } else {
                ui.small("Waiting for Capture Studio…");
            }
            self.picture(ui);
        } else {
            note(ui, self.status["status"].as_str().unwrap_or_default());
        }
        ui.collapsing("Live agent access", |ui| {
            let d = &self.status["dashboard"];
            ui.label(d["input"].as_str().unwrap_or_default());
            if let Some(rows) = d["rows"].as_array() {
                if rows.is_empty() {
                    ui.label("No agents registered");
                }
                for row in rows {
                    ui.strong(row[0].as_str().unwrap_or_default());
                    ui.label(row[1].as_str().unwrap_or_default());
                }
            }
            #[cfg(target_os = "macos")]
            ui.small("Manage permissions or stop agents in the Orbit menu or Droppy.");
            #[cfg(any(windows,target_os = "linux"))]
            ui.small("Use Agents in Eclipse to manage access and input.");
        });
        crate::orbit_mcp::setup(ui);
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn session() -> Shared {
        let s = Arc::new(Inner::default());
        {
            let mut st = s.data.lock().unwrap();
            st.background = true;
            st.connected = true;
            st.desktop_token = "current".into();
        }
        s.publish(image::RgbImage::from_pixel(
            64,
            36,
            image::Rgb([16, 20, 44]),
        ));
        s
    }
    #[test]
    fn one_stream_supplies_model_and_studio_and_expires_when_hidden() {
        let ctx = egui::Context::default();
        let (tx, rx) = mpsc::channel();
        let mut desktop = Client {
            frames: Some(rx),
            status: json!({"connected":true,"fresh":true,"token":"current"}),
            attachment: "current".into(),
            checked: Some(Instant::now()),
            ..Default::default()
        };
        // The fixture does not use sockets or touch a physical receiver.
        tx.send(Ok(Some((
            Instant::now(),
            ColorImage::filled([48, 27], Color32::BLUE),
        ))))
        .unwrap();
        desktop.poll(&ctx, 1);
        let (id, model) = desktop.frame().unwrap();
        assert_eq!(model.pixels[0], Color32::BLUE);
        assert!(desktop.texture().is_none());
        desktop.poll(&ctx, 2);
        let texture = desktop.texture().unwrap();
        assert_eq!(texture.size(), [48, 27]);
        let tid = texture.id();
        assert_eq!(desktop.frame().unwrap().0, id);
        tx.send(Ok(Some((
            Instant::now(),
            ColorImage::filled([64, 36], Color32::RED),
        ))))
        .unwrap();
        desktop.poll(&ctx, 2);
        assert_eq!(desktop.texture().unwrap().id(), tid);
        assert_eq!(desktop.texture().unwrap().size(), [64, 36]);
        assert!(desktop.frame().unwrap().0 > id);
        desktop.poll(&ctx, 1);
        assert_eq!(desktop.frame().unwrap().1.pixels[0], Color32::RED);
        assert!(desktop.texture().is_none());
        desktop.latest.as_mut().unwrap().0 = Instant::now() - Duration::from_secs(5);
        desktop.poll(&ctx, 1);
        assert!(desktop.frame().is_none());
        desktop.poll(&ctx, 0);
        assert!(desktop.frames.is_none());
        assert!(tx.send(Ok(None)).is_err());
    }
    #[test]
    fn attachment_change_drops_stale_frames_and_command_responses() {
        let ctx = egui::Context::default();
        let (tx, rx) = mpsc::channel();
        let (action_tx, action_rx) = mpsc::channel();
        let mut desktop = Client {
            pending: Some(rx),
            latest: Some((
                Instant::now(),
                4,
                Arc::new(ColorImage::filled([64, 36], Color32::BLUE)),
            )),
            command: Some(LocalRequest {
                action: "start_recording".into(),
                result: action_rx,
            }),
            attachment: "old".into(),
            checked: Some(Instant::now()),
            ..Default::default()
        };
        tx.send(Ok(json!({"connected":true,"fresh":false,"token":"other"})))
            .unwrap();
        action_tx.send(Ok(json!({"recording":true}))).unwrap();
        desktop.poll(&ctx, 1);
        assert!(desktop.frame().is_none() && desktop.texture().is_none());
        assert!(desktop.status()["studio"]["recording"].is_null());
        assert!(desktop.notice().is_empty() && !desktop.pending());
    }
    #[test]
    fn desktop_commands_do_not_repeat_while_pending() {
        let ctx = egui::Context::default();
        let (tx, rx) = mpsc::channel();
        let mut desktop = Client {
            command: Some(LocalRequest {
                action: "pause_recording".into(),
                result: rx,
            }),
            status: json!({"connected":true,"fresh":true}),
            ..Default::default()
        };
        desktop.send(&ctx, json!({"action":"pause_recording"}));
        assert!(desktop.issue().is_empty() && desktop.pending());
        tx.send(Ok(json!({"recording":true,"paused":true})))
            .unwrap();
        desktop.poll_commands(&ctx);
        assert_eq!(desktop.notice(), "Recording paused");
        assert!(!desktop.pending());
        assert_eq!(desktop.status()["studio"]["paused"], true);
    }
    #[test]
    fn homebrew_token_requires_a_current_combo_two_attachment() {
        let mut client = Client::default();
        client.status = json!({"combo":true,"connected":true,"legacy":false,"token":"new"});
        assert!(client.homebrew_token().is_none());
        client.attachment = "new".into();
        assert_eq!(client.homebrew_token().as_deref(), Some("new"));
        client.status["legacy"] = json!(true);
        assert!(client.homebrew_token().is_none());
        client.status["legacy"] = json!(false);
        client.status["connected"] = json!(false);
        assert!(client.homebrew_token().is_none());
    }
    #[test]
    fn stale_requests_and_non_desktop_sockets_have_no_authority() {
        let s = session();
        for op in [
            "_desktop_studio",
            "_desktop_agents",
            "_desktop_files",
            "_desktop_homebrew",
            "_desktop_preview",
            "_desktop_status",
        ] {
            let cmd = json!({"op":op,"action":"configure","level":70,"token":"current","client":"Orbit desktop"});
            let (mut socket, _other) = UnixStream::pair().unwrap();
            assert!(serve(&mut socket, &s, &cmd).is_err());
        }
        for token in ["", "previous"] {
            assert!(
                reply(
                    &s,
                    &json!({"op":"_desktop_studio","action":"configure","token":token,"level":70})
                )
                .is_err()
            );
        }
        assert!(!s.data.lock().unwrap().browser_busy);
        s.disconnect();
        assert!(s.data.lock().unwrap().desktop_token.is_empty());
        assert!(
            reply(
                &s,
                &json!({"op":"_desktop_studio","token":"current","action":"capture_status"})
            )
            .is_err()
        );
    }
    #[test]
    fn shared_preview_is_demand_driven_and_bound_to_one_connection() {
        let s = session();
        let (mut a, mut b) = UnixStream::pair().unwrap();
        b.set_read_timeout(Some(Duration::from_secs(2))).unwrap();
        let server = s.clone();
        let t = thread::spawn(move || {
            let mut line = String::new();
            BufReader::new((&a).take(32768)).read_line(&mut line)?;
            preview(&mut a, &server, &serde_json::from_str(&line)?)
        });
        writeln!(b, "{}", json!({"token":"current"})).unwrap();
        wait_ready(&mut b).unwrap();
        let first = next_picture(&mut b).unwrap().unwrap();
        assert_eq!(first.size, [64, 36]);
        assert_eq!(first.pixels[0], Color32::from_rgb(16, 20, 44));
        assert!(next_picture(&mut b).unwrap().is_none());
        s.publish(image::RgbImage::new(32, 18));
        assert_eq!(next_picture(&mut b).unwrap().unwrap().size, [32, 18]);
        s.data.lock().unwrap().desktop_token = "new".into();
        assert!(next_picture(&mut b).is_err());
        assert!(t.join().unwrap().is_err());
    }
    #[test]
    fn switching_source_checks_desktop_generation_and_busy_state() {
        let s = session();
        let mut cmd = json!({"op":"_desktop_source","token":"old","address":"192.168.1.10"});
        assert!(reply(&s, &cmd).is_err());
        cmd["token"] = json!("current");
        cmd["address"] = json!("8.8.8.8");
        assert!(reply(&s, &cmd).is_err());
        s.data.lock().unwrap().browser_busy = true;
        cmd["address"] = json!("192.168.1.10");
        assert!(reply(&s, &cmd).is_err());
        let mut st = s.data.lock().unwrap();
        assert!(st.wifi_host.is_none() && !st.source_changed);
        st.wifi_host = Some("192.168.1.10".parse().unwrap());
        st.combo = None;
        st.capable = false;
        st.auth = None;
        let view = snapshot(&st);
        assert_eq!(view["wifi_host"], "192.168.1.10");
        assert_eq!(view["local_capable"], false);
        assert_eq!(view["studio"]["usb_mbps"], 0.);
        st.source_changed = true;
        assert_eq!(snapshot(&st)["fresh"], false);
    }
    #[test]
    fn desktop_status_omits_pairing_key_and_mcp_access() {
        let s = session();
        let v: Value =
            serde_json::from_slice(&reply(&s, &json!({"op":"_desktop_status"})).unwrap()).unwrap();
        assert_eq!(v["connected"], true);
        assert_eq!(v["studio"]["size"], json!([64, 36]));
        assert!(v.get("auth").is_none());
        assert!(v["dashboard"].get("clients").is_none());
        assert!(
            reply(
                &s,
                &json!({"op":"_desktop_files","token":"current","action":"list","path":"/"})
            )
            .is_err()
        );
        let st = s.data.lock().unwrap();
        assert!(!st.armed && st.access.mask == 0 && !st.manager.locked());
    }
}

#[cfg(test)]
#[test]
fn shared_widgets_show_both_routes_and_keep_studio_visible() {
    use egui::epaint::Shape;
    fn collect(shape: &Shape, found: &mut Vec<String>) {
        match shape {
            Shape::Text(t) => found.push(t.galley.text().to_owned()),
            Shape::Vec(shapes) => {
                for s in shapes {
                    collect(s, found)
                }
            }
            _ => {}
        }
    }
    let ctx = egui::Context::default();
    let mut client = Client::default();
    let mut v = snapshot(&State::default());
    v["combo"] = json!(true);
    v["connected"] = json!(true);
    v["token"] = json!("offline");
    v["transfer"] =
        json!({"actor":"ChatGPT","desktop":false,"op":"download_file","bytes":[512,1024]});
    client.status = v;
    for width in [495., 800.] {
        let output = ctx.run(
            egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(
                    egui::Pos2::ZERO,
                    egui::vec2(width, 590.),
                )),
                ..Default::default()
            },
            |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| {
                    assert!(client.show(ui));
                    assert!(ui.min_rect().width() <= width + 1.0);
                });
            },
        );
        let mut found = vec![];
        for s in output.shapes {
            collect(&s.shape, &mut found)
        }
        let text = found.join(" ");
        for title in [
            "Shared USB-C",
            "ChatGPT is downloading",
            "File exchange in /Orbit",
            "Browse microSD",
            "Capture Studio",
            "Live agent access",
        ] {
            assert!(text.contains(title), "Missing {title} at {width}: {text}");
        }
    }
    client.status = json!({"wifi_host":"192.168.1.5","wifi_files":true,
        "connected":true,"token":"wireless","legacy":true});
    client.attachment = "wireless".into();
    assert!(client.homebrew_token().is_none());
    let output = ctx.run(Default::default(), |ctx| {
        egui::CentralPanel::default().show(ctx, |ui| {
            assert!(client.show(ui));
        });
    });
    let mut found = vec![];
    for item in output.shapes {
        collect(&item.shape, &mut found);
    }
    let text = found.join(" ");
    assert!(text.contains("Open Wi-Fi exchange") && !text.contains("Browse microSD"));
    client.status["wifi_full"] = json!(true);
    assert_eq!(client.homebrew_token().as_deref(), Some("wireless"));
    client.status["wifi_files"] = json!(false);
    assert!(!client.wireless_files());
}

pub(crate) fn local_pad(token: &str, command: Value) -> Result<()> {
    call(token, "_desktop_pad", command).map(|_| ())
}
