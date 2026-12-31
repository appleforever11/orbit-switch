//! Desktop-only observer for NS2Bench. Controller commands stay in its MCP server.
use super::*;
use anyhow::{Context as _, Result, ensure};
use serde::Deserialize;
use std::io::{BufRead, BufReader, Read, Write};
use std::net::{Shutdown, SocketAddr, TcpStream};
use std::sync::atomic::Ordering;

const BASE: &str = "http://127.0.0.1:7630";
const MCP: &str = "http://127.0.0.1:7630/mcp";
#[derive(Deserialize, Clone)]
struct Console {
    id: String,
    name: String,
    model: String,
}
#[derive(Deserialize)]
struct List {
    consoles: Vec<Console>,
    controller_on: Option<String>,
}
#[derive(Deserialize)]
struct Health {
    video: bool,
    input: bool,
    agents_allowed: bool,
}
impl List {
    fn target(&self, id: &str) -> Result<&Console> {
        let mut matches = self.consoles.iter().filter(|c| c.id == id);
        let c = matches.next().context("Console is no longer available")?;
        ensure!(
            matches.next().is_none()
                && c.model == "switch2"
                && !id.is_empty()
                && id.len() <= 128
                && id
                    .bytes()
                    .all(|v| v.is_ascii_alphanumeric() || b"-_.".contains(&v)),
            "Choose a unique Switch 2 in NS2Bench"
        );
        Ok(c)
    }
}
fn client(seconds: u64) -> ureq::Agent {
    ureq::Agent::config_builder()
        .proxy(None)
        .max_redirects(0)
        .max_redirects_will_error(true)
        .timeout_connect(Some(Duration::from_secs(2)))
        .timeout_recv_response(Some(Duration::from_secs(4)))
        .timeout_global(Some(Duration::from_secs(seconds)))
        .build()
        .into()
}
fn list(base: &str) -> Result<List> {
    let mut r = client(5).get(format!("{base}/api/consoles")).call()?;
    Ok(r.body_mut().with_config().limit(262144).read_json()?)
}
fn health(base: &str, id: &str) -> Result<Health> {
    let mut r = client(5)
        .get(format!("{base}/api/health"))
        .header("X-NS2Bench-Console", id)
        .call()?;
    Ok(r.body_mut().with_config().limit(65536).read_json()?)
}
fn block(base: &str) -> Result<()> {
    let r = client(5)
        .post(format!("{base}/api/control"))
        .send_json(serde_json::json!({"manual_only":true,"source":"orbit"}))?;
    ensure!(
        r.status().is_success(),
        "NS2Bench rejected the stop request"
    );
    Ok(())
}
fn frame(input: &mut impl BufRead) -> Result<ColorImage> {
    let mut len = None;
    let mut boundary = false;
    let mut complete = false;
    for _ in 0..12 {
        let mut line = String::new();
        let n = input.by_ref().take(512).read_line(&mut line)?;
        ensure!(
            (1..512).contains(&n) && line.ends_with('\n'),
            "Missing frame header"
        );
        let line = line.trim();
        if line == "--frame" {
            boundary = true;
            continue;
        }
        if line.is_empty() && boundary {
            complete = true;
            break;
        }
        if let Some((k, v)) = line.split_once(':')
            && k.eq_ignore_ascii_case("content-length")
        {
            ensure!(len.is_none(), "Duplicate frame length");
            len = Some(v.trim().parse::<usize>()?);
        }
    }
    let len = len.context("Missing frame size")?;
    ensure!(
        complete && (1..=4_000_000).contains(&len),
        "Invalid video frame"
    );
    let mut data = vec![0; len];
    input.read_exact(&mut data)?;
    let mut decoder =
        image::ImageReader::with_format(std::io::Cursor::new(data), image::ImageFormat::Jpeg);
    let mut limits = image::Limits::default();
    limits.max_image_width = Some(1920);
    limits.max_image_height = Some(1080);
    limits.max_alloc = Some(32_000_000);
    decoder.limits(limits);
    let img = decoder.decode()?.into_rgb8();
    Ok(ColorImage::from_rgb(
        [img.width() as usize, img.height() as usize],
        img.as_raw(),
    ))
}
// HTTP/1.0 avoids chunked transfer encoding. Retain a socket handle so
// closing a preview interrupts even an idle camera with no frames.
fn stream(addr: SocketAddr, id: &str) -> Result<BufReader<TcpStream>> {
    ensure!(addr.ip().is_loopback(), "Expected a local service");
    let mut socket = TcpStream::connect_timeout(&addr, Duration::from_secs(2))?;
    socket.set_read_timeout(Some(Duration::from_secs(6)))?;
    socket.set_write_timeout(Some(Duration::from_secs(2)))?;
    write!(
        socket,
        "GET /stream.mjpg?width=960&fps=12 HTTP/1.0\r\nHost: {addr}\r\nX-NS2Bench-Console: {id}\r\nConnection: close\r\n\r\n"
    )?;
    let mut input = BufReader::new(socket);
    let mut multipart = false;
    for line_no in 0..64 {
        let mut line = String::new();
        let n = input.by_ref().take(2048).read_line(&mut line)?;
        ensure!(
            (1..2048).contains(&n) && line.ends_with('\n'),
            "Invalid stream response"
        );
        if line_no == 0 {
            ensure!(
                line.split_ascii_whitespace().nth(1) == Some("200"),
                "Preview unavailable"
            );
        }
        if line.trim().is_empty() {
            ensure!(multipart, "Missing MJPEG content type");
            return Ok(input);
        }
        if let Some((k, v)) = line.split_once(':')
            && k.eq_ignore_ascii_case("content-type")
        {
            multipart = v.trim().starts_with("multipart/x-mixed-replace");
        }
    }
    anyhow::bail!("Excessive stream headers")
}
struct Feed {
    socket: Arc<std::sync::Mutex<Option<TcpStream>>>,
    cancel: Arc<AtomicBool>,
    rx: Receiver<Result<ColorImage>>,
    texture: Option<TextureHandle>,
    last: Instant,
}
impl Drop for Feed {
    fn drop(&mut self) {
        self.cancel.store(true, Ordering::Release);
        if let Ok(mut guard) = self.socket.lock()
            && let Some(socket) = guard.take()
        {
            let _ = socket.shutdown(Shutdown::Both);
        }
    }
}
impl Feed {
    fn start(id: String, ctx: egui::Context) -> Self {
        let (tx, rx) = mpsc::sync_channel(1);
        let cancel = Arc::new(AtomicBool::new(false));
        let stop = cancel.clone();
        let socket = Arc::new(std::sync::Mutex::new(None));
        let handle = socket.clone();
        thread::spawn(move || {
            let result = (|| -> Result<()> {
                list(BASE)?.target(&id)?;
                if stop.load(Ordering::Acquire) {
                    return Ok(());
                }
                let mut reader = stream(([127, 0, 0, 1], 7630).into(), &id)?;
                *handle.lock().unwrap() = Some(reader.get_ref().try_clone()?);
                while !stop.load(Ordering::Acquire) {
                    let img = frame(&mut reader)?;
                    if tx.send(Ok(img)).is_err() {
                        break;
                    }
                    ctx.request_repaint();
                }
                Ok(())
            })();
            if let Err(e) = result {
                let _ = tx.send(Err(e));
                ctx.request_repaint();
            }
        });
        Self {
            socket,
            cancel,
            rx,
            texture: None,
            last: Instant::now(),
        }
    }
}
#[derive(Default)]
pub(super) struct Bench {
    usb: bool,
    user_selected: bool,
    dockless: crate::dockless::PanelState,
    list: Option<List>,
    id: String,
    health: Option<Health>,
    feed: Option<Feed>,
    discovery: Option<Receiver<Result<List>>>,
    check: Option<Receiver<Result<Health>>>,
    blocking: Option<Receiver<Result<()>>>,
    message: String,
    next: Option<Instant>,
}
fn job<T: Send + 'static>(
    ui: &Ui,
    f: impl FnOnce() -> Result<T> + Send + 'static,
) -> Receiver<Result<T>> {
    let (tx, rx) = mpsc::channel();
    let ctx = ui.ctx().clone();
    thread::spawn(move || {
        let _ = tx.send(f());
        ctx.request_repaint();
    });
    rx
}
fn poll<T>(slot: &mut Option<Receiver<Result<T>>>) -> Option<Result<T>> {
    let result = match slot.as_ref()?.try_recv() {
        Ok(v) => v,
        Err(mpsc::TryRecvError::Empty) => return None,
        Err(_) => Err(anyhow::anyhow!("Connection stopped")),
    };
    *slot = None;
    Some(result)
}
impl Bench {
    pub(crate) fn usb_connected(&self) -> bool {
        self.dockless.connected()
    }
    pub(crate) fn homebrew_token(&self) -> Option<String> {
        self.dockless.homebrew_token()
    }
    pub(crate) fn can_share_files(&self) -> bool {
        self.dockless.combo()
    }
    pub(crate) fn transferring(&self) -> bool {
        self.dockless.transferring()
    }
    pub(crate) fn eclipse_files(&mut self, ui: &mut Ui, rect: Rect) -> bool {
        self.dockless.eclipse_files(ui, rect)
    }
    pub(crate) fn files(&mut self, ui: &mut Ui) -> bool {
        self.dockless.shared_files(ui)
    }
    pub(crate) fn select_usb(&mut self) {
        self.usb = true;
        self.reset_target();
    }
    pub(crate) fn poll_receiver(&mut self, ctx: &egui::Context, opened: bool) {
        self.eclipse_poll(ctx, if opened { 3 } else { 0 });
    }
    pub(crate) fn eclipse_frame(&self) -> Option<(u64, &egui::ColorImage)> {
        self.dockless.eclipse_client().frame()
    }
    pub(crate) fn eclipse_texture(&self) -> Option<&egui::TextureHandle> {
        self.dockless.eclipse_client().texture()
    }
    #[cfg(test)]
    pub(crate) fn set_fixture(&mut self,status:serde_json::Value,queue:bool){self.dockless.set_fixture(status,queue);}
    pub(crate) fn eclipse_status(&self) -> &serde_json::Value {
        self.dockless.eclipse_client().status()
    }
    pub(crate) fn eclipse_issue(&self) -> &str {
        self.dockless.eclipse_client().issue()
    }
    pub(crate) fn eclipse_notice(&self) -> &str {
        self.dockless.eclipse_client().notice()
    }
    pub(crate) fn eclipse_pending(&self) -> bool {
        self.dockless.eclipse_client().pending()
    }
    pub(crate) fn eclipse_send(&mut self, ctx: &egui::Context, command: serde_json::Value) {
        self.dockless.eclipse_send(ctx, command)
    }

    // Keep shared status and any file worker alive across workspace changes.
    // 0 = status, 1 = model, 2 = Studio, 3 = legacy Bench.
    pub(crate) fn eclipse_poll(&mut self, ctx: &egui::Context, mode: u8) {
        self.dockless
            .poll(ctx, if mode == 3 && !self.usb { 0 } else { mode });
        if mode != 3 {
            self.reset_target();
            if self.dockless.direct() && !self.transferring() {
                self.dockless = Default::default();
            }
        }
        if !self.user_selected && self.dockless.connected() && !self.usb {
            self.select_usb();
        }
    }
    fn reset_target(&mut self) {
        self.check = None;
        self.health = None;
        self.feed = None;
        self.next = None;
    }
    pub(super) fn show(&mut self, ui: &mut Ui) {
        let old = self.usb;
        ui.horizontal(|ui| {
            ui.add_enabled_ui(!self.dockless.direct() || !self.transferring(), |ui| {
                if ui
                    .selectable_value(&mut self.usb, false, "NS2Bench")
                    .clicked()
                {
                    self.user_selected = true;
                }
                if ui
                    .selectable_value(&mut self.usb, true, "Dockless USB-C or Wi-Fi")
                    .clicked()
                {
                    self.user_selected = true;
                }
            });
        });
        if old != self.usb {
            self.reset_target();
            self.list = None;
            self.id.clear();
            self.discovery = None;
            if self.dockless.direct() {
                self.dockless = Default::default();
            }
        }
        if self.usb {
            self.dockless.show(ui);
            return;
        }

        if let Some(result) = poll(&mut self.discovery) {
            match result {
                Ok(list) => {
                    let ids: Vec<_> = list
                        .consoles
                        .iter()
                        .filter(|c| list.target(&c.id).is_ok())
                        .map(|c| c.id.clone())
                        .collect();
                    self.id = if ids.len() == 1 {
                        ids[0].clone()
                    } else {
                        String::new()
                    };
                    self.message = if ids.is_empty() {
                        "No Switch 2 profile. Add one in NS2Bench.".into()
                    } else {
                        String::new()
                    };
                    self.list = Some(list);
                }
                Err(e) => {
                    self.message = format!(
                        "Cannot reach NS2Bench. Open the desktop app and check its local API. {e}"
                    )
                }
            }
        }
        if let Some(result) = poll(&mut self.check) {
            match result {
                Ok(h) => self.health = Some(h),
                Err(_) => {
                    self.health = None;
                    self.feed = None;
                    self.list = None;
                    self.id.clear();
                    self.message = "Connection lost. Reconnect to confirm the console.".into();
                }
            }
        }
        if let Some(result) = poll(&mut self.blocking) {
            self.message = if result.is_ok() {
                "NS2Bench accepted the block request. Only its local controls can restore agent input.".into()
            } else {
                "Could not confirm the block. Use Block agents in NS2Bench immediately.".into()
            };
            self.next = None;
            self.check = None;
            self.health = None;
        }
        ui.horizontal_wrapped(|ui| {
            #[cfg(target_os = "macos")]
            if ui.button("Open NS2Bench").clicked()
                && std::process::Command::new("/usr/bin/open")
                    .args(["-a", "NS2Bench"])
                    .spawn()
                    .is_err()
            {
                self.message = "Could not launch NS2Bench.".into();
            }
            if ui
                .add_enabled(
                    self.discovery.is_none(),
                    Button::new(if self.list.is_some() {
                        "Reconnect"
                    } else {
                        "Connect"
                    }),
                )
                .clicked()
            {
                self.reset_target();
                self.id.clear();
                self.list = None;
                self.message.clear();
                self.discovery = Some(job(ui, || list(BASE)));
            }
            if self.discovery.is_some() {
                ui.spinner();
            }
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if ui
                    .add_enabled(
                        self.blocking.is_none(),
                        Button::new(RichText::new("Block all agent input").color(Color32::WHITE))
                            .fill(Color32::from_rgb(160, 51, 68)),
                    )
                    .clicked()
                {
                    self.blocking = Some(job(ui, || block(BASE)));
                }
            });
        });
        if let Some(list) = &self.list {
            let old = self.id.clone();
            ui.horizontal_wrapped(|ui| {
                for c in &list.consoles {
                    if list.target(&c.id).is_ok() {
                        ui.selectable_value(
                            &mut self.id,
                            c.id.clone(),
                            format!("{}  ·  {}", c.name, c.id),
                        );
                    }
                }
            });
            if old != self.id {
                self.reset_target();
            }
        }
        if !self.id.is_empty() {
            if self.check.is_none() && self.next.is_none_or(|at| Instant::now() >= at) {
                let id = self.id.clone();
                self.check = Some(job(ui, move || health(BASE, &id)));
                self.next = Some(Instant::now() + Duration::from_secs(2));
            }
            ui.ctx().request_repaint_after(Duration::from_millis(400));
            if let Some(h) = &self.health {
                ui.horizontal_wrapped(|ui| {
                    for (ok, yes, no) in [
                        (h.video, "Video ready", "No picture"),
                        (h.input, "Bridge ready", "No input bridge"),
                        (h.agents_allowed, "Agent input allowed", "Agents blocked"),
                    ] {
                        ui.colored_label(
                            if ok { OK } else { CORAL },
                            format!("●  {}", if ok { yes } else { no }),
                        );
                    }
                });
                if self.list.as_ref().and_then(|l| l.controller_on.as_ref()) != Some(&self.id) {
                    note(
                        ui,
                        "Controller assignment was not confirmed for this console at connection. Check Devices in NS2Bench.",
                    );
                }
            }
            if self.feed.is_some() {
                if ui.button("Stop preview").clicked() {
                    self.feed = None;
                }
            } else if ui.button("Start live preview").clicked() {
                self.message.clear();
                self.feed = Some(Feed::start(self.id.clone(), ui.ctx().clone()));
            }
        }
        if let Some(feed) = &mut self.feed {
            let mut failed = false;
            match feed.rx.try_recv() {
                Ok(Ok(image)) => {
                    if let Some(tex) = &mut feed.texture {
                        tex.set(image, TextureOptions::LINEAR);
                    } else {
                        feed.texture = Some(ui.ctx().load_texture(
                            "Switch 2 preview",
                            image,
                            TextureOptions::LINEAR,
                        ));
                    }
                    feed.last = Instant::now();
                }
                Err(mpsc::TryRecvError::Empty) => (),
                _ => failed = true,
            }
            if failed || feed.last.elapsed() > Duration::from_secs(8) {
                self.message =
                    "No fresh picture. Check Picture & sound, then restart the preview.".into();
                self.feed = None;
            } else if let Some(tex) = &feed.texture
                && feed.last.elapsed() < Duration::from_secs(2)
            {
                ui.add(
                    egui::Image::new(tex)
                        .max_width(ui.available_width())
                        .max_height((ui.ctx().content_rect().height() - 410.).max(150.))
                        .corner_radius(14),
                );
            } else {
                ui.label("Waiting for a fresh frame…");
            }
        }
        if !self.message.is_empty() {
            ui.label(&self.message);
        }
        if self.feed.is_none() {
            ui.add_space(4.);
            Frame::new().fill(Color32::from_white_alpha(13)).corner_radius(18).inner_margin(18).show(ui,|ui|{
                ui.set_width(ui.available_width());
                for (name,desc) in [
                    ("Picture & sound","Connect dock HDMI to the capture card and its USB cable to the Mac. Select the card in NS2Bench."),
                    ("Controller","Connect an NS2Bench input bridge to the console and assign it in Devices. Capture alone supports viewing."),
                    ("Agent access","Connect your MCP client to the local service. Ask it to identify the console and read the screen before sending input.") ]{
                    ui.label(RichText::new(name).font(bold(15.))); note(ui,desc);
                }
                ui.horizontal_wrapped(|ui|{ui.monospace(MCP);if ui.button("Copy address").clicked(){ui.ctx().copy_text(MCP.into());}});
                ui.hyperlink_to("NS2Bench setup guide","https://ns2bench.phantomptr.com/setup/");
            });
        }
        note(
            ui,
            "Closing this panel stops Orbit’s preview. Agent access is controlled separately in NS2Bench.",
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::net::TcpListener;
    #[test]
    fn reject_ambiguous_and_wrong_targets() {
        let list:List=serde_json::from_str(r#"{"consoles":[{"id":"a","name":"OLED","model":"switch1"},{"id":"b","name":"Two","model":"switch2"},{"id":"b","name":"Other","model":"switch2"},{"id":"bad\n","name":"Bad","model":"switch2"}]}"#).unwrap();
        for name in ["a", "b", "c", "bad\n", ""] {
            assert!(list.target(name).is_err());
        }
    }
    #[test]
    fn bounded_frames() {
        for b in [
            "--frame\r\nContent-Length: 99999999\r\n\r\n",
            "--frame\r\nContent-Length: 3\r\n\r\nabc",
            "--frame\r\nContent-Length: 3\r\n\r\n",
        ] {
            assert!(frame(&mut b.as_bytes()).is_err());
        }
    }
    #[test]
    fn local_bridge_contract() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = listener.local_addr().unwrap();
        let base = format!("http://{addr}");
        let worker = thread::spawn(move || {
            for path in [
                "/api/consoles",
                "/api/health",
                "/stream.mjpg?width=960&fps=12",
                "/api/control",
            ] {
                let (mut s, _) = listener.accept().unwrap();
                s.set_read_timeout(Some(Duration::from_secs(3))).unwrap();
                let mut rd = BufReader::new(s.try_clone().unwrap());
                let mut line = String::new();
                rd.read_line(&mut line).unwrap();
                assert_eq!(line.split_ascii_whitespace().nth(1), Some(path));
                let mut headers = String::new();
                while !headers.ends_with("\r\n\r\n") {
                    assert!(rd.read_line(&mut headers).unwrap() > 0);
                }
                if path.starts_with("/stream") || path == "/api/health" {
                    assert!(
                        headers
                            .to_lowercase()
                            .contains("x-ns2bench-console: second")
                    );
                }
                if path.starts_with("/stream") {
                    let jpg = include_bytes!("../assets/Link.jpg");
                    write!(s,"HTTP/1.0 200 OK\r\nContent-Type: multipart/x-mixed-replace; boundary=frame\r\n\r\n").unwrap();
                    for _ in 0..2 {
                        write!(
                            s,
                            "--frame\r\nContent-Type: image/jpeg\r\nContent-Length: {}\r\n\r\n",
                            jpg.len()
                        )
                        .unwrap();
                        s.write_all(jpg).unwrap();
                        s.write_all(b"\r\n").unwrap();
                    }
                    continue;
                }
                let body = match path {
                    "/api/consoles" => {
                        r#"{"consoles":[{"id":"second","name":"Desk","model":"switch2"}],"controller_on":"second"}"#
                    }
                    "/api/health" => r#"{"video":true,"input":false,"agents_allowed":false}"#,
                    _ => {
                        assert!(line.starts_with("POST "));
                        let v: serde_json::Value = serde_json::Deserializer::from_reader(rd)
                            .into_iter()
                            .next()
                            .unwrap()
                            .unwrap();
                        assert_eq!(v["manual_only"], true);
                        "{}"
                    }
                };
                write!(s,"HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",body.len()).unwrap();
            }
        });
        let l = list(&base).unwrap();
        let c = l.target("second").unwrap();
        let h = health(&base, &c.id).unwrap();
        assert!(h.video && !h.input && !h.agents_allowed);
        let mut r = stream(addr, &c.id).unwrap();
        assert_eq!(frame(&mut r).unwrap().size, frame(&mut r).unwrap().size);
        block(&base).unwrap();
        worker.join().unwrap();
    }
}
