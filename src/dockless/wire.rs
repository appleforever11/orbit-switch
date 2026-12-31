// Desktop exchange only. A new video connection invalidates all file sockets.
use super::*;
use aws_lc_rs::hmac;
use chacha20poly1305::{KeyInit, XChaCha20Poly1305, aead::Aead};
use std::{
    io::{Read, Write},
    net::{Ipv4Addr, TcpStream},
};

pub(super) struct Wire<S = TcpStream> {
    stream: S,
    send: XChaCha20Poly1305,
    recv: XChaCha20Poly1305,
    sequence: u64,
    compact: bool,
}
impl Wire {
    pub(super) fn operation(&mut self, packet: &[u8]) -> Result<Vec<u8>> {
        let seconds = if matches!(packet.get(4),Some(8|10|11)) { 180 } else { 10 };
        self.stream
            .set_read_timeout(Some(Duration::from_secs(seconds)))?;
        self.transfer(packet)
    }
    pub(super) fn connect(ip: Ipv4Addr, key: [u8; 32], compact: bool) -> Result<Self> {
        ensure!(ip.is_private(), "Use a private LAN");
        let socket=TcpStream::connect_timeout(&(ip,9094).into(),Duration::from_secs(3))
            .context("Wi-Fi exchange unavailable. Keep Live Control connected and check the Orbit service version.")?;
        socket.set_read_timeout(Some(Duration::from_secs(10)))?;
        socket.set_write_timeout(Some(Duration::from_secs(10)))?;
        socket.set_nodelay(true)?;
        Self::start(socket, key, compact)
    }
}
impl<S: Read + Write> Wire<S> {
    pub(super) fn start(mut stream: S, base: [u8; 32], compact: bool) -> Result<Self> {
        let mut msg = [0u8; 65];
        stream.read_exact(&mut msg[1..33])?;
        getrandom::fill(&mut msg[33..]).map_err(|_| anyhow::anyhow!("Missing random source"))?;
        stream.write_all(&msg[33..])?;
        let key = hmac::Key::new(hmac::HMAC_SHA256, &base);
        let mut derive = |direction| {
            msg[0] = direction;
            XChaCha20Poly1305::new_from_slice(hmac::sign(&key, &msg).as_ref()).unwrap()
        };
        Ok(Self {
            stream,
            send: derive(b'U'),
            recv: derive(b'D'),
            sequence: 0,
            compact,
        })
    }
    pub(super) fn transfer(&mut self, packet: &[u8]) -> Result<Vec<u8>> {
        ensure!(
            packet.len() == 262144 && packet[32..64] == [0; 32],
            "Invalid wireless packet"
        );
        let mut nonce = [0; 24];
        nonce[..8].copy_from_slice(&self.sequence.to_le_bytes());
        self.sequence = self.sequence.checked_add(1).context("Reconnect Wi-Fi")?;
        use chacha20poly1305::aead::Payload;
        let length = |b: &[u8]| u32::from_le_bytes(b[12..16].try_into().unwrap()) as usize;
        let used = if self.compact {
            2048 + length(packet)
        } else {
            packet.len()
        };
        ensure!(used <= packet.len(), "Invalid payload length");
        let prefix = (used as u32).to_le_bytes();
        let aad: &[u8] = if self.compact { &prefix } else { &[] };
        let sealed = self
            .send
            .encrypt(
                (&nonce).into(),
                Payload {
                    msg: &packet[..used],
                    aad,
                },
            )
            .map_err(|_| anyhow::anyhow!("Wi-Fi encryption failed"))?;
        self.stream.write_all(aad)?;
        self.stream.write_all(&sealed)?;
        let mut header = [0; 4];
        let mut size = 262144;
        if self.compact {
            self.stream
                .read_exact(&mut header)
                .context("Wi-Fi interrupted. Refresh before retrying.")?;
            size = u32::from_le_bytes(header) as usize;
            ensure!((2048..=262144).contains(&size), "Invalid Wi-Fi reply size");
        }
        let mut reply = vec![0; size + 16];
        self.stream
            .read_exact(&mut reply)
            .context("Transfer interrupted. Refresh before retrying.")?;
        let mut data = self
            .recv
            .decrypt(
                (&nonce).into(),
                Payload {
                    msg: &reply,
                    aad: if self.compact { &header } else { &[] },
                },
            )
            .map_err(|_| anyhow::anyhow!("Unverified Wi-Fi reply. Refresh before retrying."))?;
        ensure!(
            !self.compact || length(&data) == size - 2048,
            "Invalid Wi-Fi body length"
        );
        data.resize(262144, 0);
        Ok(data)
    }
}

#[cfg(all(test, target_os = "macos"))]
#[test]
#[ignore = "Requires scripts/test-wireless.sh"]
fn paired_files() -> Result<()> {
    use std::{
        os::{fd::OwnedFd, unix::net::UnixStream},
        process::Command,
    };
    let root = tempfile::tempdir()?;

    let start = |key| -> Result<_> {
        let (host, peer) = UnixStream::pair()?;
        host.set_read_timeout(Some(Duration::from_secs(4)))?;
        let child = Command::new(std::env::current_dir()?.join("target/fixture-files"))
            .current_dir(root.path())
            .stdin(OwnedFd::from(peer))
            .spawn()?;
        Ok((Wire::start(host, [key; 32], true)?, child))
    };
    let request = |op: u32, path: &str, offset: u64, total: u64, data: &[u8]| {
        let mut p = vec![0; 262144];
        p[..4].copy_from_slice(b"ORB2");
        p[4..8].copy_from_slice(&op.to_le_bytes());
        p[12..16].copy_from_slice(&(data.len() as u32).to_le_bytes());
        p[16..24].copy_from_slice(&offset.to_le_bytes());
        p[24..32].copy_from_slice(&total.to_le_bytes());
        p[64..64 + path.len()].copy_from_slice(path.as_bytes());
        p[2048..2048 + data.len()].copy_from_slice(data);
        p
    };
    let (mut w, mut child) = start(7)?;
    assert_eq!(w.transfer(&request(1, "/Orbit", 0, 0, &[]))?[4], 0);
    assert!(!root.path().join("Orbit").exists());
    let path = "/Orbit/test.bin";
    let body = vec![0xa5; 260096];
    let n = body.len() as u64;
    for bad in [
        "/Orbit/../test",
        "/Nintendo/locked",
        "/Orbit/OrbitDrive.key",
        "/kaihen/orbit-drive.key",
        "/switch/OrbitStorage/Pairing.bin",
    ] {
        assert_eq!(w.transfer(&request(3, bad, 0, 1, b"a"))?[4], 1);
    }
    assert_eq!(w.transfer(&request(3, path, 0, n + 3, &body))?[4], 0);
    assert!(!root.path().join("Orbit/test.bin").exists());
    assert_eq!(w.transfer(&request(3, path, n, n + 3, b"end"))?[4], 0);
    assert_eq!(w.transfer(&request(3, path, 0, 1, b"x"))?[4], 1);
    assert_eq!(&w.transfer(&request(2, path, 0, n + 3, &[]))?[2048..], body);
    assert_eq!(
        &w.transfer(&request(2, path, n, n + 3, &[]))?[2048..2051],
        b"end"
    );
    assert_eq!(w.transfer(&request(3, "/Orbit/partial", 0, 8, b"a"))?[4], 0);
    drop(w);
    assert!(child.wait()?.success());
    assert_eq!(std::fs::read_dir(root.path())?.count(), 1);
    assert!(!root.path().join("Orbit/partial").exists());
    let (mut wrong, mut child) = start(8)?;
    assert!(
        wrong
            .transfer(&request(3, "/Orbit/refused", 0, 1, b"a"))
            .is_err()
    );
    drop(wrong);
    assert!(child.wait()?.success());
    assert!(!root.path().join("Orbit/refused").exists());
    Ok(())
}
