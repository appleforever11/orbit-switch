use super::*;
use aws_lc_rs::hmac;
use std::net::{Ipv4Addr, UdpSocket};
#[cfg(unix)] use std::os::fd::AsRawFd;

#[derive(Default)]
pub(super) struct Link {
    pub auto: bool,
    pub cable: Cable,
    pub standby: bool,
    pub probe_requested: bool,
    pub manual_fallback: Option<Ipv4Addr>,
    pub usb_failed: bool,
    pub adaptive: bool,
    pub sync: bool,
    pub effective: Option<u8>,
    history: std::collections::VecDeque<(u32, u64)>,
    last_skips: u64,
    last_audio: Option<u64>,
    bad: u8,
    good: u8,
    sync_delay: u32,
    sync_samples: u8,
    pub pacing: u64,
    pub host: Option<Ipv4Addr>,
    pub v3: bool,
    pub rtt: Option<f64>,
    pub signal: Option<i32>,
    pub decode: Option<f64>,
    pub frames: u64,
    pub skipped: u64,
    pub stalls: u64,
    pub preset: Option<u8>,
    pub buffer_ms: u32,
    pub delay_ms: u32,
    pub last_check: Option<Instant>,
    pub audio_drops: u64,
}
impl Link {
    pub fn reset(&mut self) {
        self.history.clear();
        self.bad = 0;
        self.good = 0;
        self.last_audio = None;
        self.last_skips = 0;
        self.effective = None;
        self.pacing = 0;
        self.sync_delay = 0;
        self.sync_samples = 0;
        self.standby = false;
        self.v3 = false;
        self.rtt = None;
        self.signal = None;
        self.decode = None;
        self.frames = 0;
        self.skipped = 0;
        self.stalls = 0;
        self.audio_drops = 0;
    }
    pub fn playback_delay(&self) -> u32 {
        if self.sync {
            self.sync_delay
        } else {
            self.delay_ms
        }
    }
    // Sample once per link interval. Isolated gaps on static HOME screens
    // must not trigger repeated changes. Manual quality is the upper bound.
    pub fn sample(&mut self, busy: bool) -> Option<u8> {
        let skips = self.skipped.saturating_sub(self.last_skips);
        self.last_skips = self.skipped;
        let audio = self
            .last_audio
            .replace(self.audio_drops)
            .is_some_and(|v| self.audio_drops > v);
        let rtt = self.rtt.unwrap_or_default().round().clamp(0., 500.) as u32;
        self.history.push_back((rtt, skips));
        if self.history.len() > 45 {
            self.history.pop_front();
        }
        let congested = rtt > 65 || skips >= 4 || audio;
        self.pacing = if busy && congested {
            18
        } else if busy && rtt > 30 {
            6
        } else {
            0
        };
        self.sync_samples = (self.sync_samples + 1) % 5;
        if self.sync && self.sync_samples == 0 {
            let estimate =
                (self.decode.unwrap_or(0.).min(250.) as u32).saturating_sub(self.buffer_ms);
            if estimate.abs_diff(self.sync_delay) >= 20 {
                self.sync_delay = estimate / 10 * 10;
            }
        }
        if !self.adaptive {
            return None;
        }
        self.bad = if congested {
            self.bad.saturating_add(1)
        } else {
            0
        };
        self.good = if self.rtt.is_some() && rtt < 30 && skips == 0 && !audio && !busy {
            self.good.saturating_add(1)
        } else {
            0
        };
        let ceiling = self.preset.unwrap_or(1);
        let current = self.effective.unwrap_or(ceiling);
        if self.bad >= 2 && current > 0 {
            self.bad = 0;
            return Some(current - 1);
        }
        if self.good >= 8 && current < ceiling {
            self.good = 0;
            return Some(current + 1);
        }
        None
    }
    pub fn stats(&self) -> Value {
        json!({"usb_standby":self.standby,"adaptive":self.adaptive,"sync":self.sync,"sync_delay":self.sync_delay,"effective":self.effective,"history":self.history,"pace":self.pacing,"auto":self.auto,"saved":self.host,"v3":self.v3,"rtt":self.rtt,"signal":self.signal,"decode":self.decode,"frames":self.frames,"skips":self.skipped,"stalls":self.stalls,"preset":self.preset,"buffer":self.buffer_ms,"delay":self.delay_ms,"audio_drops":self.audio_drops})
    }
    pub fn load() -> Self {
        let v: Value = std::fs::read(manager::service::root().join("stream.json"))
            .ok()
            .and_then(|b| serde_json::from_slice(&b).ok())
            .unwrap_or_default();
        Self {
            auto: v["auto"] == true,
            adaptive: v["adaptive"] == true,
            sync: v["sync"] == true,
            host: v["saved"]
                .as_str()
                .and_then(|t| wifi::parse_host(t).ok().flatten())
                .or_else(wifi::preference),
            preset: v["preset"].as_u64().filter(|x| *x <= 2).map(|n| n as u8),
            buffer_ms: v["buffer"].as_u64().unwrap_or(100).clamp(40, 220) as u32,
            delay_ms: v["delay"].as_u64().unwrap_or_default().min(250) as u32,
            ..Default::default()
        }
    }
    pub fn save(&self) -> Result<()> {
        let path = manager::service::root().join("stream.json");
        let mut tmp = tempfile::NamedTempFile::new_in(path.parent().unwrap())?;
        serde_json::to_writer(
            &mut tmp,
            &json!({"saved":self.host,"auto":self.auto,"adaptive":self.adaptive,"sync":self.sync,"preset":self.preset,"buffer":self.buffer_ms,"delay":self.delay_ms}),
        )?;
        tmp.persist(path)?;
        Ok(())
    }
}
fn accepts(key: &hmac::Key, nonce: &[u8], reply: &[u8]) -> bool {
    reply.len() == 52
        && &reply[..4] == b"ORA3"
        && &reply[4..20] == nonce
        && hmac::verify(key, &reply[..20], &reply[20..]).is_ok()
}
pub(crate) fn discover() -> Result<String> {
    let secret = drive::key().context("Pair this computer with Orbit first")?;
    ensure!(secret != [0; 32], "Missing pairing");
    let k = hmac::Key::new(hmac::HMAC_SHA256, &secret);
    let mut msg = [0u8; 52];
    msg[..4].copy_from_slice(b"ORQ3");
    getrandom::fill(&mut msg[4..20]).map_err(|_| anyhow::anyhow!("Missing randomness"))?;
    let tag = hmac::sign(&k, &msg[..20]);
    msg[20..].copy_from_slice(tag.as_ref());
    let sock = UdpSocket::bind((Ipv4Addr::UNSPECIFIED, 0))?;
    sock.set_broadcast(true)?;
    sock.set_read_timeout(Some(Duration::from_millis(260)))?;
    let mut reply = [0u8; 53];
    let start = Instant::now();
    while start.elapsed() < Duration::from_millis(1650) {
        sock.send_to(&msg, (Ipv4Addr::BROADCAST, 9093))?;
        if let Ok((n, std::net::SocketAddr::V4(peer))) = sock.recv_from(&mut reply)
            && peer.ip().is_private()
            && peer.port() == 9093
            && accepts(&k, &msg[4..20], &reply[..n])
        {
            return Ok(peer.ip().to_string());
        }
    }
    anyhow::bail!("No discovery reply. Use the paired IP or start the new helper’s OrbitDrive.")
}
// The console can expose Nintendo HID while its video service owns Wi-Fi.
// HID is only a hot-plug signal. Never claim it or send any command to it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum CableState {
    Absent,
    Standby,
    Combo,
    Ambiguous,
    Unknown,
}
#[derive(Default)]
pub(super) struct Cable {
    attempted: bool,
    absent: u8,
}
impl Cable {
    pub(super) fn observe(&mut self, state: CableState, idle: bool) -> bool {
        match state {
            CableState::Unknown | CableState::Ambiguous => return false,
            CableState::Absent => {
                self.absent = self.absent.saturating_add(1);
                if self.absent >= 2 {
                    self.attempted = false;
                }
                return false;
            }
            _ => self.absent = 0,
        }
        if !idle || self.attempted {
            return false;
        }
        self.attempted = true;
        true
    }
}
pub(super) fn cable() -> CableState {
    let Ok(list) = nusb::list_devices().wait() else {
        return CableState::Unknown;
    };
    let mut hit = CableState::Absent;
    for d in list {
        let next = match (d.vendor_id(), d.product_id(), d.product_string()) {
            (0x1209, 0xbeeb, Some("Orbit Combo 2")) => CableState::Combo,
            (0x057e, 0x2060, Some("Nintendo Switch 2"))
                if d.interfaces().any(|i| i.class() == 3) =>
            {
                CableState::Standby
            }
            (0x1209, 0xbeeb, _) => CableState::Ambiguous,
            _ => continue,
        };
        if hit != CableState::Absent {
            return CableState::Ambiguous;
        }
        hit = next;
    }
    hit
}
pub fn usb_present() -> bool {
    cable() == CableState::Combo
}
pub(super) fn await_combo(s: &Shared) -> bool {
    for _ in 0..32 {
        if s.done.load(Ordering::Acquire) || s.data.lock().unwrap().source_changed {
            return false;
        }
        if usb_present() {
            return true;
        }
        thread::sleep(Duration::from_millis(200));
    }
    false
}
#[test]
fn cable_probe_is_idle_only_and_rearms_after_removal() {
    use CableState::*;
    let mut c = Cable::default();
    assert!(!c.observe(Ambiguous, true));
    assert!(!c.observe(Standby, false));
    assert!(c.observe(Standby, true));
    assert!(!c.observe(Standby, true));
    assert!(!c.observe(Unknown, true));
    assert!(!c.observe(Absent, true));
    assert!(!c.observe(Standby, true));
    assert!(!c.observe(Absent, true));
    assert!(!c.observe(Absent, true));
    assert!(c.observe(Combo, true));
}
#[cfg(windows)]
pub(super) fn roundtrip(_sock:&std::net::TcpStream)->Option<f64>{None}
#[cfg(unix)]
pub(super) fn roundtrip(sock: &std::net::TcpStream) -> Option<f64> {
    #[cfg(target_os = "macos")]
    let (mut info, option): (libc::tcp_connection_info, _) =
        (unsafe { std::mem::zeroed() }, libc::TCP_CONNECTION_INFO);
    #[cfg(target_os = "linux")]
    let (mut info, option): (libc::tcp_info, _) = (unsafe { std::mem::zeroed() }, libc::TCP_INFO);
    let mut len = std::mem::size_of_val(&info) as libc::socklen_t;
    if unsafe {
        libc::getsockopt(
            sock.as_raw_fd(),
            libc::IPPROTO_TCP,
            option,
            std::ptr::from_mut(&mut info).cast(),
            &mut len,
        )
    } != 0
    {
        return None;
    }
    #[cfg(target_os = "macos")]
    return Some(info.tcpi_srtt as f64);
    #[cfg(target_os = "linux")]
    return Some(info.tcpi_rtt as f64 / 1000.);
}
impl State {
    pub(super) fn set_stream(&mut self, cmd: &Value) -> Result<()> {
        ensure!(
            !self.browser_busy
                && !self.manager.locked()
                && !self.manager.has_operator()
                && !self.studio.active()
                && !self.source_changed,
            "Stop live control, recording and transfers first"
        );
        if let Some(a) = cmd["adaptive"].as_bool() {
            self.network.adaptive = a;
        }
        if let Some(a) = cmd["sync"].as_bool() {
            self.network.sync = a;
        }
        let preset = cmd["preset"].as_u64().filter(|&v| v <= 2).map(|v| v as u8);
        if let Some(val) = cmd["auto"].as_bool() {
            if val != self.network.auto {
                self.network.cable = Cable::default();
                self.network.usb_failed = false;
            }
            self.network.auto = val;
        }
        if let Some(val) = cmd["buffer"].as_u64() {
            self.network.buffer_ms = val.clamp(40, 220) as u32;
        }
        if let Some(val) = cmd["delay"].as_u64() {
            self.network.delay_ms = val.min(250) as u32;
        }
        if let Some(ip) = cmd["saved"].as_str() {
            self.network.host = wifi::parse_host(ip)?;
        }
        if let Some(n) = preset {
            if self.wifi_host.is_some() && self.network.v3 {
                self.send_preset(n)?;
            }
            self.network.preset = Some(n);
            self.network.effective = Some(n);
        }
        self.network.save()
    }
    pub(super) fn send_preset(&mut self, n: u8) -> Result<()> {
        ensure!(n <= 2 && self.network.v3, "New OrbitDrive required");
        let mut p = [0u8; 20];
        p[..4].copy_from_slice(b"ORQ3");
        p[4] = n;
        self.wifi_input
            .as_mut()
            .context("No wireless stream")?
            .send(&p)
    }
}
#[test]
fn paired_discovery_binds_the_challenge() {
    let k = hmac::Key::new(hmac::HMAC_SHA256, &[12; 32]);
    let mut b = [0u8; 52];
    b[..4].copy_from_slice(b"ORA3");
    let h = hmac::sign(&k, &b[..20]);
    b[20..].copy_from_slice(h.as_ref());
    assert!(accepts(&k, &[0; 16], &b));
    assert!(!accepts(&k, &[1; 16], &b));
    assert!(!accepts(&k, &[0; 16], &b[..50]));
}

pub(super) fn signal() -> Option<i32> {
    #[cfg(windows)] return None;
    #[cfg(target_os = "macos")]
    {
        unsafe extern "C" {
            fn orbit_signal_level() -> i32;
        }
        let value = unsafe { orbit_signal_level() };
        (-120..0).contains(&value).then_some(value)
    }
    #[cfg(target_os = "linux")]
    {
        std::fs::read_to_string("/proc/net/wireless")
            .ok()?
            .lines()
            .skip(2)
            .find_map(|s| {
                s.split_whitespace()
                    .nth(3)?
                    .trim_end_matches('.')
                    .parse::<i32>()
                    .ok()
                    .filter(|v| (-120..0).contains(v))
            })
    }
}

#[test]
fn adaptation_waits_for_sustained_network_changes() {
    let mut n = Link {
        adaptive: true,
        preset: Some(2),
        rtt: Some(90.),
        ..Default::default()
    };
    assert_eq!(n.sample(true), None);
    assert_eq!(n.pacing, 18);
    assert_eq!(n.sample(true), Some(1));
    n.effective = Some(1);
    n.rtt = Some(9.);
    for _ in 0..7 {
        assert!(n.sample(false).is_none());
    }
    assert_eq!(n.sample(false), Some(2));
    n.effective = Some(2);
    for _ in 0..60 {
        assert!(n.sample(false).is_none());
    }
    assert_eq!(n.history.len(), 45);
    n.reset();
    assert!(n.history.is_empty());
}
