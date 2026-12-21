//! USB interrupt-style polling, isolated from both the UI and MTP sessions.
use crate::{model::Generation, render::Rgb};
use nusb::{
    MaybeFuture,
    descriptors::TransferType,
    transfer::{Bulk, Direction, In},
};
use std::{sync::mpsc, thread, time::Duration};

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

fn paired_endpoint() -> Option<nusb::Endpoint<Bulk, In>> {
    let mut matches = nusb::list_devices().wait().ok()?.filter_map(|d| {
        if (d.vendor_id(), d.product_id()) != (0x1209, 1) {
            return None;
        }
        let n = d
            .interfaces()
            .find(|i| (i.class(), i.subclass(), i.protocol()) == (0xff, 0x52, 0x42))?
            .interface_number();
        Some((d, n))
    });
    let (d, n) = matches.next()?;
    if matches.next().is_some() {
        return None;
    }
    let intf = d.open().wait().ok()?.claim_interface(n).wait().ok()?;
    let addr = intf
        .descriptor()?
        .endpoints()
        .find(|e| e.direction() == Direction::In && e.transfer_type() == TransferType::Bulk)?
        .address();
    intf.endpoint(addr).ok()
}

pub fn monitor(ctx: eframe::egui::Context) -> mpsc::Receiver<Option<Reading>> {
    let (tx, rx) = mpsc::channel();
    thread::spawn(move || {
        let mut pipe = None;
        let mut prev = None;
        loop {
            if pipe.is_none() {
                pipe = paired_endpoint();
            }
            let reading = pipe.as_mut().and_then(|ep| {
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
