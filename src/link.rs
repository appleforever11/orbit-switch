//! One USB device, independently claimed bulk interfaces. The monitor never
//! holds the session lock during transfers, so snapshots and live data coexist.
use crate::{model::Generation, render::Rgb};
use anyhow::{Context, Result, ensure};
use nusb::{
    MaybeFuture,
    descriptors::TransferType,
    transfer::{Bulk, Direction, In},
};
use std::{
    sync::{Arc, Mutex, Weak, mpsc},
    thread,
    time::Duration,
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Reading {
    pub model: Generation,
    pub colors: Option<[Rgb; 2]>,
    pub keys: Option<[Rgb; 2]>,
    pub battery: Option<u8>,
}
impl Reading {
    fn decode(p: &[u8]) -> Option<Self> {
        if !((p.len() == 24 && &p[..4] == b"ORB1") || (p.len() == 64 && &p[..4] == b"ORB2"))
            || p[5] > 1
            || p[6] > 101
            || p[7] != 0
        {
            return None;
        }
        let model = match p[4] {
            1 => Generation::Switch,
            2 => Generation::Two,
            _ => return None,
        };
        // The HID structure contains two little-endian RGBA words per side.
        let rgb = |i: usize| [p[i], p[i + 1], p[i + 2]];
        let has = |i| p[i..i + 4] != [0; 4];
        let valid = p[5] == 1 && has(8) && has(16);
        Some(Self {
            model,
            colors: valid.then(|| [rgb(8), rgb(16)]),
            keys: (valid && has(12) && has(20)).then(|| [rgb(12), rgb(20)]),
            battery: p[6].checked_sub(1),
        })
    }
}

pub const LIVE: u8 = 0x42;
pub const STORAGE: u8 = 0x53;
pub const EXCHANGE: u8 = 0x46;

fn interface(info: &nusb::DeviceInfo, protocol: u8) -> Option<u8> {
    info.interfaces()
        .find(|i| (i.class(), i.subclass(), i.protocol()) == (0xff, 0x52, protocol))
        .map(|i| i.interface_number())
}
fn discover() -> Result<nusb::DeviceInfo> {
    let mut devices = nusb::list_devices().wait()?.filter(|d| {
        (d.vendor_id(), d.product_id()) == (0x1209, 1)
            && [LIVE, STORAGE, EXCHANGE]
                .into_iter()
                .any(|p| interface(d, p).is_some())
    });
    let d = devices
        .next()
        .context("Open Orbit on the console and connect a USB data cable.")?;
    ensure!(
        devices.next().is_none(),
        "Connect one console running Orbit at a time."
    );
    Ok(d)
}
pub(crate) fn storage_ready() -> bool {
    discover().is_ok_and(|d| interface(&d, STORAGE).is_some())
}

pub struct Session {
    info: nusb::DeviceInfo,
    device: nusb::Device,
}
impl Session {
    pub fn open() -> Result<Arc<Self>> {
        static CURRENT: Mutex<Weak<Session>> = Mutex::new(Weak::new());
        let info = discover()?;
        let mut current = CURRENT.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(active) = current.upgrade()
            && active.id() == info.id()
        {
            return Ok(active);
        }
        let device = info.open().wait().context("Cannot open Orbit over USB")?;
        let session = Arc::new(Self { info, device });
        *current = Arc::downgrade(&session);
        Ok(session)
    }
    pub fn combo(id: nusb::DeviceId) -> Result<Self> {
        let info = nusb::list_devices()
            .wait()?
            .find(|d| {
                d.id() == id
                    && (d.vendor_id(), d.product_id()) == (0x1209, 0xbeeb)
                    && d.product_string() == Some("Orbit Combo 1")
                    && interface(d, EXCHANGE) == Some(1)
            })
            .context("Reconnect the original Orbit Combo console")?;
        let device = info.open().wait()?;
        Ok(Self { info, device })
    }
    pub fn id(&self) -> nusb::DeviceId {
        self.info.id()
    }
    pub fn claim(&self, protocol: u8) -> Result<nusb::Interface> {
        let n = interface(&self.info, protocol)
            .context("Update Orbit on the console to use this feature.")?;
        self.device
            .claim_interface(n)
            .wait()
            .context("USB interface busy. Close any other Orbit receiver.")
    }
    pub fn input(&self, protocol: u8) -> Result<nusb::Endpoint<Bulk, In>> {
        let intf = self.claim(protocol)?;
        let addr = intf
            .descriptor()
            .context("Missing interface descriptor")?
            .endpoints()
            .find(|e| e.direction() == Direction::In && e.transfer_type() == TransferType::Bulk)
            .context("Missing Orbit USB input")?
            .address();
        Ok(intf.endpoint(addr)?)
    }
}

pub fn monitor(ctx: eframe::egui::Context) -> mpsc::Receiver<Option<Reading>> {
    let (tx, rx) = mpsc::channel();
    thread::spawn(move || {
        let mut pipe = None;
        let mut prev = None;
        loop {
            if pipe.is_none() {
                pipe = Session::open().ok().and_then(|session| {
                    let ep = session.input(LIVE).ok()?;
                    Some((session, ep))
                });
            }
            let reading = pipe.as_mut().and_then(|(_, ep)| {
                if ep.pending() == 0 {
                    ep.submit(ep.allocate(1024));
                }
                let data = ep.wait_next_complete(Duration::from_millis(1250))?;
                data.status.ok()?;
                let bytes = data.buffer.get(..data.actual_len)?;
                Reading::decode(bytes)
            });
            if reading != prev {
                if tx.send(reading).is_err() {
                    break;
                }
                prev = reading;
                ctx.request_repaint();
            }
            if reading.is_none() {
                pipe = None;
                thread::sleep(Duration::from_secs(2));
            }
        }
    });
    rx
}

#[test]
fn validates_attached_pairs_and_clears_detached() {
    let mut p =
        *b"ORB1\x02\x01\x4c\x00\x1b\xc7\xff\xff\x10\x11\x13\xff\xf1\x36\x29\xff\x04\x06\x09\xff";
    let r = Reading::decode(&p).unwrap();
    assert_eq!(r.colors, Some([[27, 199, 255], [241, 54, 41]]));
    assert_eq!(r.keys, Some([[16, 17, 19], [4, 6, 9]]));
    assert_eq!(r.battery, Some(75));
    p[5] = 0;
    assert!(Reading::decode(&p).unwrap().colors.is_none());
    p[4] = 3;
    assert!(Reading::decode(&p).is_none());
    assert!(Reading::decode(&p[..18]).is_none());
}

#[test]
#[ignore = "Read-only hardware check with Orbit open on original Switch or OLED"]
fn connected_switch1_link() {
    let session = Session::open().unwrap();
    let mut ep = session.input(LIVE).unwrap();
    let mut reading = None;
    for _ in 0..5 {
        ep.submit(ep.allocate(1024));
        let packet = ep
            .wait_next_complete(Duration::from_secs(2))
            .expect("No live Orbit data");
        packet.status.expect("USB failure");
        let r = Reading::decode(&packet.buffer[..packet.actual_len])
            .expect("Invalid live Orbit packet");
        assert_eq!(r.model, Generation::Switch);
        reading = Some(r);
        if r.battery.is_some() && r.colors.is_some() {
            break;
        }
    }
    let r = reading.unwrap();
    println!(
        "Battery {:?}, Joy-Con pair {:?}, buttons {:?}",
        r.battery, r.colors, r.keys
    );
    assert!(r.battery.is_some());
}

#[test]
#[ignore = "Read-only check with one unified Orbit helper, desktop receiver closed"]
fn connected_unified_interfaces() -> Result<()> {
    let session = Session::open()?;
    let mut live = session.input(LIVE)?;
    let mut storage = session.input(STORAGE)?;
    // Claim the optional interface without sending a command or requesting
    // permission to enumerate files. Exchange can remain off on the console.
    let _exchange = session.claim(EXCHANGE)?;
    live.submit(live.allocate(1024));
    storage.submit(storage.allocate(4096));
    let timeout = Duration::from_secs(3);
    let status = live
        .wait_next_complete(timeout)
        .context("Live data timed out")?;
    status.status?;
    let reading =
        Reading::decode(&status.buffer[..status.actual_len]).context("Invalid telemetry")?;
    let page = storage
        .wait_next_complete(timeout)
        .context("First storage page timed out")?;
    page.status?;
    ensure!(
        page.actual_len == 4096
            && &page.buffer[..4] == b"ORBS"
            && &page.buffer[40..44] == b"OS02"
            && &page.buffer[112..116] == b"ORBF",
        "Unknown storage protocol"
    );
    ensure!(
        page.buffer[44] as usize == reading.model.index() + 1,
        "Mismatched model across interfaces"
    );
    println!(
        "{} · All three USB interfaces available",
        reading.model.title()
    );
    Ok(())
}
