// Fingerprints from the Switch 2 Ultrahand 2.7.0 sdout-ounce package.
// Different releases may legitimately differ. No files are changed.
pub const FILES: [(&str, u64, &str); 3] = [
    (
        "kaihen/plugins/nx-ovlloader/nx-ovlloader.nso",
        76195,
        "1f891cfdd9bbed95e47d6fa005eb7c9c5da47b2edada32098e3bfd4d0241f3c1",
    ),
    (
        "switch/.overlays/ovlmenu.ovl",
        1351741,
        "9e925649edd1bf3008c54c6fc9ae20e9c2a85aeb54a6d5cf179604f1446444cc",
    ),
    (
        "switch/Ultrahand-Reload/Ultrahand-Reload.nro",
        336666,
        "9f8e95c18fa92161a64674a2568519309a7f2e42c1766ede2b77ac28b1ddb714",
    ),
];
pub fn report(mut read: impl FnMut(&str, u64) -> Option<(u64, String)>) -> String {
    let mut report = String::from("Ultrahand 2.7.0 | Switch 2 | read-only check\n");
    for (path, size, hash) in FILES {
        let line = match read(path, size) {
            None => "Missing or unreadable".to_string(),
            Some((n, _)) if n != size => format!("Different size ({n} bytes, expected {size})"),
            Some((_, s)) if s == hash => "Matches 2.7.0".into(),
            Some(_) => "Different SHA-256".into(),
        };
        report.push_str(&format!("{path}  —  {line}\n"));
    }
    report.push_str(
        "A different version can be valid. This check cannot tell whether the loader is running.",
    );
    report
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn distinguishes_unreadable_size_and_hash() {
        let mut i = 0;
        let r = report(|_, n| {
            i += 1;
            match i {
                1 => None,
                2 => Some((n + 1, String::new())),
                _ => Some((n, "changed".into())),
            }
        });
        assert!(
            r.contains("unreadable")
                && r.contains("Different size")
                && r.contains("Different SHA-256")
        );
        assert!(!r.contains("Matches"));
    }
    #[test]
    fn verifies_reference() {
        let r = report(|path, n| Some((n, FILES.iter().find(|v| v.0 == path)?.2.into())));
        assert_eq!(r.matches("Matches 2.7.0").count(), 3);
    }
}
#[cfg(windows)]
pub fn local_report(root: &std::path::Path) -> String {
    use sha2::{Digest, Sha256};
    use std::io::Read;
    report(|name, n| {
        let mut p = root.to_path_buf();
        for component in name.split('/') {
            p.push(component);
            if !crate::platform::ordinary(&p.symlink_metadata().ok()?) {
                return None;
            }
        }
        let f = std::fs::File::open(p).ok()?;
        let len = f.metadata().ok()?.len();
        if len != n {
            return Some((len, String::new()));
        }
        let mut h = Sha256::new();
        std::io::copy(&mut f.take(n + 1), &mut h).ok()?;
        Some((n, format!("{:x}", h.finalize())))
    })
}
