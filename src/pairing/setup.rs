use super::*;
use anyhow::bail;
use sha2::{Digest, Sha256};
use std::{fs, io::Write};

#[cfg(unix)]
use std::os::unix::fs::{DirBuilderExt, OpenOptionsExt};
pub const APP: &str = "/switch/OrbitStorage";
pub const NRO: &str = "/switch/OrbitStorage/OrbitStorage.nro";
pub const TICKET: &str = "/switch/OrbitStorage/Pairing.bin";
pub const RECEIPT: &str = "/switch/OrbitStorage/Receipt.bin";
const UNDONE: &str = "/switch/OrbitStorage/Undone.bin";
const DIR_ID: &str = "/switch/OrbitStorage/Directory.bin";
const PREP: &str = "/switch/OrbitStorage/install.part";
const PLUGINS: &str = "/kaihen/plugins";
const DRIVE: &str = "/kaihen/plugins/OrbitDrive";
pub const ACTIVE: &str = "/kaihen/plugins/OrbitDrive/OrbitDrive.nso";
pub const KEY: &str = "/kaihen/orbit-drive.key";
static DATA: &[u8] = include_bytes!("../../packaging/console/Orbit-Switch2.nro");
static NSO: &[u8] = include_bytes!("../../packaging/console/OrbitDrive.nso");
const HOST_ID: &str = "combo-setup-v1.receipt";
const HOST_KEY: &str = "orbit-drive.key";

fn is_present(p: &Path) -> Result<bool> {
    match fs::symlink_metadata(p) {
        Ok(_) => Ok(true),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(false),
        Err(e) => Err(e.into()),
    }
}
fn private_dir(home: &Path) -> Result<PathBuf> {
    let dir = home.join(".orbit-usb");
    if is_present(&dir)? {
        let meta = fs::symlink_metadata(&dir)?;
        #[cfg(windows)]
        ensure!(
            meta.is_dir() && crate::platform::ordinary(&meta),
            "Unexpected Orbit data folder"
        );
        #[cfg(unix)]
        ensure!(
            meta.is_dir() && meta.uid() == unsafe { libc::geteuid() } && meta.mode() & 0o022 == 0,
            "The Orbit folder is linked, shared for writing or owned by another account. Resolve this on this computer first."
        );
    }
    Ok(dir)
}
#[cfg(windows)]
pub(super) fn import_key(file: &Path) -> Result<()> {
    let m = fs::symlink_metadata(file)?;
    ensure!(
        m.is_file() && crate::platform::ordinary(&m) && m.len() == 32,
        "Choose your existing 32-byte orbit-drive.key file"
    );
    let key = fs::read(file)?;
    ensure!(
        key.len() == 32 && key.iter().any(|&b| b != 0),
        "Invalid pairing key"
    );
    let dir = private_dir(&crate::platform::home()?)?;
    fs::create_dir_all(&dir)?;
    let record = dir.join(HOST_ID);
    let local = dir.join(HOST_KEY);
    ensure!(
        !is_present(&local)? && !is_present(&record)?,
        "This account already has an Orbit pairing. Nothing was replaced."
    );
    let id = hash(&key);
    create_private(&record, &id)?;
    if let Err(e) = create_private(&local, &key) {
        remove_private(&record, &id)?;
        return Err(e);
    }
    ensure!(
        saved_key()?.as_slice() == key.as_slice(),
        "Import verification failed"
    );
    Ok(())
}
#[cfg(windows)]
pub(super) fn saved_key() -> Result<[u8; 32]> {
    let home = crate::platform::home()?;
    let dir = private_dir(&home)?;
    let id = secret_file(&dir.join(HOST_ID))?;
    owned_key(&home, &id)?
        .try_into()
        .map_err(|_| anyhow::anyhow!("Invalid pairing"))
}
#[cfg(windows)]
fn secret_file(path: &Path) -> Result<Vec<u8>> {
    let m = fs::symlink_metadata(path)?;
    ensure!(
        crate::platform::ordinary(&m) && m.is_file() && m.len() <= 65536,
        "Invalid local pairing file"
    );
    let data = crate::platform::protect(&fs::read(path)?, false)?;
    ensure!(data.len() == 32, "Invalid local pairing length");
    Ok(data)
}
#[cfg(unix)]
fn secret_file(path: &Path) -> Result<Vec<u8>> {
    let m = fs::symlink_metadata(path)?;
    ensure!(
        m.is_file()
            && m.nlink() == 1
            && m.len() == 32
            && m.uid() == unsafe { libc::geteuid() }
            && m.mode() & 0o077 == 0,
        "Unexpected pairing file. Preserve the existing pairing."
    );
    let data = fs::read(path)?;
    ensure!(data.len() == 32, "Local pairing data changed.");
    Ok(data)
}
fn create_private(path: &Path, data: &[u8]) -> Result<()> {
    #[cfg(windows)]
    let protected = crate::platform::protect(data, true)?;
    #[cfg(windows)]
    let mut f = fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(path)?;
    #[cfg(unix)]
    let mut f = fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .mode(0o600)
        .custom_flags(libc::O_NOFOLLOW)
        .open(path)?;
    #[cfg(windows)]
    let bytes = protected.as_slice();
    #[cfg(unix)]
    let bytes = data;
    let result = f.write_all(bytes).and_then(|_| f.sync_all());
    if let Err(e) = result {
        let _ = fs::remove_file(path);
        return Err(e.into());
    }
    ensure!(
        secret_file(path)? == data,
        "The new pairing could not be verified."
    );
    Ok(())
}
fn remove_private(path: &Path, data: &[u8]) -> Result<()> {
    ensure!(
        secret_file(path)? == data,
        "The local pairing changed. Nothing was removed."
    );
    fs::remove_file(path)?;
    Ok(())
}
pub fn hash(data: &[u8]) -> Vec<u8> {
    Sha256::digest(data).to_vec()
}
fn owned_key(home: &Path, id: &[u8]) -> Result<Vec<u8>> {
    let d = private_dir(home)?;
    ensure!(
        secret_file(&d.join(HOST_ID)).context("No matching setup record on this computer.")? == id,
        "This card belongs to another pairing. Return to its original computer."
    );
    let key = secret_file(&d.join(HOST_KEY))?;
    ensure!(
        hash(&key) == id && key.iter().any(|v| *v != 0),
        "Local pairing does not match the card. Nothing was replaced."
    );
    Ok(key)
}
async fn verify_optional(c: &Card<'_>, path: &str, bytes: &[u8]) -> Result<bool> {
    let present = c.exists(path).await?;
    if present {
        c.check(path, bytes).await?;
    }
    Ok(present)
}
fn conflict(name: &str) -> bool {
    let lower = name.to_ascii_lowercase();
    [
        "sys-haze",
        "ouncedvr",
        "orbitcombo",
        "orbitusb",
        "sys-usb",
        "usb-botbase",
        "simplestreamer",
        "usbfs",
        "ns2xusbdirect",
        "sysdvr",
        "sys_haze",
        "orbitdrive.nso",
    ]
    .iter()
    .any(|s| lower.starts_with(s))
}
struct Report {
    state: &'static str,
    plugins: Vec<String>,
    id: Option<Vec<u8>>,
    card_token: String,
}
impl Report {
    fn json(&self) -> Value {
        json!({"state":self.state,"plugins":self.plugins,"token":self.card_token})
    }
}
async fn review(c: &Card<'_>, home: &Path, marker: &str) -> Result<Report> {
    c.folder("/switch").await?;
    ensure!(
        !c.exists("/switch/OrbitComboSetup").await?,
        "Existing Combo Setup found. Preserve its pairing and finish or cancel that setup first."
    );
    c.folder("/kaihen").await?;
    c.folder(PLUGINS).await?;
    let entries = c.list(PLUGINS).await?;
    let blocked = entries.iter().any(|e| {
        let retired = !e.directory
            && matches!(
                e.name.to_ascii_lowercase().as_str(),
                "orbitcombo.finished" | "orbitusb2.finished" | "sys-haze.orbit-paused"
            );
        !retired && (conflict(&e.name) || e.name.eq_ignore_ascii_case("OrbitDrive"))
    });
    let mut plugins: Vec<_> = entries.into_iter().map(|e| e.name).collect();
    plugins.sort();
    let d = private_dir(home)?;
    let mut id = None;
    let state = if !c.exists(APP).await? {
        ensure!(
            !blocked,
            "A USB service or OrbitDrive is present. Preserve it and check compatibility before setup."
        );
        ensure!(
            !c.exists(KEY).await?,
            "A pairing already exists on this card. Nothing was changed."
        );
        if c.exists("/kaihen/plugin-packages").await? {
            ensure!(
                !c.exists("/kaihen/plugin-packages/OrbitDrive.nsp").await?,
                "An earlier OrbitDrive package is present. Review it before installing."
            );
        }
        ensure!(
            !is_present(&d.join(HOST_KEY))? && !is_present(&d.join(HOST_ID))?,
            "This computer already has a pairing or a pending setup. Use its original card. Existing keys are never reused."
        );
        "fresh"
    } else {
        c.folder(APP).await?;
        let done = c.exists(UNDONE).await?;
        ensure!(
            done != c.exists(RECEIPT).await?,
            "The setup folder has no unique receipt. Check the existing folder in a card reader."
        );
        let receipt = c.read(if done { UNDONE } else { RECEIPT }, 32).await?;
        let key = owned_key(home, &receipt)?;
        let has_nro = verify_optional(c, NRO, DATA).await?;
        let handoff = verify_optional(c, TICKET, &key).await?;
        let folder_owned = verify_optional(c, DIR_ID, &receipt).await?;
        let dir = c.exists(DRIVE).await?;
        let active = if dir {
            ensure!(
                folder_owned,
                "An unrecognized OrbitDrive folder exists. Setup will not change it."
            );
            verify_optional(c, ACTIVE, NSO).await?
        } else {
            false
        };
        let part = verify_optional(c, PREP, NSO).await?;
        let installed_key = c.exists(KEY).await?;
        if installed_key && matches!(c, Card::Reader(_)) {
            c.check(KEY, &key).await?;
        }
        ensure!(
            !(installed_key && handoff),
            "Multiple pairing files. Check the card first."
        );
        ensure!(
            !done || !(active || part || installed_key || handoff),
            "Rollback state is inconsistent. No changes made."
        );
        id = Some(receipt);
        if done {
            "removed"
        } else if active && installed_key {
            "installed"
        } else if installed_key || active || part || folder_owned {
            "partial"
        } else if has_nro && handoff {
            "ready"
        } else {
            "incomplete"
        }
    };
    let card_token = format!(
        "{:x}",
        Sha256::digest(format!("{marker}|{plugins:?}|{state}|{id:?}"))
    );
    Ok(Report {
        state,
        plugins,
        id,
        card_token,
    })
}
async fn prepare(c: &Card<'_>, home: &Path) -> Result<()> {
    let dir = private_dir(home)?;
    if !is_present(&dir)? {
        #[cfg(windows)]
        fs::create_dir(&dir)?;
        #[cfg(unix)]
        fs::DirBuilder::new().mode(0o700).create(&dir)?;
    }
    let mut key = [0u8; 32];
    getrandom::fill(&mut key).map_err(|_| anyhow::anyhow!("Secure randomness is unavailable."))?;
    ensure!(key.iter().any(|v| *v != 0), "Invalid new pairing. Retry.");
    let id = hash(&key);
    // No credentials are embedded in the program. Publish the handoff last.
    let local = dir.join(HOST_KEY);
    let record = dir.join(HOST_ID);
    create_private(&record, &id)?;
    if let Err(e) = create_private(&local, &key) {
        remove_private(&record, &id)?;
        return Err(e);
    }
    let mut identified = false;
    let mut created = false;
    let result: Result<()> = async {
        c.create(APP, None).await?;
        created = true;
        c.create(RECEIPT, Some(&id)).await?;
        identified = true;
        c.create(NRO, Some(DATA)).await?;
        c.create(TICKET, Some(&key)).await?;
        c.check(RECEIPT, &id).await?;
        c.check(NRO, DATA).await?;
        c.check(TICKET, &key).await?;
        Ok(())
    }
    .await;
    if let Err(e) = result {
        if !identified {
            if created {
                let _ = c.remove_owned(APP, None).await;
            }
            remove_private(&local, &key)?;
            remove_private(&record, &id)?;
        }
        return Err(e.context("Transfer interrupted. Check the same card again. A verified pending setup can be cancelled."));
    }
    Ok(())
}
async fn undo(c: &Card<'_>, home: &Path, r: &Report) -> Result<()> {
    let id = r.id.as_deref().context("No setup on this card.")?;
    let key = owned_key(home, id)?;
    let in_reader = matches!(c, Card::Reader(_));
    if matches!(r.state, "installed" | "partial") {
        ensure!(
            in_reader,
            "Use X in Orbit on the console first, or a powered-off card in a reader."
        );
    }
    if c.exists(DRIVE).await? {
        c.check(DIR_ID, id).await?;
        c.remove_owned(ACTIVE, Some(NSO)).await?;
        if c.list(DRIVE).await?.is_empty() {
            c.remove_owned(DRIVE, None).await?;
        }
    }
    if in_reader {
        c.remove_owned(PREP, Some(NSO)).await?;
        c.remove_owned(KEY, Some(&key)).await?;
    }
    ensure!(!c.exists(KEY).await?, "Use the console rollback first.");
    c.remove_owned(TICKET, Some(&key)).await?;
    c.remove_owned(NRO, Some(DATA)).await?;
    c.remove_owned(DIR_ID, Some(id)).await?;
    c.remove_owned(
        if r.state == "removed" {
            UNDONE
        } else {
            RECEIPT
        },
        Some(id),
    )
    .await?;
    let folder_left = !c.list(APP).await?.is_empty();
    if !folder_left {
        let _ = c.remove_owned(APP, None).await;
    }
    let d = private_dir(home)?;
    remove_private(&d.join(HOST_KEY), &key)?;
    remove_private(&d.join(HOST_ID), id)?;
    Ok(())
}
// Inspect existing cards without adopting a pairing or reading its secret.
async fn inventory(c: &Card<'_>) -> Result<Value> {
    c.folder("/switch").await?;
    c.folder(PLUGINS).await?;
    let plugins: Vec<_> = c.list(PLUGINS).await?.into_iter().map(|e| e.name).collect();
    let mut findings = vec![];
    for (path, title) in [
        ("/switch/OrbitComboSetup", "Legacy Combo installer"),
        ("/switch/OrbitLink", "Legacy Link tile"),
        ("/switch/OrbitThemes", "Legacy Themes tile"),
        (APP, "Orbit Storage tile"),
        (KEY, "Existing pairing"),
        (
            "/kaihen/plugins/OrbitDrive.pre-210-auto.bak",
            "Service backup",
        ),
        (
            "/kaihen/plugins/OrbitDrive.210-part",
            "Unfinished service operation",
        ),
    ] {
        if c.exists(path).await? {
            findings.push(title);
        }
    }
    if c.exists(APP).await? {
        for (path, title) in [
            (RECEIPT, "Setup receipt"),
            (TICKET, "Pending pairing handoff"),
            (UNDONE, "Rollback pending cleanup"),
            (PREP, "Partial installation"),
        ] {
            if c.exists(path).await? {
                findings.push(title);
            }
        }
    }
    let service = if c.exists(DRIVE).await?
        && let Some(e) = c.entry(ACTIVE).await?
    {
        if e.bytes == NSO.len() as u64 && c.read(ACTIVE, NSO.len()).await? == NSO {
            "Current service on card"
        } else {
            "Other service on card. Confirm compatibility in the Orbit tile."
        }
    } else {
        "No service in the current layout"
    };
    Ok(json!({"state":"inventory","plugins":plugins,"findings":findings,"service":service}))
}
pub async fn action(
    c: &Card<'_>,
    home: &Path,
    verb: &str,
    token: &str,
    marker: &str,
) -> Result<Value> {
    if verb == "inventory" {
        return inventory(c).await;
    }
    let prev = review(c, home, marker).await?;
    if verb == "scan" {
        return Ok(prev.json());
    }
    ensure!(
        prev.card_token == token,
        "Card or setup state changed. Check it again."
    );
    match verb {
        "prepare" if prev.state == "fresh" => {
            prepare(c, home).await?;
            let now = review(c, home, marker).await?;
            ensure!(
                now.state == "ready",
                "Check the card and pairing before opening Setup."
            );
            Ok(now.json())
        }
        "undo" if prev.id.is_some() => {
            undo(c, home, &prev).await?;
            Ok(
                json!({"state":"clean","plugins":prev.plugins.into_iter().filter(|n|n!="OrbitDrive").collect::<Vec<_>>(),"token":""}),
            )
        }
        _ => bail!("This operation is not available. Scan again."),
    }
}
