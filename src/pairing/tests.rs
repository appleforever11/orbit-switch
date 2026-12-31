use super::setup::*;
use super::*;
use mtp_rs::virtual_device::{VirtualDeviceConfig, VirtualStorageConfig};
use std::{
    fs,
    os::unix::fs::{PermissionsExt, symlink},
    process::Command,
};
use tempfile::TempDir;

fn sample() -> (TempDir, TempDir) {
    let card = tempfile::tempdir().unwrap();
    let mac = tempfile::tempdir().unwrap();
    for p in [
        "switch",
        "kaihen/plugins/nx-ovlloader",
        "kaihen/plugins/sw2-home-tiles",
        "Nintendo",
        "kaihen/plugin-packages",
    ] {
        fs::create_dir_all(card.path().join(p)).unwrap();
    }
    fs::write(
        card.path()
            .join("kaihen/plugins/nx-ovlloader/nx-ovlloader.nso"),
        b"unchanged",
    )
    .unwrap();
    fs::write(card.path().join("Nintendo/demo"), b"untouched").unwrap();
    (card, mac)
}
fn verify_original(card: &Path) {
    assert_eq!(
        fs::read(card.join("kaihen/plugins/nx-ovlloader/nx-ovlloader.nso")).unwrap(),
        b"unchanged"
    );
    assert_eq!(fs::read(card.join("Nintendo/demo")).unwrap(), b"untouched");
    assert!(card.join("kaihen/plugins/sw2-home-tiles").is_dir());
}
fn run_test(f: impl std::future::Future<Output = Result<()>>) {
    tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap()
        .block_on(f)
        .unwrap()
}
async fn mtp(path: &Path) -> Result<MtpDevice> {
    Ok(MtpDevice::builder()
        .open_virtual(VirtualDeviceConfig {
            storages: vec![VirtualStorageConfig {
                description: "microSD card".into(),
                capacity: 500_400_000_000,
                read_only: false,
                backing_dir: path.into(),
            }],
            watch_backing_dirs: false,
            ..Default::default()
        })
        .await?)
}
fn console(card: &Path, what: &str) {
    let harness = std::env::var("ORBIT_SETUP_TEST_HARNESS")
        .expect("Run scripts/test-wireless.sh to build the console test harness.");
    assert!(
        Command::new(harness)
            .arg(what)
            .arg(card)
            .status()
            .unwrap()
            .success()
    );
}
async fn stage(c: &Card<'_>, home: &Path) -> Result<Value> {
    let a = action(c, home, "scan", "", "mac").await?;
    assert_eq!(a["state"], "fresh");
    assert_eq!(a["plugins"], json!(["nx-ovlloader", "sw2-home-tiles"]));
    let token = a["token"].as_str().unwrap();
    let b = action(c, home, "prepare", token, "mac").await?;
    assert_eq!(b["state"], "ready");
    assert!(!b.to_string().contains("drive.key"));
    assert_eq!(
        fs::metadata(home.join(".orbit-usb/orbit-drive.key"))?
            .permissions()
            .mode()
            & 0o777,
        0o600
    );
    assert!(action(c, home, "prepare", token, "mac").await.is_err());
    Ok(b)
}
#[test]
#[ignore = "Run scripts/test-wireless.sh with the console harness"]
fn usb_full_cycle() {
    run_test(async {
        let (c, m) = sample();
        let path = c.path();
        let home = m.path();
        let dev = mtp(path).await?;
        {
            let stores = dev.storages().await?;
            let card = Card::Usb(&stores[0]);
            stage(&card, home).await?;
        }
        dev.close().await?;
        let data = fs::read(path.join(NRO.trim_start_matches('/')))?;
        assert_eq!(&data[16..20], b"NRO0");
        let key = fs::read(home.join(".orbit-usb/orbit-drive.key"))?;
        assert_eq!(key.len(), 32);
        assert!(!data.windows(32).any(|s| s == key));
        console(path, "install");
        assert!(fs::read(path.join(KEY.trim_start_matches('/')))? == key);
        assert_eq!(
            fs::read(path.join(ACTIVE.trim_start_matches('/')))?,
            include_bytes!("../../packaging/console/OrbitDrive.nso")
        );
        assert!(!path.join(TICKET.trim_start_matches('/')).exists());
        let dev = mtp(path).await?;
        {
            let stores = dev.storages().await?;
            let card = Card::Usb(&stores[0]);
            let installed = action(&card, home, "scan", "", "mac").await?;
            assert_eq!(installed["state"], "installed");
            assert!(
                action(
                    &card,
                    home,
                    "undo",
                    installed["token"].as_str().unwrap(),
                    "mac"
                )
                .await
                .is_err()
            );
        }
        dev.close().await?;
        console(path, "undo");
        let dev = mtp(path).await?;
        {
            let stores = dev.storages().await?;
            let card = Card::Usb(&stores[0]);
            let r = action(&card, home, "scan", "", "mac").await?;
            assert_eq!(r["state"], "removed");
            action(&card, home, "undo", r["token"].as_str().unwrap(), "mac").await?;
        }
        dev.close().await?;
        verify_original(path);
        assert!(!home.join(".orbit-usb/orbit-drive.key").exists());
        assert!(!path.join("kaihen/orbit-drive.key").exists());
        assert!(!path.join("kaihen/plugins/OrbitDrive").exists());
        Ok(())
    })
}
#[test]
#[ignore = "Run scripts/test-wireless.sh with the console harness"]
fn mounted_reader_recovery_and_cancel() {
    run_test(async {
        let mut keys = vec![];
        for install in [false, true] {
            let (c, m) = sample();
            let card = Card::Reader(c.path());
            let home = m.path();
            stage(&card, home).await?;
            keys.push(fs::read(home.join(".orbit-usb/orbit-drive.key"))?);
            if install {
                console(c.path(), "install");
            }
            let scan = action(&card, home, "scan", "", "mac").await?;
            assert_eq!(scan["state"], if install { "installed" } else { "ready" });
            action(&card, home, "undo", scan["token"].as_str().unwrap(), "mac").await?;
            assert_eq!(
                action(&card, home, "scan", "", "mac").await?["state"],
                "fresh"
            );
            verify_original(c.path());
        }
        assert!(keys[0] != keys[1]);
        Ok(())
    })
}
#[test]
#[ignore = "Run scripts/test-wireless.sh with the console harness"]
fn collisions_and_existing_pairing() {
    run_test(async {
        for p in [
            "kaihen/orbit-drive.key",
            "kaihen/plugins/OrbitDrive.nso",
            "kaihen/plugins/OrbitDrive",
            "kaihen/plugins/sys-haze",
            "kaihen/plugins/OunceDVR",
            "kaihen/plugin-packages/OrbitDrive.nsp",
            "switch/OrbitStorage",
            "switch/orbitcombosetup",
        ] {
            let (c, m) = sample();
            fs::write(c.path().join(p), b"keep")?;
            assert!(
                action(&Card::Reader(c.path()), m.path(), "scan", "", "mac")
                    .await
                    .is_err(),
                "{p}"
            );
            assert_eq!(fs::read(c.path().join(p))?, b"keep");
            assert!(!m.path().join(".orbit-usb").exists());
        }
        let (c, m) = sample();
        fs::create_dir(m.path().join(".orbit-usb"))?;
        fs::write(m.path().join(".orbit-usb/orbit-drive.key"), b"prior")?;
        assert!(
            action(&Card::Reader(c.path()), m.path(), "scan", "", "mac")
                .await
                .is_err()
        );
        assert_eq!(
            fs::read(m.path().join(".orbit-usb/orbit-drive.key"))?,
            b"prior"
        );
        Ok(())
    })
}
#[test]
#[ignore = "Run scripts/test-wireless.sh with the console harness"]
fn changed_card_and_broken_link() {
    run_test(async {
        let (c, m) = sample();
        let card = Card::Reader(c.path());
        let home = m.path();
        let r = action(&card, home, "scan", "", "mac").await?;
        assert!(
            action(
                &card,
                home,
                "prepare",
                r["token"].as_str().unwrap(),
                "different"
            )
            .await
            .is_err()
        );
        symlink(c.path(), home.join(".orbit-usb"))?;
        assert!(action(&card, home, "scan", "", "mac").await.is_err());
        fs::remove_file(home.join(".orbit-usb"))?;
        symlink(
            c.path().join("Nintendo"),
            c.path().join("switch/OrbitStorage"),
        )?;
        assert!(action(&card, home, "scan", "", "mac").await.is_err());
        verify_original(c.path());
        Ok(())
    })
}
#[test]
#[ignore = "Run scripts/test-wireless.sh with the console harness"]
fn changed_plugin_is_preserved() {
    run_test(async {
        let (c, m) = sample();
        let card = Card::Reader(c.path());
        let home = m.path();
        stage(&card, home).await?;
        console(c.path(), "install");
        let r = action(&card, home, "scan", "", "mac").await?;
        let p = c.path().join(ACTIVE.trim_start_matches('/'));
        fs::write(&p, b"someone else's plugin")?;
        assert!(
            action(&card, home, "undo", r["token"].as_str().unwrap(), "mac")
                .await
                .is_err()
        );
        assert_eq!(fs::read(p)?, b"someone else's plugin");
        verify_original(c.path());
        Ok(())
    })
}

#[test]
fn preflight_preserves_unknown_service_and_pairing() {
    run_test(async {
        let (c, m) = sample();
        let p = c.path();
        fs::create_dir(p.join("kaihen/plugins/OrbitDrive"))?;
        fs::write(
            p.join("kaihen/plugins/OrbitDrive/OrbitDrive.nso"),
            b"unknown",
        )?;
        fs::write(p.join("kaihen/orbit-drive.key"), b"test only")?;
        fs::write(
            p.join("kaihen/plugins/OrbitDrive.pre-210-auto.bak"),
            b"backup",
        )?;
        let result = action(&Card::Reader(p), m.path(), "inventory", "", "reader").await?;
        assert_eq!(result["state"], "inventory");
        assert!(result["findings"].to_string().contains("backup"));
        assert!(!result.to_string().contains("test only"));
        assert_eq!(fs::read(p.join("kaihen/orbit-drive.key"))?, b"test only");
        assert!(!m.path().join(".orbit-usb").exists());
        verify_original(p);
        Ok(())
    })
}

#[test]
fn retired_regular_files_do_not_block_setup_but_active_services_do() {
    run_test(async {
        let (card, home) = sample();
        let root = card.path();
        let plugins = root.join("kaihen/plugins");
        for name in ["sys-haze.orbit-paused", "OrbitCombo.finished", "OrbitUSB2.finished"] {
            fs::write(plugins.join(name), b"retired")?;
        }
        let session = Card::Reader(root);
        assert_eq!(action(&session, home.path(), "scan", "", "test").await?["state"], "fresh");
        fs::create_dir(plugins.join("sys-haze"))?;
        assert!(action(&session, home.path(), "scan", "", "test").await.is_err());
        fs::remove_dir(plugins.join("sys-haze"))?;
        fs::remove_file(plugins.join("OrbitCombo.finished"))?;
        fs::create_dir(plugins.join("OrbitCombo.finished"))?;
        assert!(action(&session, home.path(), "scan", "", "test").await.is_err());
        Ok(())
    })
}
