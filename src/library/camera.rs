//! One bounded Mac-side USB reconnect before a Switch 2 session starts.
//! Never stop Image Capture services, reset other devices or replay file operations.
use super::{Progress, Source};
use nusb::{DeviceInfo, MaybeFuture};
use std::{
    process::Command,
    time::{Duration, Instant},
};

fn camera_only(tree: &str, registry: u64) -> bool {
    let mut nodes = tree
        .lines()
        .filter_map(|line| line.split_once("+-o ").map(|(_, name)| name));
    let Some(root) = nodes.next() else {
        return false;
    };
    if !root.starts_with("Nintendo Switch 2@")
        || !root.contains(&format!("<class IOUSBHostDevice, id {registry:#x},"))
    {
        return false;
    }
    let mut interfaces = 0;
    let mut camera = false;
    for node in nodes {
        if node.contains("<class IOUSBHostDevice,") {
            return false;
        }
        if node.contains("<class IOUSBHostInterface,") {
            if !node.starts_with("MTP@") {
                return false;
            }
            interfaces += 1;
        }
        if node.contains("InterfaceUserClient,") {
            if !node.starts_with("ptpcamerad  <class AppleUSBHostInterfaceUserClient,") {
                return false;
            }
            camera = true;
        }
    }
    interfaces == 1 && camera
}

fn target(source: &Source) -> Option<DeviceInfo> {
    let Source::Usb {
        location,
        product,
        pid: 0x201d,
    } = source
    else {
        return None;
    };
    if product != "Nintendo Switch 2" {
        return None;
    }
    let mut matches = nusb::list_devices()
        .wait()
        .ok()?
        .filter(|d| d.vendor_id() == 0x057e && d.product_id() == 0x201d);
    let d = matches.next()?;
    if matches.next().is_some() || d.product_string()? != product {
        return None;
    }
    // Match mtp-rs 0.43's location_id_from_topology. A mismatch disables recovery.
    let hash = d
        .bus_id()
        .bytes()
        .chain([0xff])
        .chain(d.port_chain().iter().copied())
        .fold(0xcbf2_9ce4_8422_2325u64, |h, b| {
            (h ^ u64::from(b)).wrapping_mul(0x0100_0000_01b3)
        });
    (hash == *location).then_some(d)
}

fn output(program: &str, args: &[&str]) -> Option<String> {
    let out = Command::new(program).args(args).output().ok()?;
    if !out.status.success() {
        return None;
    }
    String::from_utf8(out.stdout).ok()
}

fn can_reconnect(registry: u64) -> bool {
    let Some(apps) = output("/bin/ps", &["-axo", "comm="]) else {
        return false;
    };
    if apps
        .lines()
        .any(|p| p.ends_with("/Photos") || p.ends_with("/Image Capture"))
    {
        return false;
    }
    output(
        "/usr/sbin/ioreg",
        &["-r", "-n", "Nintendo Switch 2", "-w", "0"],
    )
    .is_some_and(|tree| camera_only(&tree, registry))
}

pub(super) fn reconnect(source: &Source, progress: &Progress<'_>) -> Option<()> {
    let _guard = super::RECONNECT.lock().unwrap_or_else(|e| e.into_inner());
    let d = target(source)?;
    let old = d.registry_entry_id();
    if !can_reconnect(old) {
        return None;
    }
    let device = d.open().wait().ok()?;
    progress.check().ok()?;
    (progress.update)("Reconnecting Switch 2 USB after macOS camera detection…".into());
    device.reset().wait().ok()?;
    let deadline = Instant::now() + Duration::from_secs(4);
    while Instant::now() < deadline {
        progress.check().ok()?;
        if let Some(new) = target(source)
            && new.registry_entry_id() != old
        {
            return Some(());
        }
        std::thread::sleep(Duration::from_millis(25));
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;
    const TREE: &str = "+-o Nintendo Switch 2@00200000  <class IOUSBHostDevice, id 0x123, registered>\n  +-o MTP@0  <class IOUSBHostInterface, id 0x456, registered>\n  | +-o ptpcamerad  <class AppleUSBHostInterfaceUserClient, id 0xabc, active>";
    #[test]
    fn matches_only_selected_switch_camera() {
        assert!(camera_only(TREE, 0x123));
        assert!(!camera_only(TREE, 0x12));
        assert!(!camera_only(&TREE.replace("MTP@", "HID@"), 0x123));
        assert!(!camera_only(&TREE.replace("ptpcamerad", "Orbit"), 0x123));
        assert!(!camera_only(
            &format!("{TREE}\n+-o Other  <class AppleUSBHostInterfaceUserClient, id 1>"),
            0x123
        ));
        assert!(!camera_only(&format!("{TREE}\n{TREE}"), 0x123));
        assert!(!camera_only("", 0x123));
    }
}
