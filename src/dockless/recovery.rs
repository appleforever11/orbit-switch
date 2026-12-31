// Recovery entries are immutable. The payload is authoritative, and the
// optional sidecar supplies provenance. Never trust a card-supplied target.
use super::*;
use drive::Drive;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

const ROOT: &str = "/Orbit/Recovery";
const GROUPS: [&str; 3] = ["Applications", "Plugins", "Transfers"];

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub(crate) struct Record {
    pub id: String,
    pub path: String,
    pub original: String,
    pub bytes: u64,
    pub sha256: String,
    pub reason: String,
    pub actor: String,
    pub created: i64,
    pub app: String,
    pub version: String,
    pub confirmed: bool,
    #[serde(skip)]
    meta_hash: Option<[u8; 32]>,
}
pub(crate) fn keep_successful() -> bool {
    #[cfg(test)]
    {
        return false;
    }
    #[cfg(not(test))]
    {
        manager::service::root()
            .join("keep-successful-backups")
            .try_exists()
            .unwrap_or(true)
    }
}
pub(crate) fn set_keep(keep: bool) -> Result<()> {
    let p = manager::service::root().join("keep-successful-backups");
    if keep {
        if !p.try_exists()? {
            std::fs::File::create_new(p)?;
        }
    } else if p.try_exists()? {
        std::fs::remove_file(p)?;
    }
    Ok(())
}
fn group(path: &str) -> &'static str {
    match path
        .rsplit('.')
        .next()
        .unwrap_or("")
        .to_ascii_lowercase()
        .as_str()
    {
        "nro" | "nsp" => GROUPS[0],
        "ovl" | "nso" => GROUPS[1],
        _ => GROUPS[2],
    }
}
fn valid_id(id: &str) -> bool {
    id.len() == 16
        && id
            .bytes()
            .all(|b| b.is_ascii_digit() || matches!(b, b'a'..=b'f'))
}
fn object(path: &str) -> Option<&str> {
    let (dir, file) = path.rsplit_once('/')?;
    let kind = dir.strip_prefix("/Orbit/Recovery/")?;
    let id = file.strip_suffix(".bak")?;
    (GROUPS.contains(&kind) && valid_id(id)).then_some(id)
}
fn metadata(id: &str) -> String {
    format!("{ROOT}/Records/{id}.json")
}
fn folder(d: &mut Drive, parent: &str, name: &str) -> Result<()> {
    let path = drive::join(parent, name)?;
    if let Some(e) = d
        .list(parent)?
        .into_iter()
        .find(|e| e.name.eq_ignore_ascii_case(name))
    {
        ensure!(e.dir && e.name == name, "Recovery path conflict at {path}");
    } else {
        d.mkdir(&path)?;
    }
    Ok(())
}
pub(super) fn save(
    d: &mut Drive,
    src: &str,
    original: &str,
    reason: &str,
    actor: &str,
    expected: [u8; 32],
) -> Result<Record> {
    ensure!(
        drive::valid(src)
            && drive::valid(original)
            && !src.to_ascii_lowercase().starts_with("/orbit/recovery/"),
        "Invalid or nested recovery request"
    );
    let kind = group(original);
    for (parent, component) in [
        ("/", "Orbit"),
        ("/Orbit", "Recovery"),
        (ROOT, kind),
        (ROOT, "Records"),
    ] {
        folder(d, parent, component)?;
    }
    let id = format!(
        "{:016x}",
        getrandom::u64().map_err(|_| anyhow::anyhow!("No backup ID"))?
    );
    let mut row = Record {
        id: id.clone(),
        path: format!("{ROOT}/{kind}/{id}.bak"),
        original: original.into(),
        confirmed: true,
        bytes: d.file_size(src)?,
        sha256: hex(&expected),
        created: chrono::Utc::now().timestamp(),
        actor: actor.chars().filter(|c| !c.is_control()).take(96).collect(),
        reason: reason.into(),
        ..Default::default()
    };
    let meta = metadata(&id);
    let bytes = serde_json::to_vec(&row)?;
    d.upload_from(&meta, bytes.len() as u64, &mut &bytes[..])?;
    let hash: [u8; 32] = Sha256::digest(&bytes).into();
    ensure!(
        d.checksum(&meta)? == hash,
        "Recovery metadata verification failed"
    );
    row.meta_hash = Some(hash);
    // Archive is a same-card no-clobber rename guarded by the service hash.
    d.archive(src, &row.path, &expected)?;
    Ok(row)
}
fn hex(h: &[u8; 32]) -> String {
    h.iter().map(|n| format!("{n:02x}")).collect()
}
pub(super) fn digest(s: &str) -> Result<[u8; 32]> {
    ensure!(
        s.len() == 64 && s.bytes().all(|b| b.is_ascii_hexdigit()),
        "Invalid recovery checksum"
    );
    let mut out = [0; 32];
    for (i, v) in out.iter_mut().enumerate() {
        *v = u8::from_str_radix(&s[i * 2..i * 2 + 2], 16)?;
    }
    Ok(out)
}
fn read_meta(d: &mut Drive, path: &str, bytes: u64) -> Result<Record> {
    let id = object(path).context("Invalid backup path")?;
    let meta = metadata(id);
    let len = d.file_size(&meta)?;
    ensure!(len > 0 && len <= 16384, "Oversize record");
    let data = d.range(&meta, 0, len as usize, len)?;
    let mut r: Record = serde_json::from_slice(&data)?;
    ensure!(
        r.id == id && r.path == path && r.bytes == bytes && drive::valid(&r.original),
        "Mismatched record"
    );
    digest(&r.sha256)?;
    r.meta_hash = Some(Sha256::digest(&data).into());
    Ok(r)
}
pub(super) fn purge(d: &mut Drive, row: &Record) -> Result<()> {
    ensure!(object(&row.path) == Some(&row.id), "Not a managed rollback");
    d.purge(&row.path, &digest(&row.sha256)?)?;
    if let Some(h) = row.meta_hash {
        d.purge(&metadata(&row.id), &h)
            .context("Payload removed. Metadata cleanup incomplete")?;
    }
    Ok(())
}
// Validate all final destinations before retiring any previous version.
pub(super) fn commit(d: &mut Drive, items: &[(Record, [u8; 32])]) -> Result<usize> {
    for (r, h) in items {
        ensure!(
            d.checksum(&r.original)? == *h,
            "Final file changed. Recovery retained."
        );
    }
    if keep_successful() || !d.verified_service {
        return Ok(0);
    }
    for (r, _) in items {
        purge(d, r).context("Install verified. Inspect Recovery before retrying cleanup")?;
    }
    Ok(items.len())
}
fn list(d: &mut Drive) -> Result<Vec<Record>> {
    let mut rows = vec![];
    if !d.list("/")?.iter().any(|e| e.dir && e.name == "Orbit")
        || !d
            .list("/Orbit")?
            .iter()
            .any(|e| e.dir && e.name == "Recovery")
    {
        return Ok(rows);
    }
    for e in d.list(ROOT)? {
        if !e.dir || !GROUPS.contains(&e.name.as_str()) {
            continue;
        }
        for item in d.list(&format!("{ROOT}/{}", e.name))? {
            let path = format!("{ROOT}/{}/{}", e.name, item.name);
            if item.dir {
                continue;
            }
            let Some(id) = object(&path) else {
                continue;
            };
            let row = read_meta(d, &path, item.size).unwrap_or_else(|_| Record {
                id: id.into(),
                path: path.clone(),
                bytes: item.size,
                reason: "Missing or invalid metadata".into(),
                ..Default::default()
            });
            rows.push(row);
        }
    }
    rows.sort_by_key(|r| std::cmp::Reverse(r.created));
    Ok(rows)
}
pub(super) fn handle(d: &mut Drive, cmd: &Value) -> Result<Vec<u8>> {
    let action = cmd["action"].as_str().context("Missing action")?;
    if action == "recovery_list" {
        return Ok(serde_json::to_vec(&list(d)?)?);
    }
    let path = cmd["path"].as_str().context("Missing path")?;
    let id = object(path).context("Invalid recovery object")?;
    let size = d.file_size(path)?;
    let h = d.checksum(path)?;
    let mut r = read_meta(d, path, size).unwrap_or_else(|_| Record {
        id: id.into(),
        path: path.into(),
        bytes: size,
        ..Default::default()
    });
    if !r.sha256.is_empty() {
        ensure!(digest(&r.sha256)? == h, "Backup differs from its record");
    }
    if action == "recovery_verify" {
        return Ok(serde_json::to_vec(&hex(&h))?);
    }
    ensure!(
        cmd["hash"].as_str() == Some(hex(&h).as_str()),
        "Recheck the backup before continuing"
    );
    r.sha256 = hex(&h);
    match action {
        "recovery_delete" => purge(d, &r)?,
        "recovery_restore" => {
            let dest = cmd["to"].as_str().context("Missing restore location")?;
            ensure!(
                drive::valid(dest)
                    && dest != "/"
                    && !dest.to_lowercase().starts_with("/orbit/recovery/"),
                "Choose an unused path outside Recovery"
            );
            // Retain the backup if upload or readback fails.
            let tmp = tempfile::tempdir()?;
            let file = tmp.path().join("payload");
            d.get(path, &file)?;
            ensure!(
                super::agent::hash(&file)? == hex(&h),
                "Staging verification failed"
            );
            d.put(&file, dest)?;
            ensure!(d.checksum(dest)? == h, "Restore failed verification");
        }
        _ => bail!("Unsupported recovery operation"),
    }
    Ok(b"null".to_vec())
}
pub(crate) fn request(token: &str, cmd: Value) -> Result<Value> {
    Ok(serde_json::from_slice(&desktop::call(
        token,
        "_desktop_files",
        cmd,
    )?)?)
}
pub(crate) fn export(token: &str, row: &Record, out: &std::path::Path) -> Result<()> {
    ensure!(object(&row.path).is_some(), "Invalid recovery object");
    let dir = tempfile::tempdir_in(out.parent().context("Pick a folder")?)?;
    let temp = dir.path().join("backup");
    browser::download(token, &row.path, false, &temp, |_, _| {})?;
    ensure!(
        agent::hash(&temp)? == row.sha256,
        "Export verification failed"
    );
    std::fs::hard_link(temp, out)
        .context("Cannot create verified export. Choose an unused local filename")?;
    Ok(())
}
#[test]
fn strict_recovery_paths() {
    for p in [
        "/Orbit/Recovery/Transfers/0011223344556677.bak",
        "/Orbit/Recovery/Plugins/abcdef6789123456.bak",
    ] {
        assert!(object(p).is_some());
    }
    for p in [
        "/switch/0011223344556677.bak",
        "/Orbit/Recovery/Transfers/../0011223344556677.bak",
        "/Orbit/Recovery/Applications/file.bak",
        "/Orbit/Recovery/Records/0011223344556677.json",
    ] {
        assert!(object(p).is_none());
    }
}
