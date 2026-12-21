//! Signed, model-specific metadata. No remote path, shell command or key is accepted.
use ed25519_dalek::{Signature, VerifyingKey};
use sha2::{Digest, Sha256};

const PUBLIC_KEY: &[u8; 32] = include_bytes!(concat!(env!("OUT_DIR"), "/release.key"));
const DOMAIN: &[u8; 12] = b"ORBIT-LINK-1";
pub const CURRENT: [u8; 3] = include!(concat!(env!("OUT_DIR"), "/version.rs"));
pub const SIGNED: usize = 52;
pub const TOTAL: usize = SIGNED + 64;
pub const MAX_IMAGE: usize = 16 * 1024 * 1024;
#[derive(Debug, Clone, Copy, Eq, PartialEq)]
pub enum Error {
    Network,
    Response,
    Signature,
    Image,
    Storage,
    Restore,
}
pub type Result<T> = core::result::Result<T, Error>;
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Release {
    pub version: [u8; 3],
    pub size: usize,
    hash: [u8; 32],
}
pub fn verify(model: u8, data: &[u8]) -> Result<Release> {
    verify_for(PUBLIC_KEY, model, data)
}
fn verify_for(key: &[u8; 32], model: u8, data: &[u8]) -> Result<Release> {
    if data.len() != TOTAL
        || &data[..12] != DOMAIN
        || data[12] != model
        || !(1..=2).contains(&model)
    {
        return Err(Error::Signature);
    }
    let sig = Signature::from_slice(&data[SIGNED..]).map_err(|_| Error::Signature)?;
    VerifyingKey::from_bytes(key)
        .and_then(|k| k.verify_strict(&data[..SIGNED], &sig))
        .map_err(|_| Error::Signature)?;
    let size = u32::from_le_bytes(data[16..20].try_into().unwrap()) as usize;
    if !(128..=MAX_IMAGE).contains(&size) {
        return Err(Error::Image);
    }
    Ok(Release {
        version: data[13..16].try_into().unwrap(),
        size,
        hash: data[20..SIGNED].try_into().unwrap(),
    })
}
impl Release {
    pub fn newer(&self) -> bool {
        self.version > CURRENT
    }
    /// Used for both the download and a second pass over the closed file.
    pub fn validate(&self, mut read: impl FnMut(&mut [u8]) -> Result<usize>) -> Result<()> {
        let mut buf = [0u8; 8192];
        let mut header = [0u8; 28];
        let mut hasher = Sha256::new();
        let mut total = 0;
        loop {
            let n = read(&mut buf)?;
            if n == 0 {
                break;
            }
            if n > buf.len() || n > self.size - total {
                return Err(Error::Image);
            }
            let h = header.len().saturating_sub(total).min(n);
            if h > 0 {
                header[total..total + h].copy_from_slice(&buf[..h]);
            }
            hasher.update(&buf[..n]);
            total += n;
        }
        let base_len = u32::from_le_bytes(header[24..28].try_into().unwrap()) as usize;
        if total != self.size
            || &header[16..20] != b"NRO0"
            || !(128..=total).contains(&base_len)
            || <[u8; 32]>::from(hasher.finalize()) != self.hash
        {
            return Err(Error::Image);
        }
        Ok(())
    }
}
#[cfg(not(target_os = "none"))]
pub fn payload(model: u8, version: [u8; 3], image: &[u8]) -> [u8; SIGNED] {
    let mut data = [0u8; SIGNED];
    data[..12].copy_from_slice(DOMAIN);
    data[12] = model;
    data[13..16].copy_from_slice(&version);
    data[16..20].copy_from_slice(&(image.len() as u32).to_le_bytes());
    data[20..].copy_from_slice(&Sha256::digest(image));
    data
}

/// Require exactly one unambiguous HTTP 200 body with the signed size.
/// GitHub's raw endpoint supplies a length for these uncompressed files.
pub fn headers(bytes: &[u8], expected: usize) -> Result<()> {
    let mut lines = bytes.split(|c| *c == b'\n');
    if !lines
        .next()
        .is_some_and(|s| s.starts_with(b"HTTP/1.1 200 ") || s.starts_with(b"HTTP/1.0 200 "))
    {
        return Err(Error::Response);
    }
    let mut length = None;
    for line in lines {
        let line = line.strip_suffix(b"\r").ok_or(Error::Response)?;
        if line.is_empty() {
            break;
        }
        let colon = line
            .iter()
            .position(|b| *b == b':')
            .ok_or(Error::Response)?;
        let name = &line[..colon];
        let value = line[colon + 1..].trim_ascii();
        if name.eq_ignore_ascii_case(b"content-length") {
            if length.is_some() || value.is_empty() || !value.iter().all(u8::is_ascii_digit) {
                return Err(Error::Response);
            }
            length = Some(
                value
                    .iter()
                    .try_fold(0usize, |n, b| {
                        n.checked_mul(10)?.checked_add((b - b'0') as usize)
                    })
                    .ok_or(Error::Response)?,
            );
        } else if name.eq_ignore_ascii_case(b"transfer-encoding")
            || (name.eq_ignore_ascii_case(b"content-encoding")
                && !value.eq_ignore_ascii_case(b"identity"))
        {
            return Err(Error::Response);
        }
    }
    if length != Some(expected) {
        return Err(Error::Response);
    }
    Ok(())
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Slot {
    Current,
    Staged,
    Backup,
}
/// Called only after a closed staged image passes verification. Never replace
/// an earlier backup. If the second rename fails the original goes back.
pub fn swap(mut move_new: impl FnMut(Slot, Slot) -> bool) -> Result<()> {
    use Slot::*;
    if !move_new(Current, Backup) {
        return Err(Error::Storage);
    }
    if !move_new(Staged, Current) {
        return Err(if move_new(Backup, Current) {
            Error::Storage
        } else {
            Error::Restore
        });
    }
    Ok(())
}
#[cfg(test)]
mod tests {
    use super::*;
    use ed25519_dalek::{Signer, SigningKey};
    use std::io::Read;
    fn signed(model: u8, ver: [u8; 3], image: &[u8]) -> ([u8; 32], Vec<u8>) {
        let key = SigningKey::from_bytes(&[19; 32]);
        let mut buf = payload(model, ver, image).to_vec();
        buf.extend_from_slice(&key.sign(&buf).to_bytes());
        (key.verifying_key().to_bytes(), buf)
    }
    fn nro() -> Vec<u8> {
        let mut b = vec![0; 8524];
        b[16..20].copy_from_slice(b"NRO0");
        b[24..28].copy_from_slice(&4096u32.to_le_bytes());
        b
    }
    #[test]
    fn rejects_untrusted_wrong_model_and_replays() {
        let (k, mut data) = signed(2, CURRENT, &nro());
        assert!(!verify_for(&k, 2, &data).unwrap().newer());
        assert_eq!(verify(2, &data), Err(Error::Signature));
        assert_eq!(verify_for(&k, 1, &data), Err(Error::Signature));
        assert_eq!(verify_for(&k, 2, &data[..TOTAL - 1]), Err(Error::Signature));
        data[13] ^= 1;
        assert_eq!(verify_for(&k, 2, &data), Err(Error::Signature));
        let (k, older) = signed(1, [0, 0, 1], &nro());
        assert!(!verify_for(&k, 1, &older).unwrap().newer());
    }
    #[test]
    fn validates_stream_and_damaged_or_partial_copies() {
        let mut image = nro();
        let (k, data) = signed(2, [9, 0, 0], &image);
        let r = verify_for(&k, 2, &data).unwrap();
        assert!(r.newer());
        let check = |mut bytes: &[u8]| r.validate(|dst| Ok(bytes.read(&mut dst[..11]).unwrap()));
        assert!(check(&image).is_ok());
        assert_eq!(check(&image[..image.len() - 1]), Err(Error::Image));
        image[100] ^= 4;
        assert_eq!(check(&image), Err(Error::Image));
        image.push(0);
        assert_eq!(check(&image), Err(Error::Image));
    }
    #[test]
    fn only_accepts_exact_https_response() {
        assert!(headers(b"HTTP/1.1 200 OK\r\nContent-Length: 116\r\n\r\n", TOTAL).is_ok());
        for value in [
            "302 Found\r\nContent-Length: 116",
            "200 OK\r\nContent-Length: 0",
            "200 OK\r\nContent-Length: 116\r\nContent-Length: 116",
            "200 OK\r\nTransfer-Encoding: chunked\r\nContent-Length: 116",
        ] {
            assert_eq!(
                headers(format!("HTTP/1.1 {value}\r\n\r\n").as_bytes(), TOTAL),
                Err(Error::Response)
            );
        }
    }
    #[test]
    fn preserves_original_and_refuses_clobber() {
        use Slot::*;
        let mut moves = vec![];
        assert_eq!(
            swap(|from, to| {
                moves.push((from, to));
                from != Staged
            }),
            Err(Error::Storage)
        );
        assert_eq!(
            moves,
            [(Current, Backup), (Staged, Current), (Backup, Current)]
        );
        assert_eq!(swap(|a, _| a == Current), Err(Error::Restore));
        assert_eq!(swap(|_, _| false), Err(Error::Storage));
        assert_eq!(swap(|_, _| true), Ok(()));
    }
}

/// X displays consent, A checks, a second distinct A press installs.
/// There is no startup timer, periodic network check or USB command to update.
#[derive(Clone, Copy, Default, Debug, PartialEq, Eq)]
pub enum Prompt {
    #[default]
    Idle,
    Consent,
    Offer(Release),
    Current,
    Failure(Error),
    Finished,
}
impl Prompt {
    pub fn press(
        &mut self,
        keys: u64,
        mut check: impl FnMut() -> Result<Option<Release>>,
        mut install: impl FnMut(Release) -> Result<()>,
    ) {
        use Prompt::*;
        if *self == Finished {
            return;
        }
        if keys & 2 != 0 {
            *self = Idle;
            return;
        }
        if keys & 4 != 0 && *self == Idle {
            *self = Consent;
            return;
        }
        if keys & 1 == 0 {
            return;
        }
        *self = match *self {
            Consent => match check() {
                Ok(Some(r)) if r.newer() => Offer(r),
                Ok(_) => Current,
                Err(e) => Failure(e),
            },
            Offer(r) => match install(r) {
                Ok(()) => Finished,
                Err(e) => Failure(e),
            },
            mode => mode,
        };
    }
    pub fn describe(self, state: &mut crate::screen::State) {
        use Prompt::*;
        let (title, detail, buttons) = match self {
            Idle => return,
            Consent => (
                "Check for an update?",
                "This contacts GitHub over the internet. Only continue on an online console.",
                "A   Check now          B   Cancel",
            ),
            Offer(r) => {
                state.offered = Some(r.version);
                (
                    "Update available",
                    "The signed release matches this console. Orbit Link will keep a backup on the card.",
                    "A   Download and install          B   Cancel",
                )
            }
            Current => (
                "Up to date",
                "This copy of Orbit Link is current.",
                "B   Back",
            ),
            Finished => (
                "Update installed",
                "Press + and reopen Orbit Link to use the new version. Your previous copy is saved.",
                "Backup saved in /switch/OrbitLink",
            ),
            Failure(e) => (
                "Update stopped",
                match e {
                    Error::Network => {
                        "Check the connection and clock, or download the update on a computer."
                    }
                    Error::Response => {
                        "GitHub could not serve the complete update. Try again later."
                    }
                    Error::Image | Error::Signature => {
                        "Could not verify this update for your console. Your installed copy is unchanged."
                    }
                    Error::Storage => {
                        "Check /switch/OrbitLink, existing backups, free space and any .download file."
                    }
                    Error::Restore => {
                        "Restore the .bak file in /switch/OrbitLink to OrbitLink.nro before reopening."
                    }
                },
                "B   Back",
            ),
        };
        state.banner = Some((title, detail));
        state.footer = Some(buttons);
    }
}

#[cfg(test)]
#[test]
fn two_explicit_confirmations_and_cancel() {
    let mut p = Prompt::default();
    p.press(1, || panic!(), |_| panic!());
    p.press(5, || panic!(), |_| panic!());
    assert_eq!(p, Prompt::Consent);
    p.press(3, || panic!(), |_| panic!());
    assert_eq!(p, Prompt::Idle);
    let r = Release {
        version: [4, 0, 0],
        size: 512,
        hash: [0; 32],
    };
    p.press(4, || panic!(), |_| panic!());
    p.press(1, || Ok(Some(r)), |_| panic!());
    assert_eq!(p, Prompt::Offer(r));
    p.press(0, || panic!(), |_| panic!());
    p.press(1, || panic!(), |_| Ok(()));
    assert_eq!(p, Prompt::Finished);
}
