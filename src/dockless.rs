// Dockless Switch 2. One panel or background process owns the USB session. All agent commands
// are opt-in, local to this account, and expire on the console itself.
use super::*;
use anyhow::{Context as _, Result, bail, ensure};
use nusb::{
    Endpoint, MaybeFuture,
    transfer::{Bulk, In, Out},
};
use serde_json::{Value, json};
use std::io::{BufRead, BufReader, Read, Write};
#[cfg(windows)]
use uds_windows::{UnixListener,UnixStream};
#[cfg(unix)]
use std::os::unix::{
    fs::{DirBuilderExt, MetadataExt},
    net::{UnixListener, UnixStream},
};
use std::sync::{Mutex, atomic::Ordering};
mod agent;
mod browser;
#[cfg(any(windows,target_os = "linux", test))]
pub(crate) mod media_tools;
pub(crate) use browser::homebrew::Homebrew;
mod desktop;
pub(crate) use desktop::local_pad;
mod drive;
mod names;
pub(crate) use names::nfc;
mod manager;
pub(crate) mod recovery;
#[cfg(any(windows,target_os = "linux"))]
pub(crate) use manager::linux::verify_receiver;
pub(crate) use manager::service::{background, launch};
mod studio;
mod video;

const KEYS: [&str; 20] = [
    "A", "B", "X", "Y", "LS", "RS", "L", "R", "ZL", "ZR", "PLUS", "MINUS", "LEFT", "UP", "RIGHT",
    "DOWN", "", "", "HOME", "CAPTURE",
];
pub(crate) fn report(args: &Value) -> Result<[u8; 20]> {
    let mut mask = 0u32;
    if let Some(buttons) = args.get("buttons") {
        for name in buttons.as_array().context("Expected buttons")? {
            let key = name
                .as_str()
                .filter(|k| !k.is_empty())
                .context("Invalid button")?;
            mask |= 1
                << KEYS
                    .iter()
                    .position(|k| k.eq_ignore_ascii_case(key))
                    .context("Unknown button")?;
        }
    }
    let duration = args
        .get("hold_ms")
        .map_or(Some(100), Value::as_u64)
        .context("Invalid time")?;
    ensure!((50..=1000).contains(&duration), "Hold for 50 to 1000 ms");
    let mut packet = [0; 20];
    packet[..4].copy_from_slice(b"ORP1");
    packet[4..8].copy_from_slice(&mask.to_le_bytes());
    for (i, key) in ["lx", "ly", "rx", "ry"].iter().enumerate() {
        let val = args
            .get(key)
            .map_or(Some(0.), Value::as_f64)
            .context("Invalid axis")?;
        ensure!((-1.0..=1.0).contains(&val), "Axis outside -1 to 1");
        packet[8 + i * 2..10 + i * 2]
            .copy_from_slice(&((val * 32767.).round() as i16).to_le_bytes());
    }
    ensure!(packet[4..16].iter().any(|x| *x != 0), "No input");
    packet[16..].copy_from_slice(&(duration as u32).to_le_bytes());
    Ok(packet)
}

#[derive(Default)]
struct State {
    network: network::Link,
    paired_peer: Option<String>,
    wifi_full: bool,
    service_revision: u16,
    checked_card: bool,
    wifi_files: Option<(std::net::Ipv4Addr, [u8; 32])>,
    wifi_input: Option<wifi::Input>,
    wifi_host: Option<std::net::Ipv4Addr>,
    source_changed: bool,
    background: bool,
    desktop_token: String,
    browser_busy: bool,
    manager: manager::Manager,
    studio: studio::Studio,
    access: agent::Access,
    frame: Option<(Instant, Arc<image::RgbImage>)>,
    status: String,
    connected: bool,
    combo: Option<nusb::DeviceId>,
    capable: bool,
    native_touch: bool,
    armed: bool,
    last_pad: Option<Instant>,
    auth: Option<[u8; 32]>,
    out: Option<Endpoint<Bulk, Out>>,
}
#[derive(Default)]
struct Inner {
    data: Mutex<State>,
    done: AtomicBool,
    _lock: Option<std::fs::File>,
}
type Shared = Arc<Inner>;
impl Inner {
    fn publish(&self, img: image::RgbImage) {
        let mut st = self.data.lock().unwrap();
        let img = Arc::new(img);
        if st
            .frame
            .as_ref()
            .is_some_and(|(t, _)| t.elapsed() > Duration::from_millis(180))
        {
            st.network.stalls += 1;
        }
        st.network.frames += 1;
        st.studio.picture(img.clone());
        // Also expire before replacing the timestamp if a file transfer blocked polling.
        st.expire_input();
        st.frame = Some((Instant::now(), img));
    }
    fn stop(&self) {
        self.done.store(true, Ordering::Release);
        self.disconnect();
    }
    fn disconnect(&self) {
        let mut s = self.data.lock().unwrap();
        s.disarm();
        s.reset_agents();
        s.paired_peer = None;
        s.service_revision = 0;
        s.checked_card = false;
        s.wifi_files = None;
        s.wifi_full = false;
        s.wifi_input = None;
        s.network.reset();
        s.studio.disconnect();
        s.desktop_token.clear();
        s.native_touch = false;
        s.connected = false;
        s.frame = None;
        s.combo = None;
        s.capable = false;
        if let Some(mut out) = s.out.take() {
            let _ = send(&mut out, b"STOP\0\0\0\0", s.auth);
        }
    }
}
fn send(out: &mut Endpoint<Bulk, Out>, data: &[u8], auth: Option<[u8; 32]>) -> Result<()> {
    let full;
    let data = if let Some(k) = auth {
        full = [data, &k].concat();
        full.as_slice()
    } else {
        data
    };
    let mut buf = out.allocate(data.len());
    buf.extend_from_slice(data);
    out.submit(buf);
    let packet = out
        .wait_next_complete(Duration::from_millis(400))
        .context("USB write timed out")?;
    packet.status?;
    ensure!(packet.actual_len == data.len(), "Incomplete write");
    Ok(())
}
impl State {
    fn fresh(&self) -> bool {
        self.connected
            && !self.source_changed
            && self
                .frame
                .as_ref()
                .is_some_and(|(t, _)| t.elapsed() < Duration::from_secs(2))
    }
    fn disarm(&mut self) {
        self.end_local();
        if self.armed {
            let mut neutral = [0; 20];
            neutral[..4].copy_from_slice(b"ORP1");
            let _ = self.send_local(&neutral);
        }
        self.armed = false;
        self.manager.auto_input_owner = None;
        self.last_pad = None;
    }
    // Consent is connection-local. Never turn it on in response to a new frame.
    fn expire_input(&mut self) {
        self.expire_local();
        if self.armed
            && (!self.auto_input_valid()
                || !self.connected
                || !self.capable
                || self
                    .frame
                    .as_ref()
                    .is_none_or(|(t, _)| t.elapsed() >= Duration::from_secs(15)))
        {
            self.disarm();
        }
    }
    fn input_label(&self) -> &'static str {
        if !self.armed {
            if self.wifi_host.is_some() {
                "Wi-Fi input off"
            } else {
                "USB input off"
            }
        } else if !self.fresh() {
            "Input paused · waiting for video"
        } else {
            if self.wifi_host.is_some() {
                "Wi-Fi input on"
            } else {
                "USB input on"
            }
        }
    }
    fn keep_pad(&mut self) {
        self.expire_input();
        if self.armed && !self.fresh() {
            // Cancel an in-flight press once. No commands are queued or replayed.
            if self.last_pad.take().is_some() {
                let mut neutral = [0u8; 20];
                neutral[..4].copy_from_slice(b"ORP1");
                neutral[16..].copy_from_slice(&50u32.to_le_bytes());
                if self.send_local(&neutral).is_err() {
                    self.disarm();
                }
            }
            return;
        }
        if self.armed
            && self.fresh()
            && self
                .last_pad
                .is_some_and(|i| i.elapsed() >= Duration::from_secs(7))
        {
            let mut neutral = [0u8; 20];
            neutral[..4].copy_from_slice(b"ORP1");
            neutral[16..].copy_from_slice(&50u32.to_le_bytes());
            if self.send_local(&neutral).is_ok() {
                self.last_pad = Some(Instant::now());
            } else {
                self.disarm();
            }
        }
    }
    fn press(&mut self, cmd: &Value) -> Result<()> {
        self.expire_input();
        ensure!(
            self.armed && self.capable && self.fresh(),
            "Controller input is off or the picture is stale"
        );
        let p = report(cmd)?;
        if let Err(e) = self.send_local(&p) {
            self.armed = false;
            self.manager.auto_input_owner = None;
            self.last_pad = None;
            return Err(e);
        }
        self.last_pad = Some(Instant::now());
        self.track_input(cmd, p);
        Ok(())
    }
}
mod network;
mod wifi;
mod wire;
pub(crate) use network::discover;
fn capture(s: &Shared) -> Result<()> {
    let devices: Vec<_> = nusb::list_devices()
        .wait()?
        .filter(|d| (d.vendor_id(), d.product_id()) == (0x1209, 0xbeeb))
        .collect();
    let [device] = devices.as_slice() else {
        bail!(
            "Connect exactly one Switch 2 running OunceDVR using the bottom USB-C port. File transfer must release USB first."
        )
    };
    let combo = matches!(
        device.product_string(),
        Some("Orbit Combo 1" | "Orbit Combo 2")
    )
    .then(|| device.id());
    let capable = combo.is_some() || device.product_string() == Some("Orbit OunceDVR 1");
    ensure!(
        capable || device.product_string() == Some("OunceDVR"),
        "Unrecognized capture device"
    );
    let intf = device.open().wait()?.claim_interface(0).wait()?;
    let mut input = intf.endpoint::<Bulk, In>(0x81)?;
    let mut out = intf.endpoint::<Bulk, Out>(1)?;
    if capable {
        out.clear_halt().wait()?;
        input.clear_halt().wait()?;
    }
    {
        let mut state = s.data.lock().unwrap();
        if s.done.load(Ordering::Acquire) {
            return Ok(());
        }
        if state.source_changed {
            return Ok(());
        }
        state.auth = if device.product_string() == Some("Orbit Combo 2") {
            Some(drive::key()?)
        } else {
            None
        };
        // Only identifies this attachment. The desktop peer must also authenticate.
        state.desktop_token = format!(
            "{:016x}",
            getrandom::u64().map_err(|_| anyhow::anyhow!("No session ID"))?
        );
        send(&mut out, b"STRT\x03\0\0\0", state.auth)?;
        state.out = Some(out);
        state.connected = true;
        state.network.usb_failed = false;
        state.capable = capable;
        // 0x0104 and earlier accept only the pad. Never probe an old helper with input.
        state.native_touch = device.product_string() == Some("Orbit Combo 2")
            && matches!(device.device_version(), 0x0105..=0x0108);
        state.service_revision = device.device_version();
        state.combo = combo;
        state.begin_input_connection();
        manager::service::restore(&mut state);
        state.status = if combo.is_some() {
            "Orbit Combo · Video, input and files"
        } else if capable {
            "Orbit OunceDVR · USB"
        } else {
            "OunceDVR · View only"
        }
        .into();
    }
    let mut video = video::Video::default();
    for _ in 0..4 {
        input.submit(input.allocate(262144));
    }
    let initial = Instant::now();
    while !s.done.load(Ordering::Acquire) && !s.data.lock().unwrap().source_changed {
        if initial.elapsed() > Duration::from_secs(7) && s.data.lock().unwrap().frame.is_none() {
            bail!("No initial USB video");
        }
        if let Some(packet) = input.wait_next_complete(Duration::from_millis(150)) {
            packet.status?;
            video.push(&packet.buffer[..packet.actual_len], s)?;
            input.submit(input.allocate(262144));
        }
    }
    Ok(())
}
fn request(s: &Shared, cmd: Value) -> Result<Vec<u8>> {
    let op = cmd["op"].as_str().context("Missing operation")?;
    if matches!(
        op,
        "capture_status"
            | "save_replay"
            | "capture_profile"
            | "save_screenshot"
            | "start_recording"
            | "pause_recording"
            | "resume_recording"
            | "stop_recording"
    ) {
        return studio::request(s, op, &cmd);
    }
    if !matches!(op, "status" | "screen" | "press" | "block") {
        return agent::handle(s, op, &cmd);
    }
    let image = {
        let mut state = s.data.lock().unwrap();
        match cmd["op"].as_str() {
            Some("status") => {
                return Ok(serde_json::to_vec(
                    &json!({"connected":state.connected,"fresh":state.fresh(),"controller_build":state.capable,"armed":state.armed,"permissions":state.access.names(),"version":env!("CARGO_PKG_VERSION")}),
                )?);
            }
            Some("block") => {
                state.disarm();
                state.reset_agents();
                state.studio.revoke(0);
                return Ok(b"All agent permissions blocked".to_vec());
            }
            Some("press") => {
                agent::current(&state, &cmd)?;
                state.access.check(agent::VIEW)?;
                state.press(&cmd)?;
                return Ok(
                    b"USB transfer completed. Verify the effect with a new screenshot.".to_vec(),
                );
            }
            Some("screen") => {
                state.access.check(agent::VIEW)?;
                ensure!(state.fresh(), "No recent picture");
                state.frame.as_ref().unwrap().1.clone()
            }
            _ => bail!("Unknown request"),
        }
    };
    let thumb = image::imageops::thumbnail(&*image, 960, 540);
    let mut out = vec![];
    image::codecs::jpeg::JpegEncoder::new_with_quality(&mut out, 60).encode_image(&thumb)?;
    Ok(out)
}
fn serve(mut peer: UnixStream, s: &Shared) -> Result<()> {
    peer.set_nonblocking(false)?;
    peer.set_read_timeout(Some(Duration::from_millis(500)))?;
    peer.set_write_timeout(Some(Duration::from_secs(1)))?;
    let mut line = String::new();
    BufReader::new((&peer).take(32768)).read_line(&mut line)?;
    ensure!(line.ends_with('\n'), "Invalid command");
    let cmd: Value = serde_json::from_str(&line)?;
    if cmd["op"]
        .as_str()
        .is_some_and(|op| op.starts_with("_desktop_"))
    {
        return desktop::serve(&mut peer, s, &cmd);
    }
    if cmd["op"] == "_orbit_access" {
        let reply = manager::service::change_from_droppy(&peer, s, &cmd)?;
        serde_json::to_writer(peer, &reply)?;
        return Ok(());
    }
    if matches!(
        cmd["op"].as_str(),
        Some("_orbit_droplet" | "_orbit_droplet_stop")
    ) {
        let value = manager::service::droplet(&peer, s, cmd["op"] == "_orbit_droplet_stop")?;
        serde_json::to_writer(peer, &value)?;
        return Ok(());
    }
    if cmd["op"] == "_dashboard" {
        let data = manager::service::dashboard(&s.data.lock().unwrap());
        serde_json::to_writer(peer, &data)?;
        return Ok(());
    }
    let response = manager::dispatch(&peer, s, cmd);
    match response {
        Ok(data) => peer.write_all(&data)?,
        Err(e) => write!(peer, "Error: {e}")?,
    }
    Ok(())
}
fn socket() -> Result<(UnixListener, PathBuf, std::fs::File)> {
    let home = PathBuf::from(std::env::var_os("HOME").context("No home")?);
    let dir = home.join(".orbit-usb");
    if !dir.try_exists()? {
        #[cfg(windows)]
        std::fs::create_dir_all(&dir)?;
        #[cfg(unix)]
        std::fs::DirBuilder::new()
            .recursive(true)
            .mode(0o700)
            .create(&dir)?;
    }
    let meta = dir.symlink_metadata()?;
    #[cfg(windows)]
    ensure!(meta.is_dir()&&crate::platform::ordinary(&meta),"Private Orbit directory required");
    #[cfg(unix)]
    ensure!(
        meta.is_dir() && meta.uid() == home.metadata()?.uid() && meta.mode() & 0o077 == 0,
        "Private socket directory required"
    );
    let lock = std::fs::OpenOptions::new()
        .write(true)
        .create(true)
        .truncate(false)
        .open(dir.join("receiver.lock"))?;
    fs2::FileExt::try_lock_exclusive(&lock)
        .context("Orbit USB is already in use. Waiting for the shared receiver.")?;
    let path = dir.join("agent.sock");
    if path.try_exists()? {
        #[cfg(windows)]
        ensure!(UnixStream::connect(&path).is_err(),"Receiver already active");
        #[cfg(unix)]
        ensure!(
            UnixStream::connect(&path)
                .is_err_and(|e| e.kind() == std::io::ErrorKind::ConnectionRefused),
            "USB agent is already active"
        );
        #[cfg(windows)]
        ensure!(crate::platform::socket_file(&path),"Unexpected socket path");
        #[cfg(unix)]
        use std::os::unix::fs::FileTypeExt;
        #[cfg(unix)]
        ensure!(
            path.symlink_metadata()?.file_type().is_socket(),
            "Unexpected socket path"
        );
        std::fs::remove_file(&path)?;
    }
    let listener = UnixListener::bind(&path)?;
    listener.set_nonblocking(true)?;
    Ok((listener, path, lock))
}
#[derive(Default)]
pub(super) struct PanelState {
    wifi_ip: String,
    desktop: desktop::Client,
    browser: browser::Browser,
    session: Option<Shared>,
    texture: Option<TextureHandle>,
    stamp: Option<Instant>,
    error: String,
}
impl Drop for PanelState {
    fn drop(&mut self) {
        if let Some(s) = &self.session {
            s.stop();
        }
    }
}
impl PanelState {
    pub(crate) fn connected(&self) -> bool {
        self.desktop.connected()
            || self
                .session
                .as_ref()
                .is_some_and(|s| s.data.lock().is_ok_and(|v| v.connected))
    }
    pub(super) fn poll(&mut self, ctx: &egui::Context, mode: u8) {
        if self.session.is_none() {
            self.desktop.poll(ctx, mode);
        }
    }
    #[cfg(test)]
    pub(super) fn set_fixture(&mut self, status: Value, queue: bool) {
        self.desktop.set_fixture(status, queue);
    }
    pub(super) fn eclipse_client(&self) -> &desktop::Client {
        &self.desktop
    }
    pub(super) fn eclipse_send(&mut self, ctx: &egui::Context, cmd: Value) {
        if self.session.is_none() {
            self.desktop.send(ctx, cmd)
        }
    }
    pub(super) fn eclipse_files(&mut self, ui: &mut Ui, rect: Rect) -> bool {
        self.session.is_none() && self.desktop.eclipse_files(ui, rect)
    }
    pub(super) fn shared_files(&mut self, ui: &mut Ui) -> bool {
        self.desktop.files(ui)
    }
    pub(super) fn homebrew_token(&self) -> Option<String> {
        self.desktop.homebrew_token()
    }
    pub(super) fn combo(&self) -> bool {
        self.desktop.combo() || self.desktop.wireless_files()
    }
    pub(super) fn transferring(&self) -> bool {
        self.desktop.transferring() || self.browser.busy()
    }
    pub(super) fn direct(&self) -> bool {
        self.session.is_some()
    }
    fn start(&mut self, background: bool) {
        self.start_source(background, None);
    }
    fn start_source(&mut self, background: bool, wifi: Option<String>) {
        self.error.clear();
        let (listener, path, lock) = match socket().and_then(|pair| {
            agent::prepare()?;
            Ok(pair)
        }) {
            Ok(pair) => pair,
            Err(e) => {
                self.error = e.to_string();
                return;
            }
        };
        let s = Arc::new(Inner {
            _lock: Some(lock),
            ..Default::default()
        });
        {
            let mut st = s.data.lock().unwrap();
            st.background = background;
            if background {
                st.network = network::Link::load();
                st.wifi_host = wifi::preference();
                #[cfg(windows)]
                if crate::TEMPORARY_PAIRING.get().is_some(){
                    st.network.auto=false;
                    st.wifi_host=std::env::args().nth(4).and_then(|s|wifi::parse_host(&s).ok().flatten());
                }
            }
        }
        self.session = Some(s.clone());
        let worker = s.clone();
        thread::spawn(move || {
            while !worker.done.load(Ordering::Acquire) {
                match listener.accept() {
                    Ok((peer, _)) => {
                        if agent::ACTIVE.fetch_add(1, Ordering::AcqRel) < 12 {
                            let w = worker.clone();
                            thread::spawn(move || {
                                let _ = serve(peer, &w);
                                agent::ACTIVE.fetch_sub(1, Ordering::AcqRel);
                            });
                        } else {
                            agent::ACTIVE.fetch_sub(1, Ordering::AcqRel);
                        }
                    }
                    Err(_) => thread::sleep(Duration::from_millis(25)),
                }
            }
            let _ = std::fs::remove_file(path);
        });
        thread::spawn(move || {
            if background {
                while !s.done.load(Ordering::Acquire) {
                    let (ip, auto, probe, fallback, failed) = {
                        let mut st = s.data.lock().unwrap();
                        st.source_changed = false;
                        let probe = std::mem::take(&mut st.network.probe_requested);
                        if probe {
                            st.status = "Waiting for Orbit USB-C…".into();
                        }
                        (
                            st.wifi_host,
                            st.network.auto,
                            probe,
                            st.network.manual_fallback.take(),
                            st.network.usb_failed,
                        )
                    };
                    let wired = if probe {
                        network::await_combo(&s)
                    } else {
                        auto && !failed && network::usb_present()
                    };
                    let ip = {
                        let mut st = s.data.lock().unwrap();
                        if st.source_changed {
                            continue;
                        }
                        if probe && !wired {
                            st.network.usb_failed = true;
                            if !auto {
                                if let Some(addr) = fallback {
                                    let _ = wifi::select(&mut st, Some(addr));
                                    st.source_changed = false;
                                }
                            }
                            st.status = "USB-C unavailable. Returning to paired Wi-Fi.".into();
                        }
                        st.wifi_host = if wired {
                            None
                        } else if probe {
                            fallback.or(ip)
                        } else if auto {
                            st.network.host.or(ip)
                        } else {
                            ip
                        };
                        st.wifi_host
                    };
                    let result = if let Some(ip) = ip {
                        wifi::connect(&s, &ip.to_string())
                    } else {
                        capture(&s)
                    };
                    if s.done.load(Ordering::Acquire) {
                        break;
                    }
                    let streamed = s.data.lock().unwrap().frame.is_some();
                    s.disconnect();
                    {
                        let mut st = s.data.lock().unwrap();
                        if st.source_changed {
                            continue;
                        }
                        if wired && !streamed {
                            st.network.usb_failed = true;
                            if let Some(addr) = fallback.or(st.network.host) {
                                if !auto {
                                    let _ = wifi::select(&mut st, Some(addr));
                                }
                                st.wifi_host = Some(addr);
                            }
                        } else if wired {
                            st.network.cable = Default::default();
                            st.network.usb_failed = false;
                        }
                    }
                    if let Err(e) = result {
                        s.data.lock().unwrap().status = e.to_string();
                    }
                    if auto
                        && (ip.is_some() || !network::usb_present())
                        && !s.done.load(Ordering::Acquire)
                        && let Ok(addr) = network::discover()
                        && let Ok(found) = addr.parse()
                    {
                        let mut st = s.data.lock().unwrap();
                        if !st.source_changed && st.network.auto {
                            st.network.host = Some(found);
                            st.wifi_host = Some(found);
                            let _ = st.network.save();
                        }
                    }
                    for _ in 0..20 {
                        if s.done.load(Ordering::Acquire) || s.data.lock().unwrap().source_changed {
                            break;
                        }
                        thread::sleep(Duration::from_millis(100));
                    }
                }
                return;
            }
            let result = match wifi {
                Some(ip) => wifi::connect(&s, &ip),
                None => capture(&s),
            };
            s.stop();
            if let Err(e) = result {
                s.data.lock().unwrap().status = e.to_string();
            }
        });
    }
    pub(super) fn show(&mut self, ui: &mut Ui) {
        if self.session.is_none() {
            if self.desktop.show(ui) {
                return;
            }
            crate::orbit_mcp::setup(ui);
            ui.heading("Capture Studio");
            ui.group(|ui| {
                ui.strong("Wi-Fi preview");
                ui.label("Live video only · Requires the paired Wi-Fi plugin on the same network.");
                ui.horizontal_wrapped(|ui| {
                    ui.add(
                        egui::TextEdit::singleline(&mut self.wifi_ip)
                            .hint_text("Switch 2 IPv4 address")
                            .desired_width(170.0),
                    );
                    if ui.button("View over Wi-Fi").clicked() {
                        self.start_source(false, Some(self.wifi_ip.trim().to_owned()));
                    }
                });
            });
            note(
                ui,
                "Record gameplay with stereo audio, take screenshots and control your console over one USB-C cable. Use the bottom port with a compatible Orbit Combo service.",
            );
            note(
                ui,
                "Orbit Combo 2 supports microSD browsing while streaming. With Combo 1, open Orbit SD Live on the console for card-wide access.",
            );
            if ui
                .button("Connect over USB")
                .on_hover_text(
                    "Share one receiver with Capture Studio, file transfers and approved agents.",
                )
                .clicked()
            {
                self.error = match launch(true) {
                    Ok(()) => "Starting the shared receiver…".into(),
                    Err(e) => e.to_string(),
                };
            }
            if ui
                .button("Use this window only")
                .on_hover_text("Use a temporary connection. Leaving this panel ends it.")
                .clicked()
            {
                self.start(false);
            }
            ui.label(&self.error);
            return;
        }
        let session = self.session.as_ref().unwrap().clone();
        let mut s = session.data.lock().unwrap();
        let ended = session.done.load(Ordering::Acquire);
        s.sweep();
        s.keep_pad();
        ui.horizontal_wrapped(|ui| {
            ui.label(&s.status);
            if s.access.mask != 0 && ui.button("Revoke access").clicked() {
                s.disarm();
                s.reset_agents();
                s.studio.revoke(0);
            }
            if ui
                .add_enabled(
                    !self.browser.busy(),
                    egui::Button::new(if ended { "Back" } else { "Disconnect" }),
                )
                .clicked()
            {
                self.session = None;
            }
            if s.capable && (s.armed || s.fresh()) && s.access.mask & agent::VIEW != 0 {
                if s.armed {
                    if ui
                        .button(RichText::new("Block USB input").color(CORAL))
                        .clicked()
                    {
                        s.block_manual_input();
                    }
                } else if ui.button("Allow USB input").clicked() {
                    s.allow_manual_input();
                }
            }
        });

        if self.session.is_none() {
            drop(s);
            session.stop();
            self.browser = Default::default();
            self.texture = None;
            self.stamp = None;
            return;
        }
        if !ended && self.session.is_some() {
            let combo = s.combo;
            let legacy = s.auth.is_none();
            drop(s);
            if let Some(id) = combo {
                ui.horizontal_wrapped(|ui| {
                    self.browser.buttons(ui, id);
                });
                self.browser.show(ui, id, legacy);
            }
            session.data.lock().unwrap().browser_busy = self.browser.busy();
            crate::orbit_mcp::setup(ui);
            s = session.data.lock().unwrap();
            studio::controls(ui, &mut s, &mut self.error);
            ui.collapsing("Agent access · session limits", |ui| {
                agent::controls(ui, &mut s)
            });
            manager::ui(ui, &mut s);
            if s.armed
                && ui.button("Reconnect controller · L + R").clicked()
                && let Err(e) = s.press(&json!({"buttons":["L","R"],"hold_ms":450}))
            {
                self.error = e.to_string();
            }
        }
        theater(ui, &mut s.studio.expanded, self.texture.as_ref());
        if s.fresh()
            && let Some((time, img)) = &s.frame
        {
            if self.stamp != Some(*time) {
                let image = ColorImage::from_rgb(
                    [img.width() as usize, img.height() as usize],
                    img.as_raw(),
                );
                if let Some(t) = &mut self.texture {
                    t.set(image, TextureOptions::LINEAR)
                } else {
                    self.texture = Some(ui.ctx().load_texture(
                        "USB-C",
                        image,
                        TextureOptions::LINEAR,
                    ));
                }
                self.stamp = Some(*time);
            }
            if let Some(tex) = &self.texture {
                ui.add(
                    egui::Image::new(tex)
                        .max_width(ui.available_width())
                        .max_height((ui.ctx().content_rect().height() - 380.).max(160.))
                        .corner_radius(14),
                );
            }
            if s.armed && s.fresh() {
                ui.horizontal_wrapped(|ui| {
                    for key in [
                        "LEFT", "UP", "DOWN", "RIGHT", "A", "B", "X", "Y", "L", "R", "PLUS",
                        "MINUS", "HOME",
                    ] {
                        if ui.button(key).clicked()
                            && let Err(e) = s.press(&json!({"buttons":[key]}))
                        {
                            self.error = e.to_string();
                        }
                    }
                });
            }
        } else if !ended {
            ui.spinner();
            ui.label("Waiting for live video…");
        }
        if ended && s.studio.expanded {
            s.studio.expanded = false;
            ui.ctx()
                .send_viewport_cmd(egui::ViewportCommand::Fullscreen(false));
        }
        drop(s);
        note(
            ui,
            "Permissions reset on disconnect. Only enable access for trusted clients.",
        );
        if !self.error.is_empty() {
            ui.colored_label(CORAL, &self.error);
        }
        if !ended {
            ui.ctx().request_repaint_after(Duration::from_millis(50));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn nonblocking_listener_delivers_complete_frame() {
        let folder = tempfile::tempdir().unwrap();
        let path = folder.path().join("sock");
        let l = UnixListener::bind(&path).unwrap();
        let mut b = UnixStream::connect(path).unwrap();
        let (a, _) = l.accept().unwrap();
        a.set_nonblocking(true).unwrap();
        let s = Arc::new(Inner::default());
        s.data.lock().unwrap().connected = true;
        s.publish(image::RgbImage::from_fn(960, 540, |x, y| {
            image::Rgb([(x * y) as u8, x as u8, y as u8])
        }));
        s.data.lock().unwrap().access.mask = agent::VIEW;
        manager::fixture(&mut s.data.lock().unwrap());
        let handler = thread::spawn(move || serve(a, &s));
        b.write_all(b"{\"op\":\"screen\",\"instance\":\"fixture\",\"client\":\"test\"}\n")
            .unwrap();
        thread::sleep(Duration::from_millis(300));
        let mut buf = Vec::new();
        b.read_to_end(&mut buf).unwrap();
        handler.join().unwrap().unwrap();
        assert!(buf.len() > 8192 && buf.ends_with(&[0xff, 0xd9]));
        assert_eq!(image::load_from_memory(&buf).unwrap().height(), 540);
    }
    #[test]
    fn timed_usb_only() {
        let p = report(&json!({"buttons":["HOME","A","UP"],"hold_ms":80,"lx":-1,"ry":1})).unwrap();
        assert_eq!(&p[..4], b"ORP1");
        assert_eq!(
            u32::from_le_bytes(p[4..8].try_into().unwrap()),
            (1 << 18) | (1 << 13) | 1
        );
        assert_eq!(&p[8..10], &(-32767i16).to_le_bytes());
        assert_eq!(p[16], 80);
        for bad in [
            json!({"buttons":[""]}),
            json!({"buttons":["PWR"]}),
            json!({"lx":1.1}),
            json!({"ry":1,"hold_ms":1001}),
            json!({}),
        ] {
            assert!(report(&bad).is_err());
        }
    }
    #[test]
    fn input_consent_survives_short_gap_only() {
        let session = Inner::default();
        let image = || image::RgbImage::new(1, 1);
        let gap = |secs| {
            Some((
                Instant::now() - Duration::from_secs(secs),
                Arc::new(image()),
            ))
        };
        {
            let mut s = session.data.lock().unwrap();
            s.connected = true;
            s.capable = true;
            s.armed = true;
            s.frame = gap(3);
            s.keep_pad();
            assert!(s.armed && !s.fresh());
            assert!(
                s.press(&json!({"buttons":["A"]}))
                    .unwrap_err()
                    .to_string()
                    .contains("stale")
            );
        }
        session.publish(image());
        {
            let mut s = session.data.lock().unwrap();
            assert!(s.armed && s.fresh());
            s.frame = gap(16);
        }
        session.publish(image());
        {
            let mut s = session.data.lock().unwrap();
            assert!(!s.armed);
            s.armed = true;
            s.frame = gap(16);
            s.keep_pad();
            assert!(!s.armed);
            s.armed = true;
            s.frame = gap(3);
            s.disarm();
        }
        session.publish(image());
        assert!(!session.data.lock().unwrap().armed);
        session.data.lock().unwrap().armed = true;
        session.disconnect();
        assert!(!session.data.lock().unwrap().armed);
    }
    #[test]
    fn no_stale_or_unarmed_input() {
        let mut s = State {
            connected: true,
            capable: true,
            ..Default::default()
        };
        let c = json!({"buttons":["A"]});
        assert!(s.press(&c).is_err());
        s.armed = true;
        s.frame = Some((
            Instant::now() - Duration::from_secs(5),
            Arc::new(image::RgbImage::new(1, 1)),
        ));
        assert!(!s.fresh());
        assert!(s.press(&c).is_err());
        s.disarm();
        assert!(!s.armed);
    }
    #[test]
    fn tile_and_socket_roundtrip() {
        let s = Arc::new(Inner::default());
        s.data.lock().unwrap().connected = true;
        let mut jpg = Vec::new();
        image::codecs::jpeg::JpegEncoder::new(&mut jpg)
            .encode_image(&image::RgbImage::from_pixel(
                16,
                16,
                image::Rgb([20, 60, 180]),
            ))
            .unwrap();
        let sof = jpg.windows(2).position(|p| p == [255, 192]).unwrap() + 5;
        let sos = jpg.windows(2).position(|p| p == [255, 218]).unwrap();
        let mut payload = vec![1, 0];
        payload.extend_from_slice(&(sos as u16).to_le_bytes());
        payload.extend_from_slice(&(sof as u16).to_le_bytes());
        payload.extend_from_slice(&[0, 0]);
        payload.extend_from_slice(&jpg[..sos]);
        payload.extend_from_slice(&[0, 0, 0, 0, 16, 0, 16, 0]);
        payload.extend_from_slice(&((jpg.len() - sos) as u32).to_le_bytes());
        payload.extend_from_slice(&jpg[sos..]);
        let mut data = b"S2ST\x04\0\x01\0".to_vec();
        data.extend_from_slice(&(payload.len() as u32).to_le_bytes());
        data.extend_from_slice(&[16, 0, 16, 0]);
        data.extend(payload);
        let mut v = video::Video::default();
        for c in data.chunks(13) {
            v.push(c, &s).unwrap();
        }
        let folder = tempfile::tempdir().unwrap();
        let path = folder.path().join("sock");
        let l = UnixListener::bind(&path).unwrap();
        let mut b = UnixStream::connect(path).unwrap();
        let (a, _) = l.accept().unwrap();
        let shared = s.clone();
        s.data.lock().unwrap().access.mask = agent::VIEW;
        manager::fixture(&mut s.data.lock().unwrap());
        let handler = thread::spawn(move || serve(a, &shared));
        b.write_all(b"{\"op\":\"screen\",\"instance\":\"fixture\",\"client\":\"test\"}\n")
            .unwrap();
        let mut img = vec![];
        b.read_to_end(&mut img).unwrap();
        handler.join().unwrap().unwrap();
        let screen = image::load_from_memory(&img).unwrap();
        assert_eq!(screen.width(), 960);
        assert!(request(&s, json!({"op":"press","buttons":["A"]})).is_err());
        data[8..12].copy_from_slice(&u32::MAX.to_le_bytes());
        assert!(v.push(&data, &s).is_err());
    }
}

fn theater(ui: &mut Ui, expanded: &mut bool, texture: Option<&TextureHandle>) {
    if *expanded {
        let mut close = ui.input(|i| i.key_pressed(egui::Key::Escape));
        egui::Area::new("orbit-theater".into())
            .order(egui::Order::Foreground)
            .fixed_pos(egui::Pos2::ZERO)
            .show(ui.ctx(), |ui| {
                let rect = ui.ctx().content_rect();
                ui.painter().rect_filled(rect, 0., egui::Color32::BLACK);
                if let Some(tex) = texture {
                    let size = tex.size_vec2();
                    let scale = (rect.width() / size.x).min(rect.height() / size.y);
                    ui.put(
                        egui::Rect::from_center_size(rect.center(), size * scale),
                        egui::Image::new(tex).fit_to_exact_size(size * scale),
                    );
                }
                close |= ui
                    .put(
                        egui::Rect::from_min_size(egui::pos2(16., 16.), egui::vec2(152., 34.)),
                        egui::Button::new("Exit full screen"),
                    )
                    .clicked();
            });
        if close {
            *expanded = false;
            ui.ctx()
                .send_viewport_cmd(egui::ViewportCommand::Fullscreen(false));
        }
    }
}
pub(crate) use browser::finder_task;

#[cfg(target_os = "macos")]
fn desktop_snapshot() -> Result<Value> {
    Ok(serde_json::from_slice(&desktop::call(
        "",
        "_desktop_status",
        json!({}),
    )?)?)
}

#[cfg(target_os = "macos")]
pub(crate) fn paired_card() -> Result<crate::library::Drive> {
    let s = desktop_snapshot()?;
    let token = s["token"]
        .as_str()
        .filter(|s| !s.is_empty())
        .context("No desktop attachment")?;
    ensure!(
        s["connected"] == true
            && (s["wifi_full"] == true || (s["combo"] == true && s["legacy"] == false)),
        "Connect a paired full-card service"
    );
    Ok(crate::library::Drive {
        source: crate::library::Source::Orbit(token.into()),
        id: 0,
        title: "microSD".into(),
        capacity: 0,
        free: 0,
        writable: true,
    })
}

#[cfg(target_os = "macos")]
pub(crate) fn select_desktop_source(wireless: bool, automatic: bool) -> Result<()> {
    let status = desktop_snapshot()?;
    ensure!(
        status["connected"] == true && status["fresh"] == true && status["transfer"].is_null(),
        "Wait for a connected idle session"
    );
    let token = status["token"].as_str().context("No desktop attachment")?;
    if automatic {
        desktop::call(token, "_desktop_stream", json!({"auto":true}))?;
        return Ok(());
    }
    let address = if wireless {
        network::discover()?
    } else {
        String::new()
    };
    desktop::call(token, "_desktop_source", json!({"address":address}))?;
    Ok(())
}

#[cfg(windows)]
pub(crate) fn desktop_check()->Result<()>{
 let status:Value=serde_json::from_slice(&desktop::call("","_desktop_status",json!({}))?)?;
 println!("Connected {} fresh {} service {} audio {}",status["connected"],status["fresh"],status["revision"],status["studio"]["game_audio"]["receiving"]);
 ensure!(status["connected"]==true,"Waiting for console");
 let token=status["token"].as_str().context("No attachment")?;
 let rows:Vec<drive::Entry>=serde_json::from_slice(&desktop::call(token,"_desktop_files",json!({"action":"list","path":"/","exchange":false}))?)?;
 println!("microSD root read OK ({} entries)",rows.len());
 let mut preview=desktop::open(token,"_desktop_preview",json!({}))?;
 let mut hello=[0;5];preview.read_exact(&mut hello)?;ensure!(&hello==b"READY","No desktop preview");
 preview.write_all(&[1])?;
 let mut dimensions=[0;8];preview.read_exact(&mut dimensions)?;
 let w=u32::from_le_bytes(dimensions[..4].try_into()?);
 let h=u32::from_le_bytes(dimensions[4..].try_into()?);
 ensure!((1..=1920).contains(&w)&&(1..=1080).contains(&h),"No live frame");
 let n=u64::from(w)*u64::from(h)*3;
 ensure!(std::io::copy(&mut preview.take(n),&mut std::io::sink())?==n,"Truncated live frame");
 println!("Desktop frame received {w} x {h}");Ok(())
}
#[cfg(windows)]
pub(crate) use studio::verify_media;
