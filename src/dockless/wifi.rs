use super::*;
use aws_lc_rs::hmac;
use chacha20poly1305::{
    KeyInit, XChaCha20Poly1305,
    aead::{Aead, Payload},
};
use std::{
    io::{Read, Write},
    net::{Ipv4Addr, SocketAddr, TcpStream},
};

pub(super) fn connect(s: &Shared, host: &str) -> Result<()> {
    let ip: Ipv4Addr = host
        .parse()
        .context("Enter the Switch’s Wi-Fi IPv4 address")?;
    ensure!(ip.is_private(), "Use a private LAN address");
    let key = drive::key()?;
    ensure!(key != [0; 32], "Invalid pairing key");
    let timeout = Duration::from_secs(3);
    let mut stream = TcpStream::connect_timeout(&SocketAddr::from((ip, 9091)), timeout)?;
    stream.set_read_timeout(Some(timeout))?;
    stream.set_write_timeout(Some(timeout))?;
    stream.set_nodelay(true)?;
    let tx = stream.try_clone()?;
    tx.set_write_timeout(Some(Duration::from_millis(85)))?;
    receive(s, &mut stream, key, Some(tx))
}

fn receive(
    s: &Shared,
    stream: &mut (impl Read + Write),
    key: [u8; 32],
    mut tx: Option<TcpStream>,
) -> Result<()> {
    let mut msg = [0u8; 69];
    stream.read_exact(&mut msg[..37])?;
    let v6 = &msg[..5] == b"OWF6C";
    let v5 = v6 || &msg[..5] == b"OWF5C";
    let v4 = v5 || &msg[..5] == b"OWF4C";
    let v3 = v4 || &msg[..5] == b"OWF3C";
    let duplex = v3 || &msg[..5] == b"OWF2C";
    ensure!(
        duplex || &msg[..5] == b"OWF1C",
        "Expected a paired Orbit Wi-Fi service"
    );
    getrandom::fill(&mut msg[37..]).map_err(|_| anyhow::anyhow!("Missing random source"))?;
    let k = hmac::Key::new(hmac::HMAC_SHA256, &key);
    stream.write_all(&msg[37..])?;
    stream.write_all(hmac::sign(&k, &msg).as_ref())?;
    msg[4] = b'V';
    let session = hmac::sign(&k, &msg);
    let cipher = XChaCha20Poly1305::new_from_slice(session.as_ref()).unwrap();
    msg[4] = b'I';
    let input_session = hmac::sign(&k, &msg);
    msg[4] = b'F';
    let file_key: [u8; 32] = hmac::sign(&k, &msg).as_ref().try_into().unwrap();
    let mut video = video::Video::default();
    let mut buf = vec![0; 65536 + 16];
    for seq in 0..u64::MAX {
        if s.done.load(Ordering::Acquire) || s.data.lock().unwrap().source_changed {
            break;
        }
        let mut size = [0; 4];
        stream.read_exact(&mut size)?;
        let n = u32::from_le_bytes(size) as usize;
        ensure!((1..=65536).contains(&n), "Invalid Wi-Fi record");
        stream.read_exact(&mut buf[..n + 16])?;
        let mut nonce = [0; 24];
        nonce[..8].copy_from_slice(&seq.to_le_bytes());
        let data = cipher
            .decrypt(
                (&nonce).into(),
                Payload {
                    msg: &buf[..n + 16],
                    aad: &size,
                },
            )
            .map_err(|_| anyhow::anyhow!("Wi-Fi authentication failed"))?;
        if seq == 0 {
            let mut st = s.data.lock().unwrap();
            if s.done.load(Ordering::Acquire) || st.source_changed {
                break;
            }
            st.desktop_token = format!(
                "{:016x}",
                getrandom::u64().map_err(|_| anyhow::anyhow!("No session ID"))?
            );
            st.connected = true;
            st.service_revision = if v6 {
                6
            } else if v5 {
                5
            } else if v4 {
                4
            } else if v3 {
                3
            } else if duplex {
                2
            } else {
                1
            };
            st.capable = false;
            st.auth = None;
            if duplex && let Some(sock) = tx.take() {
                st.wifi_input = Some(Input {
                    sock,
                    key: XChaCha20Poly1305::new_from_slice(input_session.as_ref()).unwrap(),
                    counter: 0,
                });
            }
            st.native_touch = st.wifi_input.is_some();
            st.network.v3 = v3 && st.native_touch;
            st.network.effective = st.network.preset;
            if st.network.v3
                && let Some(n) = st.network.preset
            {
                st.send_preset(n)?;
            }
            st.combo = None;
            if v4 {
                st.wifi_files = st.wifi_host.map(|ip| (ip, file_key));
                st.wifi_full = v5 && st.wifi_files.is_some();
            }
            st.capable = st.wifi_full && st.wifi_input.is_some();
            // Opaque local pairing tag. Never include it in reports or MCP replies.
            if st.wifi_full {
                use sha2::{Digest, Sha256};
                st.paired_peer = Some(format!(
                    "{:x}",
                    Sha256::digest([b"Orbit pending transfers".as_slice(), &key].concat())
                ));
            }
            st.begin_input_connection();
            manager::service::restore(&mut st);
            st.status = if duplex {
                "Orbit Wi-Fi · Audio and local input"
            } else {
                "Orbit Wi-Fi · View only"
            }
            .into();
        }
        let check = {
            let mut st = s.data.lock().unwrap();
            let due = st
                .network
                .last_check
                .is_none_or(|t| t.elapsed() >= Duration::from_millis(1200));
            if due {
                st.network.last_check = Some(Instant::now());
                st.network.signal = network::signal();
                st.network.audio_drops = AUDIO_LOSS.load(Ordering::Relaxed);
                st.network.rtt = st
                    .wifi_input
                    .as_ref()
                    .and_then(|t| network::roundtrip(&t.sock));
            }
            if due {
                let busy = st.browser_busy || st.manager.files;
                if let Some(next) = st.network.sample(busy)
                    && st.network.v3
                    && !st.studio.active()
                {
                    st.send_preset(next)?;
                    st.network.effective = Some(next);
                }
            }
            if due {
                st.keep_pad();
            }
            due && st.network.v3
        };
        if check {
            let cable = network::cable();
            let mut st = s.data.lock().unwrap();
            st.network.standby = matches!(
                cable,
                network::CableState::Standby | network::CableState::Combo
            );
            let idle = st.network.auto && available(&st).is_ok() && st.fresh();
            if st.network.cable.observe(cable, idle) {
                st.network.probe_requested = true;
                st.network.manual_fallback = st.wifi_host;
                st.source_changed = true;
                return Ok(());
            }
        }
        video.push(&data, s)?;
    }
    Ok(())
}

#[cfg(all(test, target_os = "macos"))]
#[test]
#[ignore = "Run via test.sh to compile the C sender"]
fn paired_video() {
    use std::{os::fd::OwnedFd, os::unix::net::UnixStream, process::Command};
    for mode in ["good", "tampered", "wrong"] {
        let (host, peer) = UnixStream::pair().unwrap();
        host.set_read_timeout(Some(Duration::from_secs(3))).unwrap();
        let mut cmd = Command::new("target/fixture");
        if mode == "tampered" {
            cmd.arg("tamper");
        }
        let mut child = cmd.stdin(OwnedFd::from(peer)).spawn().unwrap();
        drop(cmd);
        let mut jpg = Vec::new();
        image::codecs::jpeg::JpegEncoder::new(&mut jpg)
            .encode_image(&image::RgbImage::new(32, 16))
            .unwrap();
        let mut packet = b"S2ST\x01\0\x01\0".to_vec();
        packet.extend((jpg.len() as u32).to_le_bytes());
        packet.extend([16, 0, 32, 0]);
        packet.extend(jpg);
        struct Pipe(UnixStream, Vec<u8>, Vec<u8>, Vec<u8>, bool);
        impl Read for Pipe {
            fn read(&mut self, b: &mut [u8]) -> std::io::Result<usize> {
                let n = self.0.read(b)?;
                if self.3.len() < 37 {
                    self.3.extend(&b[..n]);
                }
                Ok(n)
            }
        }
        impl Write for Pipe {
            fn write(&mut self, b: &[u8]) -> std::io::Result<usize> {
                self.1.extend(b);
                if self.1.len() >= 64 {
                    self.0.write_all(&self.1)?;
                    self.0.write_all(&(self.2.len() as u32).to_le_bytes())?;
                    self.0.write_all(&self.2)?;
                    if self.4 {
                        self.3.extend(&self.1[..32]);
                        self.3[4] = b'I';
                        let k = hmac::Key::new(hmac::HMAC_SHA256, &[7; 32]);
                        let key =
                            XChaCha20Poly1305::new_from_slice(hmac::sign(&k, &self.3).as_ref())
                                .unwrap();
                        let pad = report(&json!({"buttons":["A"],"hold_ms":100})).unwrap();
                        let tap = manager::touch_packet(&json!([[0, 640, 360]])).unwrap();
                        let up = manager::touch_packet(&json!([])).unwrap();
                        for (i, packet) in [pad, tap, up].iter().enumerate() {
                            self.0
                                .write_all(&seal_input(&key, i as u64, packet).unwrap())?;
                        }
                    }
                }
                Ok(b.len())
            }
            fn flush(&mut self) -> std::io::Result<()> {
                Ok(())
            }
        }
        let s = Arc::new(Inner::default());
        let mut pipe = Pipe(host, Vec::new(), packet, Vec::new(), mode == "good");
        let err = receive(
            &s,
            &mut pipe,
            [if mode == "wrong" { 8 } else { 7 }; 32],
            None,
        )
        .unwrap_err();

        let code = child.wait().unwrap().code().unwrap();
        let st = s.data.lock().unwrap();
        assert_eq!(code, if mode == "wrong" { 2 } else { 0 });
        assert_eq!(st.connected, mode == "good");
        assert!(!st.capable && st.out.is_none() && st.combo.is_none());
        if mode == "good" {
            assert_eq!(st.frame.as_ref().unwrap().1.dimensions(), (32, 16));
            assert_eq!(
                studio::desktop_status(&st)["game_audio"]["sample_frames"],
                2
            );
        } else {
            assert!(st.frame.is_none());
        }
        if mode == "tampered" {
            assert!(err.to_string().contains("authentication"));
        }
    }
}

// The verified desktop selects the transport. Only a private address is
// remembered. USB pairing, consent and the credential store are independent.
pub(super) fn parse_host(address: &str) -> Result<Option<Ipv4Addr>> {
    if address.is_empty() {
        return Ok(None);
    }
    let ip = address
        .parse::<Ipv4Addr>()
        .context("Enter your Switch 2’s Wi-Fi IPv4 address")?;
    ensure!(ip.is_private(), "Use a private LAN address");
    Ok(Some(ip))
}
pub(super) fn preference() -> Option<Ipv4Addr> {
    let path = manager::service::root().join("video-source");
    let text = std::fs::read_to_string(path).ok()?;
    parse_host(text.trim()).ok().flatten()
}
fn available(st: &State) -> Result<()> {
    ensure!(!st.source_changed, "Switching video sources…");
    ensure!(
        !st.manager.locked()
            && !st.browser_busy
            && !st.manager.has_operator()
            && !st.studio.active()
            && !st.studio.changing_profile(),
        "End control, recording or file transfers before changing source"
    );
    Ok(())
}
pub(super) fn select(st: &mut State, ip: Option<Ipv4Addr>) -> Result<()> {
    available(st)?;
    if ip.is_some() {
        ensure!(drive::key()? != [0; 32], "Pair Orbit over USB first");
    }
    let previous = st
        .wifi_host
        .filter(|_| ip.is_none() && st.connected && st.fresh());
    let path = manager::service::root().join("video-source");
    let mut tmp = tempfile::NamedTempFile::new_in(path.parent().unwrap())?;
    if let Some(ip) = ip {
        writeln!(tmp, "{ip}")?;
    }
    tmp.persist(path)?;
    if ip.is_some() {
        st.network.host = ip;
    }
    st.network.auto = false;
    st.network.save()?;
    st.network.cable = Default::default();
    st.network.usb_failed = false;
    st.network.manual_fallback = previous;
    st.network.probe_requested = previous.is_some();
    st.wifi_host = ip;
    st.source_changed = true;
    st.status = "Switching video sources…".into();
    Ok(())
}
#[test]
fn sources_require_private_network_and_idle_receiver() {
    assert_eq!(parse_host("").unwrap(), None);
    assert!(parse_host("192.168.1.14").unwrap().is_some());
    for host in [
        "127.0.0.1",
        "::1",
        "8.8.8.8",
        "10.0.0.1:9091",
        "255.255.255.255",
    ] {
        assert!(parse_host(host).is_err());
    }
    let mut st = State::default();
    assert!(available(&st).is_ok());
    st.browser_busy = true;
    assert!(available(&st).is_err());
    st.browser_busy = false;
    st.source_changed = true;
    assert!(available(&st).is_err());
}

// Input is attached only to an authenticated OWF2 or newer stream. OWF5 also
// carries authorized controller reports through the existing exclusive lease.
pub(super) struct Input {
    sock: TcpStream,
    key: XChaCha20Poly1305,
    counter: u64,
}
fn seal_input(key: &XChaCha20Poly1305, sequence: u64, report: &[u8; 20]) -> Result<Vec<u8>> {
    ensure!(
        matches!(&report[..4], b"ORP1" | b"ORT1" | b"ORQ3"),
        "Unsupported controller report"
    );
    let mut nonce = [0u8; 24];
    nonce[..8].copy_from_slice(&sequence.to_le_bytes());
    key.encrypt((&nonce).into(), report.as_slice())
        .map_err(|_| anyhow::anyhow!("Failed to encode input"))
}
impl Input {
    pub(super) fn send(&mut self, report: &[u8; 20]) -> Result<()> {
        let data = seal_input(&self.key, self.counter, report)?;
        self.counter = self.counter.checked_add(1).context("Reconnect Wi-Fi")?;
        if let Err(e) = self.sock.write_all(&data) {
            let _ = self.sock.shutdown(std::net::Shutdown::Both);
            return Err(e.into());
        }
        Ok(())
    }
}
#[derive(Default)]
pub(super) struct Monitor {
    buffering: u32,
    #[cfg(any(windows,target_os = "linux"))]
    linux: Option<std::sync::mpsc::SyncSender<Vec<u8>>>,
    running: bool,
    #[cfg(any(windows,target_os = "linux"))]
    retry: Option<Instant>,
}
#[cfg(target_os = "macos")]
unsafe extern "C" {
    fn orbit_listen_pcm(p: *const u8, n: usize) -> i32;
    fn orbit_listen_stop();
    fn orbit_listen_buffer(ms: u32);
}
impl Monitor {
    pub(super) fn play(&mut self, listen: bool, pcm: &[u8], buffer: u32, delay: u32) {
        let desired = buffer.clamp(40, 220) + delay.min(250);
        if desired != self.buffering {
            self.stop();
            self.buffering = desired;
        }
        #[cfg(any(windows,target_os = "linux"))]
        if !cfg!(test) {
            if !listen {
                self.stop();
                return;
            }
            if self.linux.is_none()
                && self
                    .retry
                    .is_none_or(|t| t.elapsed() > Duration::from_secs(3))
            {
                let (tx, rx) = std::sync::mpsc::sync_channel::<Vec<u8>>(32);
                self.linux = Some(tx);
                thread::spawn(move || {
                    use std::process::{Command, Stdio};
                    #[cfg(windows)]
                    let mut player=Command::new("ffplay.exe");
                    #[cfg(windows)]
                    player.args(["-nodisp","-autoexit","-loglevel","error","-f","s16le","-ar","48000","-ch_layout","stereo","-i","pipe:0"]);
                    #[cfg(unix)]
                    let mut player=Command::new("aplay");
                    #[cfg(unix)]
                    player
                        .args([
                            "-q",
                            "-t",
                            "raw",
                            "-f",
                            "S16_LE",
                            "-r",
                            "48000",
                            "-c",
                            "2",
                            "--buffer-time",
                            &(desired * 1000).to_string(),
                        ]);
                    if let Ok(mut p)=player.stdin(Stdio::piped())
                        .spawn()
                    {
                        if let Some(mut writer) = p.stdin.take() {
                            while let Ok(chunk) = rx.recv() {
                                if writer.write_all(&chunk).is_err() {
                                    break;
                                }
                            }
                        }
                        let _ = p.kill();
                        let _ = p.wait();
                    }
                });
            }
            if let Some(tx) = &self.linux
                && matches!(
                    tx.try_send(pcm.to_vec()),
                    Err(std::sync::mpsc::TrySendError::Disconnected(_))
                )
            {
                self.linux = None;
                self.retry = Some(Instant::now());
            }
        }
        #[cfg(target_os = "macos")]
        if !cfg!(test) {
            if !listen {
                self.stop();
                return;
            }
            self.running = true;
            if audio_worker()
                .try_send((Instant::now(), desired, pcm.to_vec()))
                .is_err()
            {
                AUDIO_LOSS.fetch_add(1, Ordering::Relaxed);
            }
        }
        let _ = (listen, pcm);
    }
    fn stop(&mut self) {
        #[cfg(target_os = "macos")]
        if self.running {
            let _ = audio_worker().try_send((Instant::now(), 0, Vec::new()));
        }
        #[cfg(any(windows,target_os = "linux"))]
        {
            self.linux = None;
        }
        self.running = false;
    }
}
impl Drop for Monitor {
    fn drop(&mut self) {
        self.stop();
    }
}

#[test]
fn paired_controller_desktop_lease() {
    use std::net::TcpListener;
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let sock = TcpStream::connect(listener.local_addr().unwrap()).unwrap();
    let (mut reader, _) = listener.accept().unwrap();
    reader
        .set_read_timeout(Some(Duration::from_secs(1)))
        .unwrap();
    let key = XChaCha20Poly1305::new_from_slice(&[42u8; 32]).unwrap();
    let s = Shared::default();
    let mut st = s.data.lock().unwrap();
    st.wifi_input = Some(Input {
        sock,
        key: key.clone(),
        counter: 0,
    });
    st.wifi_host = Some("192.168.1.99".parse().unwrap());
    st.background = true;
    st.connected = true;
    st.desktop_token = "test-session".into();
    st.frame = Some((Instant::now(), Arc::new(image::RgbImage::new(32, 16))));
    st.native_touch = true;
    assert!(
        st.local_report(&json!({"lease":7,"action":"touch","points":[[0,20,10]]}))
            .is_err()
    );
    st.local_report(&json!({"lease":7,"action":"start","generation":0}))
        .unwrap();
    st.local_report(&json!({"lease":7,"action":"touch","points":[[0,20,10],[1,50,30]]}))
        .unwrap();
    drop(st);
    studio::desktop_action(
        &s,
        &json!({"action":"configure","game_audio":false,"token":"test-session"}),
    )
    .unwrap();
    let mut st = s.data.lock().unwrap();
    assert!(!st.studio.listening());
    st.local_report(&json!({"lease":7,"action":"touch","points":[]}))
        .unwrap();
    st.local_report(&json!({"lease":7,"action":"pad","buttons":["B","X"],"lx":0.5,"hold_ms":135}))
        .unwrap();
    st.local_report(&json!({"lease":7,"action":"stop"}))
        .unwrap();
    assert!(!st.armed && !st.manager.locked());
    for (i, typ) in [b"ORT1", b"ORT1", b"ORP1", b"ORP1"].into_iter().enumerate() {
        let mut enc = [0u8; 36];
        reader.read_exact(&mut enc).unwrap();
        let mut nonce = [0u8; 24];
        nonce[0] = i as u8;
        let frame = key.decrypt((&nonce).into(), enc.as_slice()).unwrap();
        assert_eq!(&frame[..4], typ);
        assert_eq!(frame[4], [2, 0, 6, 0][i]);
        if i == 2 {
            assert_eq!(&frame[8..10], &16384i16.to_le_bytes());
        }
        if i == 3 {
            assert!(frame[4..].iter().all(|b| *b == 0));
        }
    }
    // Exercise the same guarded input path as a permitted client, over loopback only.
    st.capable = true;
    assert!(st.press(&json!({"buttons":["A"]})).is_err());
    st.armed = true;
    st.press(&json!({"buttons":["A"],"hold_ms":650})).unwrap();
    st.disarm();
    for seq in [4, 5] {
        let mut enc = [0; 36];
        reader.read_exact(&mut enc).unwrap();
        let mut nonce = [0; 24];
        nonce[0] = seq;
        let frame = key.decrypt((&nonce).into(), enc.as_slice()).unwrap();
        assert_eq!(
            u32::from_le_bytes(frame[16..20].try_into().unwrap()),
            if seq == 4 { 650 } else { 0 }
        );
    }
    assert!(st.press(&json!({"buttons":["A"]})).is_err());
}

pub(super) static AUDIO_LOSS: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
#[cfg(target_os = "macos")]
type AudioPacket = (Instant, u32, Vec<u8>);
// Device startup must not block the paired video reader or the input watchdog.
#[cfg(target_os = "macos")]
fn audio_worker() -> &'static std::sync::mpsc::SyncSender<AudioPacket> {
    static AUDIO: std::sync::OnceLock<std::sync::mpsc::SyncSender<AudioPacket>> =
        std::sync::OnceLock::new();
    AUDIO.get_or_init(|| {
        let (tx, rx) = std::sync::mpsc::sync_channel::<AudioPacket>(40);
        thread::spawn(move || {
            let mut active = 0;
            loop {
                let (at, ms, pcm) = match rx.recv_timeout(Duration::from_millis(600)) {
                    Ok(p) => p,
                    Err(_) => {
                        if active > 0 {
                            unsafe { orbit_listen_stop() };
                            active = 0;
                        }
                        continue;
                    }
                };
                if ms != active {
                    if active > 0 {
                        unsafe { orbit_listen_stop() };
                    }
                    if ms > 0 {
                        unsafe { orbit_listen_buffer(ms) };
                    }
                    active = ms;
                }
                if ms == 0 {
                    continue;
                }
                if at.elapsed() > Duration::from_millis(180) {
                    AUDIO_LOSS.fetch_add(1, Ordering::Relaxed);
                    continue;
                }
                if unsafe { orbit_listen_pcm(pcm.as_ptr(), pcm.len()) } < 0 {
                    unsafe { orbit_listen_stop() };
                    active = 0;
                    thread::sleep(Duration::from_secs(1));
                }
            }
        });
        tx
    })
}
