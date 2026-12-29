//! Staged file review shared by releases, migration, settings restore and recovery.
use super::*;
use crate::homebrew::Package;
use manage::{Action, Change, digest};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, HashSet};

#[derive(Clone, Debug)]
pub enum Job {
    Component(Box<Package>),
    Uninstall(String),
    Release(Box<Change>),
    Migration(PathBuf),
    Settings(PathBuf),
    Undo(PathBuf),
    Review(Box<Plan>),
    Apply(Box<Plan>),
}
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Row {
    pub path: String,
    pub old: Option<String>,
    pub new: Option<String>,
    pub size: u64,
    #[serde(skip)]
    pub selected: bool,
    #[serde(skip)]
    pub locked: bool,
}
#[derive(Debug, Clone)]
pub struct Plan {
    pub label: String,
    pub rows: Vec<Row>,
    pub skipped: Vec<String>,
    pub keep: bool,
    stage: Arc<tempfile::TempDir>,
    primary: Option<(String, Option<String>)>,
    undo: bool,
    drive: Option<Drive>,
}
fn receipt(d: &Drive, path: &str) -> PathBuf {
    use sha2::{Digest, Sha256};
    // Combo does not expose a card serial or geometry. Scope receipts to a
    // single attachment so a second card never inherits asset overwrite rights.
    let id = match &d.source {
        Source::Orbit(token) => Sha256::digest(format!("orbit/{token}/{path}").as_bytes()),
        _ => Sha256::digest(format!("{:?}/{}/{}/{}", d.source, d.id, d.capacity, path).as_bytes()),
    };
    crate::config()
        .with_file_name("Package Receipts")
        .join(format!("{id:x}.json"))
}
pub fn managed(d: &Drive, path: &str) -> bool {
    receipt(d, path.trim_start_matches('/')).is_file()
}
fn read_receipt(path: &Path) -> Result<BTreeMap<String, String>> {
    if !path.try_exists()? {
        return Ok(BTreeMap::new());
    }
    Ok(serde_json::from_reader(fs::File::open(path)?)?)
}
fn record(plan: &Plan) -> Result<()> {
    let (Some(d), Some((main, _))) = (&plan.drive, &plan.primary) else {
        return Ok(());
    };
    let file = receipt(d, main);
    let mut owned = read_receipt(&file)?;
    for row in &plan.rows {
        if row.selected
            && !row.locked
            && let Some(sum) = &row.new
            && (row.path == *main
                || (!personal(&row.path)
                    && (row.old.is_none() || owned.get(&row.path) == row.old.as_ref())))
        {
            owned.insert(row.path.clone(), sum.clone());
        }
    }
    let Some(row) = plan.rows.iter().find(|r| r.path == *main) else {
        return Ok(());
    };
    if !row.selected && row.old != row.new {
        return Ok(());
    }
    if let Some(sum) = &row.new {
        owned.insert(main.clone(), sum.clone());
    }
    write_receipt(&file, &owned)
}
fn write_receipt(file: &Path, owned: &BTreeMap<String, String>) -> Result<()> {
    let dir = file.parent().unwrap();
    fs::create_dir_all(dir)?;
    let tmp = tempfile::NamedTempFile::new_in(dir)?;
    serde_json::to_writer(&tmp, owned)?;
    tmp.persist(file)?;
    Ok(())
}

/// A verified NRO-only update can carry forward existing file ownership.
/// Never adopt a missing receipt or assets associated with another build.
pub(super) fn refresh_main_receipt(
    drive: &Drive,
    target: &str,
    old: &str,
    new: &str,
) -> Result<()> {
    let main = target
        .strip_prefix('/')
        .context("Expected an absolute app path")?;
    ensure!(
        valid(main) && main.starts_with("switch/") && main.to_ascii_lowercase().ends_with(".nro"),
        "Invalid application path"
    );
    let file = receipt(drive, main);
    let mut owned = read_receipt(&file)?;
    if old == new || owned.get(main).map(String::as_str) != Some(old) {
        return Ok(());
    }
    owned.insert(main.to_owned(), new.to_owned());
    write_receipt(&file, &owned)
}
pub fn vault() -> PathBuf {
    crate::config().with_file_name("Package Recovery")
}
pub fn records() -> Vec<PathBuf> {
    let mut paths = fs::read_dir(vault())
        .into_iter()
        .flatten()
        .flatten()
        .filter(|e| {
            e.file_type().is_ok_and(|t| t.is_dir()) && e.path().join("changes.json").is_file()
        })
        .map(|e| e.path())
        .collect::<Vec<_>>();
    paths.sort_by_key(|f| std::cmp::Reverse(f.metadata().and_then(|m| m.modified()).ok()));
    paths
}
fn valid(path: &str) -> bool {
    if matches!(
        path,
        "hbmenu.nro"
            | "kaihen/lib/libdrako3d.so.1"
            | "kaihen/lib/libSDL3.so.0"
            | "kaihen/plugins/ftpd.nso"
            | "kaihen/plugins/ouncerpc.nso"
            | "kaihen/plugins/kai-menu-music.nso"
    ) {
        return true;
    }
    let mut names = path.split('/');
    matches!(
        names.next(),
        Some("switch" | "config" | "JKSV" | "Checkpoint" | "retroarch" | "mkxp" | "zeton")
    ) && path.contains('/')
        && path.split('/').count() <= 60
        && path.split('/').all(allowed_name)
}
fn personal(path: &str) -> bool {
    let lower = path.to_ascii_lowercase();
    lower.starts_with("config/")
        || lower.split('/').any(|v| {
            matches!(
                v,
                "save"
                    | "saves"
                    | "savedata"
                    | "userdata"
                    | "profiles"
                    | "config"
                    | "settings"
                    | "states"
                    | "screenshots"
                    | "logs"
                    | "cache"
                    | "games"
                    | "roms"
            )
        })
        || matches!(
            lower.rsplit('.').next(),
            Some(
                "ini"
                    | "cfg"
                    | "json"
                    | "toml"
                    | "yaml"
                    | "yml"
                    | "conf"
                    | "xml"
                    | "sav"
                    | "srm"
                    | "db"
                    | "sqlite"
                    | "log"
                    | "state"
            )
        )
}
fn bundled(id: &str, member: &str, target: &str, name: &str) -> Option<String> {
    if name == member {
        return Some(target.into());
    }
    let (parent, _) = target.rsplit_once('/')?;
    let prefix = member
        .rsplit_once('/')
        .map_or("", |(dir, _)| &member[..=dir.len()]);
    let root = member.rsplit_once("switch/").map_or("", |(r, _)| r);
    if id == "sphaira" && name.starts_with("config/sphaira/") {
        return Some(name.into());
    }
    let relative = name.strip_prefix(root)?;
    let extra = match id {
        "balatro-switch2" => "switch/balatro/",
        "halflife-switch2" => "switch/xash3d/",
        "kodi-ns2" => "switch/kodi/",
        "perfectdark-switch2" => "switch/pd/",
        "vicecity-switch2" => "switch/gtavc/",
        "supermariowar" => "switch/data/",
        "retroarch" => "retroarch/",
        "mkxp-z-nx2" => "mkxp/",
        "zeton" => "zeton/",
        "sphaira" => "config/sphaira/",
        _ => "",
    };
    if !extra.is_empty() && relative.starts_with(extra) {
        return Some(relative.into());
    }
    if parent == "switch" {
        return None;
    }
    let rel = name.strip_prefix(prefix)?;
    let lower = rel.to_ascii_lowercase();
    if lower.ends_with(".nro") && id != "bo2-requiem-nx" {
        return None;
    }
    if matches!(
        lower.split('/').next(),
        Some(
            "pc" | "tools"
                | "drivers"
                | "windows"
                | "macos"
                | "linux"
                | "__macosx"
                | "nx"
                | "nx2"
                | "switch"
                | "atmosphere"
        )
    ) || matches!(
        lower.rsplit('.').next(),
        Some(
            "exe"
                | "bat"
                | "cmd"
                | "ps1"
                | "sh"
                | "py"
                | "dmg"
                | "pkg"
                | "nsp"
                | "kip"
                | "sys"
                | "nso"
        )
    ) {
        return None;
    }
    Some(format!("{parent}/{rel}"))
}
impl Plan {
    fn new(label: String) -> Result<Self> {
        Ok(Self {
            label,
            rows: vec![],
            skipped: vec![],
            keep: true,
            stage: Arc::new(tempfile::tempdir()?),
            primary: None,
            undo: false,
            drive: None,
        })
    }
    fn add(
        &mut self,
        path: String,
        mut reader: impl Read,
        expected: Option<&str>,
        p: &Progress<'_>,
    ) -> Result<()> {
        ensure!(valid(&path), "Unsafe package path {path}");
        let file = self.stage.path().join(&path);
        fs::create_dir_all(file.parent().unwrap())?;
        let mut out = fs::File::create_new(&file)?;
        let mut buf = vec![0u8; 128 * 1024];
        loop {
            p.check()?;
            let n = reader.read(&mut buf)?;
            if n == 0 {
                break;
            }
            out.write_all(&buf[..n])?;
        }
        let size = out.metadata()?.len();
        drop(out);
        if path.to_ascii_lowercase().ends_with(".nro") {
            Upload::homebrew(&file)?;
        }
        let sum = digest(&file)?;
        ensure!(
            expected.is_none_or(|s| s == sum),
            "Checksum mismatch for {path}"
        );
        self.rows.push(Row {
            path,
            old: None,
            new: Some(sum),
            size,
            selected: true,
            locked: false,
        });
        Ok(())
    }
    // Pinned archives only. Never ask tar to write into a directory.
    fn tar(
        &mut self,
        pkg: &Package,
        file: &tempfile::NamedTempFile,
        p: &Progress<'_>,
    ) -> Result<()> {
        let (member, target) = pkg.components()[0];
        let list = std::process::Command::new("/usr/bin/tar")
            .arg("-tf")
            .arg(file.path())
            .output()?;
        ensure!(list.status.success(), "Could not list archive");
        let mut seen = HashSet::new();
        for name in std::str::from_utf8(&list.stdout)?
            .lines()
            .filter(|n| !n.ends_with('/'))
        {
            p.check()?;
            ensure!(
                seen.insert(name)
                    && name.split('/').all(allowed_name)
                    && !name.contains(['*', '?', '[']),
                "Unsafe tar entry"
            );
            let dest = if name == member {
                target.to_owned()
            } else if pkg.id() == "revc"
                && name.starts_with("reVC-oal-switch/")
                && !name.ends_with(".elf")
            {
                format!("switch/reVC/{}", name.split_once('/').unwrap().1)
            } else {
                self.skipped.push(name.into());
                continue;
            };
            let out = tempfile::tempfile()?;
            let status = std::process::Command::new("/usr/bin/tar")
                .arg("-xOf")
                .arg(file.path())
                .arg("--")
                .arg(name)
                .stdout(out.try_clone()?)
                .status()?;
            ensure!(status.success(), "Cannot read {name}");
            use std::io::Seek;
            let mut input = out;
            input.rewind()?;
            self.add(dest, input, None, p)?;
        }
        ensure!(seen.contains(member), "Missing executable");
        Ok(())
    }
    fn assets(&mut self, pkg: &Package, target: &str, p: &Progress<'_>) -> Result<()> {
        let mut zip = zip::ZipArchive::new(pkg.fetch(p)?)?;
        let member = pkg.locate(&mut zip)?;
        let mut names = HashSet::new();
        let mut space = fs2::available_space(self.stage.path())?;
        for i in 0..zip.len() {
            p.check()?;
            let mut e = zip.by_index(i)?;
            let name = e.name().to_owned();
            ensure!(
                e.enclosed_name().is_some() && !e.is_symlink() && names.insert(name.to_lowercase()),
                "Invalid, linked or duplicate archive entry {name}"
            );
            if e.is_dir() || name == member {
                continue;
            }
            if (pkg.id() == "switch2-display"
                || (pkg.id() == "engstrom"
                    && !name.starts_with("switch/engstrom/licenses/")
                    && !matches!(
                        name.as_str(),
                        "switch/engstrom/LICENSE" | "switch/engstrom/README.md"
                    )))
                && name != member
            {
                self.skipped.push(name);
                continue;
            }
            if let Some(dest) = bundled(pkg.id(), &member, target, &name).filter(|f| valid(f)) {
                let n = e.size();
                space = space
                    .checked_sub(n)
                    .context("Insufficient space to stage assets")?;
                if i % 50 == 0 {
                    (p.update)(format!("Checking {dest}"));
                }
                self.add(dest, (&mut e).take(n.saturating_add(1)), None, p)?;
                ensure!(
                    self.rows.last().unwrap().size == n,
                    "Truncated package file"
                );
            } else {
                self.skipped.push(name);
            }
        }
        Ok(())
    }
    fn import(&mut self, root: &Path, settings: bool, p: &Progress<'_>) -> Result<()> {
        if settings {
            let hashes: BTreeMap<String, String> =
                serde_json::from_reader(fs::File::open(root.join("SHA256.json"))?)?;
            for (name, sum) in hashes {
                ensure!(name.split('/').all(allowed_name), "Invalid settings path");
                let dst = if name.starts_with("config/") || name.starts_with("switch/") {
                    name.clone()
                } else {
                    format!("switch/{name}")
                };
                ensure!(
                    storage::category(&dst.to_lowercase()) == "Configuration"
                        && !dst.to_lowercase().ends_with(".nro"),
                    "Unexpected settings path {name}"
                );
                self.add(dst, regular(root, &name)?, Some(&sum), p)?;
            }
        } else {
            let mut todo = vec![String::new()];
            while let Some(dir) = todo.pop() {
                for e in fs::read_dir(root.join(&dir))? {
                    p.check()?;
                    let e = e?;
                    let Some(name) = e.file_name().to_str().map(str::to_owned) else {
                        continue;
                    };
                    let path = format!("{dir}{name}");
                    if !allowed_name(&name) || !valid(&format!("{path}/x")) {
                        self.skipped.push(path);
                        continue;
                    }
                    if e.file_type()?.is_dir() {
                        todo.push(format!("{path}/"));
                    } else if e.file_type()?.is_file() && valid(&path) {
                        self.add(path, fs::File::open(e.path())?, None, p)?;
                    } else {
                        self.skipped.push(path);
                    }
                }
            }
        }
        Ok(())
    }
}
fn regular(root: &Path, path: &str) -> Result<fs::File> {
    let mut full = root.to_owned();
    for part in path.split('/') {
        ensure!(allowed_name(part), "Unsafe recovery path");
        full.push(part);
        ensure!(!full.symlink_metadata()?.is_symlink(), "Linked backup path");
    }
    ensure!(full.is_file(), "Missing backup");
    Ok(fs::File::open(full)?)
}
pub(super) async fn prepare(job: &mut Job, source: &Source, p: &Progress<'_>) -> Result<()> {
    let plan = match job {
        Job::Component(pkg) => {
            ensure!(
                pkg.available() && !pkg.components().is_empty(),
                "Unsupported component"
            );
            let mut plan = Plan::new(format!(
                "{} {} · Check compatibility before replacing shared files",
                pkg.title, pkg.version
            ))?;
            let file = pkg.fetch(p)?;
            if matches!(pkg.id(), "nx2linux" | "revc") {
                plan.tar(pkg, &file, p)?;
            } else if let [("", dest)] = pkg.components() {
                plan.add((*dest).into(), file, Some(&pkg.asset.sha256), p)?;
            } else {
                let mut zip = zip::ZipArchive::new(file)?;
                for (member, dest) in pkg.components() {
                    let e = zip.by_name(member)?;
                    ensure!(
                        e.is_file() && !e.is_symlink() && e.enclosed_name().is_some(),
                        "Invalid component"
                    );
                    plan.add((*dest).into(), e, None, p)?;
                }
                plan.skipped.extend(
                    zip.file_names()
                        .filter(|name| !pkg.components().iter().any(|(m, _)| m == name))
                        .map(str::to_owned),
                );
            }
            for row in &plan.rows {
                if row.path.starts_with("kaihen/lib/") {
                    Upload::homebrew(&plan.stage.path().join(&row.path))?;
                }
                if row.path.ends_with(".nso") {
                    let mut head = [0; 4];
                    fs::File::open(plan.stage.path().join(&row.path))?.read_exact(&mut head)?;
                    ensure!(&head == b"NSO0", "Unknown plugin format");
                }
            }
            plan
        }
        Job::Release(c) => {
            let plan = Plan::new(c.label());
            let target = c.target().trim_start_matches('/').to_owned();
            let mut plan = plan?;
            manage::prepare(std::slice::from_mut(c.as_mut()), p).await?;
            let Action::Verified(pkg, file) = &c.action else {
                bail!("Expected verified release")
            };
            if let Some(old) = &c.current {
                ensure!(pkg.matches(old), "Unconfirmed application");
            }
            plan.primary = Some((
                target.clone(),
                c.current
                    .as_ref()
                    .map(|a| a.checksum.clone().unwrap_or_default()),
            ));
            plan.assets(pkg, &target, p)?;
            plan.add(target, fs::File::open(file.path())?, None, p)?;
            plan
        }
        Job::Migration(dir) | Job::Settings(dir) => {
            if let Source::Local(target) = source {
                ensure!(
                    !target.canonicalize()?.starts_with(dir.canonicalize()?)
                        && !dir.canonicalize()?.starts_with(target.canonicalize()?),
                    "Choose separate source and destination folders"
                );
            }
            let root = dir.clone();
            let settings = matches!(job, Job::Settings(_));
            let mut plan = Plan::new(
                if settings {
                    "Restore settings"
                } else {
                    "Migrate card data"
                }
                .into(),
            )?;
            plan.import(&root, settings, p)?;
            plan
        }
        Job::Undo(root) => {
            ensure!(
                root.parent() == Some(vault().as_path()) && !root.symlink_metadata()?.is_symlink(),
                "Unknown recovery folder"
            );
            let rows: Vec<Row> = serde_json::from_reader(regular(root, "changes.json")?)?;
            let mut plan = Plan::new("Undo file changes".into())?;
            plan.undo = true;
            for mut row in rows {
                ensure!(valid(&row.path), "Invalid recovery record");
                std::mem::swap(&mut row.old, &mut row.new);
                if let Some(sum) = &row.new {
                    plan.add(
                        row.path.clone(),
                        regular(&root.join("files"), &row.path)?,
                        Some(sum),
                        p,
                    )?;
                    plan.rows.last_mut().unwrap().old = row.old;
                } else {
                    plan.rows.push(row);
                }
            }
            plan
        }
        _ => return Ok(()),
    };
    ensure!(!plan.rows.is_empty(), "No eligible files found");
    *job = Job::Review(Box::new(plan));
    Ok(())
}

async fn lookup(fs: &Fs<'_>, path: &str, create: bool) -> Result<Option<(Folder, Option<Entry>)>> {
    ensure!(valid(path), "Invalid target");
    let path = if manage::app_root(fs).is_empty() {
        path.strip_prefix("switch/")
            .context("Select the card root for this operation")?
    } else {
        path
    };
    let (parent, name) = path.rsplit_once('/').unwrap_or(("", path));
    if let Fs::Local(root) = fs {
        let mut at = root.to_path_buf();
        for part in parent.split('/').filter(|s| !s.is_empty()) {
            at.push(part);
            match at.symlink_metadata() {
                Ok(m) => ensure!(m.is_dir(), "Linked or invalid directory {}", at.display()),
                Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
                    if create {
                        fs::create_dir(&at)?
                    } else {
                        return Ok(None);
                    }
                }
                Err(e) => return Err(e.into()),
            }
        }
        let entry = match at.join(name).symlink_metadata() {
            Ok(m) => {
                ensure!(m.is_file(), "Linked or invalid file {path}");
                Some(Entry {
                    name: name.into(),
                    size: m.len(),
                    id: None,
                    folder: false,
                })
            }
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => None,
            Err(e) => return Err(e.into()),
        };
        return Ok(Some((
            Folder {
                local: at,
                parent: None,
            },
            entry,
        )));
    }
    let mut dir = resolve(fs, &[]).await?;
    for part in parent.split('/').filter(|s| !s.is_empty()) {
        let mut entries = list(fs, &dir).await?;
        if !entries.iter().any(|e| e.name.eq_ignore_ascii_case(part)) {
            if !create {
                return Ok(None);
            }
            match fs {
                Fs::Remote(s) => {
                    s.create_folder(dir.parent, part).await?;
                }
                Fs::Orbit(link) => link.mkdir(&orbit::path(&dir, part)?)?,
                Fs::Local(_) => unreachable!(),
            }
            entries = list(fs, &dir).await?;
        }
        let mut matches = entries.iter().filter(|e| e.name.eq_ignore_ascii_case(part));
        let found = matches.next().context("Missing directory")?;
        ensure!(
            found.folder
                && (matches!(fs, Fs::Orbit(_)) || found.id.is_some())
                && matches.next().is_none(),
            "Ambiguous directory"
        );
        if matches!(fs, Fs::Orbit(_)) {
            dir.local.push(&found.name);
        }
        dir.parent = found.id;
    }
    let mut entries = list(fs, &dir)
        .await?
        .into_iter()
        .filter(|e| e.name.eq_ignore_ascii_case(name));
    let found = entries.next();
    ensure!(
        entries.next().is_none() && found.as_ref().is_none_or(|e| !e.folder && e.name == name),
        "Conflicting name {path}"
    );
    Ok(Some((dir, found)))
}
async fn current(fs: &Fs<'_>, path: &str, p: &Progress<'_>) -> Result<Option<String>> {
    if let Some((dir, Some(e))) = lookup(fs, path, false).await? {
        Ok(Some(inventory::checksum(fs, &dir, &e, p).await?))
    } else {
        Ok(None)
    }
}
async fn write(fs: &Fs<'_>, row: &Row, src: &Path, p: &Progress<'_>) -> Result<()> {
    p.check()?;
    let (dir, old) = lookup(fs, &row.path, true)
        .await?
        .context("Missing destination")?;
    let actual = if let Some(e) = &old {
        Some(inventory::checksum(fs, &dir, e, p).await?)
    } else {
        None
    };
    ensure!(
        actual == row.old,
        "Destination changed since review · {}",
        row.path
    );
    let name = row.path.rsplit('/').next().unwrap();
    if let Some(sum) = &row.new {
        let path = src.join(&row.path);
        ensure!(digest(&path)? == *sum, "Staged file changed");
        manage::swap(
            fs,
            &dir,
            name,
            old.as_ref(),
            row.old.clone(),
            Upload::open(&path)?,
            p,
        )
        .await?;
    } else {
        manage::remove(fs, &dir, old.as_ref().context("Missing original")?).await?;
    }
    ensure!(
        current(fs, &row.path, p).await? == row.new,
        "Verification failed · {}",
        row.path
    );
    Ok(())
}
async fn apply(fs: &Fs<'_>, plan: &Plan, base: &Path, p: &Progress<'_>) -> Result<String> {
    let rows = plan
        .rows
        .iter()
        .filter(|r| r.selected && !r.locked && r.new != r.old)
        .collect::<Vec<_>>();
    ensure!(!rows.is_empty(), "Nothing selected");
    if let Fs::Local(root) = fs {
        let ancestor = base
            .ancestors()
            .find(|a| a.exists())
            .context("Missing recovery destination")?;
        ensure!(
            !ancestor.canonicalize()?.starts_with(root.canonicalize()?),
            "Recovery must be outside the selected storage"
        );
    }
    fs::create_dir_all(base)?;
    let temp = tempfile::Builder::new().prefix("Orbit-").tempdir_in(base)?;
    let files = temp.path().join("files");
    fs::create_dir(&files)?;
    for (i, row) in rows.iter().enumerate() {
        p.check()?;
        (p.update)(format!("Backup {} / {} · {}", i + 1, rows.len(), row.path));
        ensure!(
            current(fs, &row.path, p).await? == row.old,
            "Changed since preview · {}",
            row.path
        );
        if let Some(sum) = &row.old {
            let (dir, e) = lookup(fs, &row.path, false)
                .await?
                .context("Missing original")?;
            let file = files.join(&row.path);
            let parent = file.parent().unwrap();
            fs::create_dir_all(parent)?;
            export(fs, &dir, e.context("Missing file")?, parent.to_owned(), p).await?;
            ensure!(digest(&file)? == *sum, "Recovery verification failed");
        }
    }
    let manifest = fs::File::create_new(temp.path().join("changes.json"))?;
    serde_json::to_writer(&manifest, &rows)?;
    manifest.sync_all()?;
    fs::write(temp.path().join("title.txt"), &plan.label)?;
    let recovery = temp.keep();
    for (i, row) in rows.iter().enumerate() {
        (p.update)(format!(
            "Verifying {} / {} · {}",
            i + 1,
            rows.len(),
            row.path
        ));
        if let Err(err) = write(fs, row, plan.stage.path(), p).await {
            let flag = Cancel::default();
            let rollback = Progress {
                cancel: &flag,
                update: p.update,
            };
            let mut restored = 0;
            for original in rows[..=i].iter().rev() {
                let mut reverse = (**original).clone();
                std::mem::swap(&mut reverse.old, &mut reverse.new);
                if current(fs, &reverse.path, &rollback)
                    .await
                    .is_ok_and(|s| s == reverse.old)
                    && write(fs, &reverse, &files, &rollback).await.is_ok()
                {
                    restored += 1;
                }
            }
            bail!(
                "{err:#} · Rolled back {restored} files. Check recovery at {}",
                recovery.display()
            )
        }
    }
    let receipt_error = record(plan).err();
    let retention = if let Some(err) = receipt_error {
        format!(
            "Receipt unavailable ({err}). Recovery retained at {}",
            recovery.display()
        )
    } else if plan.keep {
        format!("Recovery at {}", recovery.display())
    } else {
        fs::remove_dir_all(&recovery)?;
        "Temporary backup discarded".into()
    };
    Ok(format!(
        "{} · {} verified · {} unchanged or skipped · {retention}",
        plan.label,
        rows.len(),
        plan.rows.len() - rows.len() + plan.skipped.len()
    ))
}
pub(super) async fn run(fs: &Fs<'_>, drive: Drive, job: Job, p: &Progress<'_>) -> Result<Output> {
    ensure!(
        drive.writable && (matches!(fs, Fs::Local(_)) || drive.is_sd()),
        "Select a writable microSD volume"
    );
    match job {
        Job::Uninstall(target) => {
            let path = target.trim_start_matches('/');
            let owned = read_receipt(&receipt(&drive, path))?;
            let installed = current(fs, path, p).await?.context("Missing app")?;
            ensure!(
                owned.get(path) == Some(&installed),
                "App changed since installation. Use NRO-only removal."
            );
            let mut plan = Plan::new(format!("Remove managed files · {target}"))?;
            plan.undo = true;
            for (name, sum) in owned {
                ensure!(valid(&name), "Invalid receipt");
                if name != path && (personal(&name) || !name.starts_with("switch/")) {
                    continue;
                }
                let found = current(fs, &name, p).await?;
                let locked = found.as_ref() != Some(&sum);
                plan.rows.push(Row {
                    path: name,
                    old: found,
                    new: None,
                    size: 0,
                    selected: !locked,
                    locked,
                });
            }
            plan.drive = Some(drive);
            Ok(Output::Review(Box::new(plan)))
        }
        Job::Review(mut plan) => {
            if matches!(fs, Fs::Orbit(_)) {
                ensure!(
                    plan.rows
                        .iter()
                        .all(|r| orbit::target(&r.path) && r.new.is_some()),
                    "This release requires files outside the Homebrew folders. Use a mounted card or MTP."
                );
            }
            let owned = if let Some((path, Some(sha))) = &plan.primary {
                let old = read_receipt(&receipt(&drive, path))?;
                if old.get(path) == Some(sha) {
                    old
                } else {
                    BTreeMap::new()
                }
            } else {
                BTreeMap::new()
            };
            let mut names = HashSet::new();
            for row in &mut plan.rows {
                p.check()?;
                ensure!(
                    names.insert(row.path.to_lowercase()),
                    "Duplicate target {}",
                    row.path
                );
                let found = current(fs, &row.path, p).await?;
                let main = plan.primary.as_ref().filter(|(path, _)| *path == row.path);
                if let Some((_, expected)) = main {
                    ensure!(
                        expected == &found,
                        "Application changed or unchecked. Check updates and rescan."
                    );
                }
                row.locked = found == row.new
                    || (plan.undo && found != row.old)
                    || (plan.primary.is_some()
                        && found.is_some()
                        && personal(&row.path)
                        && main.is_none());
                row.selected = !row.locked
                    && (found.is_none()
                        || main.is_some()
                        || plan.undo
                        || owned.get(&row.path) == found.as_ref());
                row.old = found;
            }
            plan.drive = Some(drive);
            Ok(Output::Review(plan))
        }
        Job::Apply(plan) => {
            ensure!(
                plan.drive.as_ref().is_some_and(|d| d.id == drive.id
                    && d.source == drive.source
                    && d.capacity == drive.capacity),
                "Storage changed. Preview again."
            );
            let required = plan
                .rows
                .iter()
                .filter(|r| r.selected && !r.locked)
                .map(|r| r.size)
                .sum::<u64>();
            ensure!(
                drive.free == 0 || required <= drive.free,
                "Insufficient free space for staged writes"
            );
            Ok(Output::Saved(apply(fs, &plan, &vault(), p).await?))
        }
        _ => bail!("Missing preview"),
    }
}
impl Plan {
    // Simple installs require the named executable. Component bundles
    // can install a subset but must never clear a reminder on partial success.
    pub fn includes_main(&self) -> bool {
        self.primary.as_ref().is_none_or(|(target, _)| {
            self.rows.iter().any(|row| {
                row.path == *target && (row.old == row.new || (row.selected && !row.locked))
            })
        })
    }
    pub fn complete_selection(&self) -> bool {
        self.includes_main()
            && self
                .rows
                .iter()
                .all(|r| r.old == r.new || (r.selected && !r.locked))
    }
    pub fn store_action(&self) -> &'static str {
        match &self.primary {
            Some((_, Some(_))) => "Update",
            Some((_, None)) => "Install",
            None => "Install selected files",
        }
    }
    pub fn destination(&self) -> Option<String> {
        self.drive.as_ref().map(|d| match &d.source {
            Source::Local(path) => path.display().to_string(),
            _ => d.title.clone(),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use mtp_rs::virtual_device::{VirtualDeviceConfig, VirtualStorageConfig};
    fn receipt_drive(root: &Path) -> Drive {
        Drive {
            source: Source::Local(root.to_owned()),
            title: "microSD".into(),
            id: 0,
            capacity: 1024,
            free: 512,
            writable: true,
        }
    }

    #[test]
    fn verified_update_preserves_only_previous_asset_ownership() -> Result<()> {
        let card = tempfile::tempdir()?;
        let drive = receipt_drive(card.path());
        let main = "switch/demo/demo.nro";
        let old = "a".repeat(64);
        let new = "b".repeat(64);
        let file = receipt(&drive, main);
        let mut owned = BTreeMap::from([
            (main.to_owned(), old.clone()),
            ("switch/demo/image.png".to_owned(), old.clone()),
            ("switch/demo/font.dat".to_owned(), "c".repeat(64)),
        ]);
        write_receipt(&file, &owned)?;
        refresh_main_receipt(&drive, "/switch/demo/demo.nro", &old, &new)?;
        owned.insert(main.to_owned(), new);
        assert_eq!(read_receipt(&file)?, owned);
        Ok(())
    }

    #[test]
    fn verified_update_leaves_unmanaged_and_mismatched_receipts_alone() -> Result<()> {
        let card = tempfile::tempdir()?;
        let drive = receipt_drive(card.path());
        let target = "/switch/demo/demo.nro";
        let old = "a".repeat(64);
        let new = "b".repeat(64);
        let file = receipt(&drive, &target[1..]);
        refresh_main_receipt(&drive, target, &old, &new)?;
        assert!(!file.try_exists()?);
        let mut owned = BTreeMap::from([("switch/demo/icon.png".to_owned(), old.clone())]);
        for with_main in [false, true] {
            if with_main {
                owned.insert(target[1..].to_owned(), "c".repeat(64));
            }
            write_receipt(&file, &owned)?;
            let original = fs::read(&file)?;
            refresh_main_receipt(&drive, target, &old, &new)?;
            assert_eq!(fs::read(&file)?, original);
        }
        Ok(())
    }

    #[test]
    #[ignore = "downloads selected releases to disposable storage"]
    fn live_multifile() -> Result<()> {
        let apps = crate::homebrew::catalog()?;
        let card = tempfile::tempdir()?;
        fs::create_dir(card.path().join("switch"))?;
        let source = Source::Local(card.path().into());
        let cancel = Cancel::default();
        let p = Progress {
            cancel: &cancel,
            update: &|_| {},
        };
        for id in [
            "sharebridge",
            "melonds-switch2",
            "sphaira",
            "kaijisho",
            "switch2-display",
        ] {
            let pkg = apps.iter().find(|a| a.id() == id).unwrap().clone();
            let task = Task::Package(Job::Release(Box::new(Change {
                current: None,
                action: Action::Release(pkg.clone()),
            })));
            let Output::Review(mut plan) = perform(source.clone(), None, task, &p)? else {
                bail!("Missing preview")
            };
            println!(
                "{id} · {} staged · {} excluded",
                plan.rows.len(),
                plan.skipped.len()
            );
            assert!(
                !card
                    .path()
                    .join(pkg.destination().trim_start_matches('/'))
                    .exists()
            );
            if id == "kaijisho" || id == "melonds-switch2" {
                assert!(plan.rows.len() > 1);
            }
            assert!(
                plan.rows
                    .iter()
                    .all(|r| !r.path.contains("drivers/") && !r.path.ends_with(".exe"))
            );
            plan.keep = false;
            perform(source.clone(), None, Task::Package(Job::Apply(plan)), &p)?;
            assert!(
                card.path()
                    .join(pkg.destination().trim_start_matches('/'))
                    .exists()
            );
            assert!(crate::homebrew::offline()?.iter().any(|a| a.id() == id));
        }
        let target = apps
            .iter()
            .find(|a| a.id() == "kaijisho")
            .unwrap()
            .destination();
        let Output::Review(plan) = perform(
            source.clone(),
            None,
            Task::Package(Job::Uninstall(target.clone())),
            &p,
        )?
        else {
            panic!()
        };
        assert!(plan.rows.iter().filter(|r| r.selected).count() > 1);
        perform(source, None, Task::Package(Job::Apply(plan)), &p)?;
        assert!(!card.path().join(target.trim_start_matches('/')).exists());
        Ok(())
    }
    #[test]
    fn migration_settings_and_undo() -> Result<()> {
        let from = tempfile::tempdir()?;
        let card = tempfile::tempdir()?;
        fs::create_dir_all(from.path().join("switch/demo"))?;
        fs::create_dir_all(card.path().join("switch/demo"))?;
        let ini = "switch/demo/hello.ini";
        fs::write(from.path().join(ini), b"new")?;
        fs::write(card.path().join(ini), b"old")?;
        fs::write(from.path().join("switch/demo/added.dat"), b"add")?;
        fs::write(from.path().join("switch/secret.keys"), b"protected")?;
        fs::write(from.path().join("hbmenu.nro"), b"ignored")?;
        let cancel = Cancel::default();
        let p = Progress {
            cancel: &cancel,
            update: &|_| {},
        };
        let run = |job| {
            perform(
                Source::Local(card.path().into()),
                None,
                Task::Package(job),
                &p,
            )
        };
        let Output::Review(mut plan) = run(Job::Migration(from.path().into()))? else {
            panic!()
        };
        assert_eq!(plan.rows.len(), 2);
        assert!(!plan.rows.iter().find(|r| r.path == ini).unwrap().selected);
        for r in &mut plan.rows {
            r.selected = true;
        }
        run(Job::Apply(plan))?;
        assert_eq!(fs::read(card.path().join(ini))?, b"new");
        let Output::Review(mut undo) = run(Job::Undo(records()[0].clone()))? else {
            panic!()
        };
        undo.keep = false;
        run(Job::Apply(undo))?;
        assert_eq!(fs::read(card.path().join(ini))?, b"old");
        assert!(!card.path().join("switch/demo/added.dat").exists());
        let sums = BTreeMap::from([(ini, digest(&from.path().join(ini))?)]);
        fs::write(from.path().join("SHA256.json"), serde_json::to_vec(&sums)?)?;
        let Output::Review(mut plan) = run(Job::Settings(from.path().into()))? else {
            panic!()
        };
        plan.rows[0].selected = true;
        plan.keep = false;
        run(Job::Apply(plan))?;
        assert_eq!(fs::read(card.path().join(ini))?, b"new");
        fs::write(from.path().join(ini), b"corrupt")?;
        assert!(run(Job::Settings(from.path().into())).is_err());
        Ok(())
    }
    #[test]
    fn multi_file_rollback_and_conflicts() -> Result<()> {
        for remote in [false, true] {
            let card = tempfile::tempdir()?;
            let base = tempfile::tempdir()?;
            let root = card.path();
            fs::create_dir_all(root.join("switch/demo"))?;
            let first = "switch/demo/one.dat";
            let second = "switch/demo/new.dat";
            let ini = "switch/demo/settings.ini";
            fs::write(root.join(first), b"old")?;
            fs::write(root.join(ini), b"user")?;
            let cancel = Cancel::default();
            let p = Progress {
                cancel: &cancel,
                update: &|_| {},
            };
            let drive = Drive {
                source: Source::Local(root.into()),
                title: "microSD".into(),
                id: 0,
                capacity: 1 << 29,
                free: 1 << 28,
                writable: true,
            };
            let mut plan = Plan::new("Test".into())?;
            plan.primary = Some((second.into(), None));
            for path in [first, second, ini] {
                plan.add(path.into(), &b"xyz"[..], None, &p)?;
            }
            tokio::runtime::Builder::new_current_thread()
                .enable_all()
                .build()?
                .block_on(async {
                    let stores;
                    let device;
                    let target = if remote {
                        device = MtpDevice::builder()
                            .open_virtual(VirtualDeviceConfig {
                                storages: vec![VirtualStorageConfig {
                                    description: "microSD".into(),
                                    capacity: 1 << 29,
                                    read_only: false,
                                    backing_dir: root.to_owned(),
                                }],
                                watch_backing_dirs: false,
                                ..Default::default()
                            })
                            .await?;
                        stores = device.storages().await?;
                        Fs::Remote(&stores[0])
                    } else {
                        Fs::Local(root)
                    };
                    let Output::Review(mut review) =
                        run(&target, drive, Job::Review(Box::new(plan)), &p).await?
                    else {
                        panic!()
                    };
                    assert!(review.rows[2].locked);
                    review.rows[0].selected = true;
                    fs::write(review.stage.path().join(second), b"bad")?;
                    let err = apply(&target, &review, base.path(), &p).await.unwrap_err();
                    assert!(err.to_string().contains("Rolled back 1"), "{err:#}");
                    assert_eq!(fs::read(root.join(first))?, b"old");
                    fs::write(review.stage.path().join(second), b"xyz")?;
                    apply(&target, &review, base.path(), &p).await?;
                    assert_eq!(fs::read(root.join(first))?, b"xyz");
                    assert_eq!(fs::read(root.join(second))?, b"xyz");
                    assert_eq!(fs::read(root.join(ini))?, b"user");
                    assert!(apply(&target, &review, base.path(), &p).await.is_err());
                    Ok::<_, anyhow::Error>(())
                })?;
        }
        Ok(())
    }
    #[test]
    fn restricted_paths() {
        for path in [
            "switch/../bad",
            "switch/.link/a",
            "config/secret.keys",
            "system/test",
            "switch/a\\b",
            "system.nro",
        ] {
            assert!(!valid(path));
        }
        let map = |name| {
            bundled(
                "demo",
                "bundle/switch/demo/demo.nro",
                "switch/demo/demo.nro",
                name,
            )
        };
        assert_eq!(
            map("bundle/switch/demo/data/font.dat").unwrap(),
            "switch/demo/data/font.dat"
        );
        for path in [
            "drivers/one",
            "bundle/switch/other/x",
            "bundle/switch/demo/other.nro",
            "bundle/switch/demo/tools/pc.exe",
        ] {
            assert_eq!(map(path), None);
        }
    }
}
#[cfg(test)]
#[test]
#[ignore = "verifies pinned component paths on temporary storage"]
fn live_components() -> Result<()> {
    let cancel = Cancel::default();
    let p = Progress {
        cancel: &cancel,
        update: &|_| {},
    };
    let mut count = 0;
    for pkg in crate::homebrew::catalog()?
        .into_iter()
        .filter(|a| !a.components().is_empty())
    {
        let card = tempfile::tempdir()?;
        let src = Source::Local(card.path().into());
        println!("Review {}", pkg.id());
        let Output::Review(mut plan) = perform(
            src.clone(),
            None,
            Task::Package(Job::Component(Box::new(pkg.clone()))),
            &p,
        )?
        else {
            panic!()
        };
        assert!(plan.rows.len() >= pkg.components().len());
        plan.keep = false;
        perform(src, None, Task::Package(Job::Apply(plan)), &p)?;
        for (_, name) in pkg.components() {
            assert!(card.path().join(name).is_file());
        }
        count += 1;
    }
    assert_eq!(count, 9);
    Ok(())
}

#[cfg(test)]
#[test]
#[ignore = "Explicit hardware QA only. Creates and removes a unique disposable folder on microSD."]
fn physical_package_cycle() -> Result<()> {
    ensure!(
        std::env::var("ORBIT_QA_WRITE").as_deref() == Ok("isolated"),
        "Explicit test opt-in required"
    );
    let devices = discover()?
        .into_iter()
        .filter(|s| matches!(s,Source::Usb{product,..} if product=="Nintendo Switch 2"))
        .collect::<Vec<_>>();
    let [Source::Usb { location, .. }] = devices.as_slice() else {
        bail!("Select one Switch 2")
    };
    let scratch = tempfile::tempdir()?;
    let cancel = Cancel::default();
    let p = Progress {
        cancel: &cancel,
        update: &|_| {},
    };
    let folder = format!(
        "OrbitQA-{:016x}",
        getrandom::u64().map_err(|_| anyhow::anyhow!("No random token"))?
    );
    let path = format!("switch/{folder}");
    let data = format!("{path}/asset.dat");
    let config = format!("{path}/user.ini");
    let large = format!("{path}/large.bin");
    let fixture = scratch.path().join("large.bin");
    let len = 128 * 1024 * 1024 + 12345;
    crate::transfer::fixture(&fixture, len)?;
    let mut first = Plan::new("Initial".into())?;
    first.add(data.clone(), &b"original"[..], None, &p)?;
    first.add(config.clone(), &b"preserved"[..], None, &p)?;
    let mut next = Plan::new("Replacement".into())?;
    next.add(data.clone(), &b"replacement"[..], None, &p)?;
    next.add(config.clone(), &b"default"[..], None, &p)?;
    next.primary = Some((data.clone(), first.rows[0].new.clone()));
    let mut big = Plan::new("Large copy".into())?;
    big.add(large.clone(), fs::File::open(&fixture)?, None, &p)?;
    tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()?
        .block_on(async {
            let device = MtpDevice::builder()
                .timeout(Duration::from_secs(30))
                .open_by_location(*location)
                .await?;
            let result = async {
                let stores = device.storages().await?;
                let mut matches = stores.iter().filter_map(|s| {
                    let info = s.info();
                    let drive = Drive {
                        source: devices[0].clone(),
                        id: s.id().0,
                        title: info.description.clone(),
                        capacity: info.total_capacity,
                        free: info.free_space,
                        writable: info.is_writable,
                    };
                    drive.is_sd().then_some((s, drive))
                });
                let (s, d) = matches.next().context("No microSD")?;
                ensure!(
                    matches.next().is_none() && d.writable && d.free > 4 * len,
                    "Need one writable card and free space"
                );
                let fs = Fs::Remote(s);
                let root = resolve(&fs, &["switch".into()]).await?;
                ensure!(
                    root.parent.is_some()
                        && !s
                            .list_objects(root.parent)
                            .await?
                            .iter()
                            .any(|e| e.filename.eq_ignore_ascii_case(&folder)),
                    "Unexpected existing folder"
                );
                let handle = s.create_folder(root.parent, &folder).await?;
                println!(
                    "Created {path} · rename advertised {}",
                    device.supports_rename()
                );
                ensure!(
                    s.list_objects(Some(handle)).await?.is_empty(),
                    "Folder not empty"
                );
                let allowed = [&first.rows[0], &first.rows[1], &next.rows[0], &big.rows[0]]
                    .map(|r| (r.path.clone(), r.new.clone()));
                let work = async {
                    let Output::Review(plan) =
                        run(&fs, d.clone(), Job::Review(Box::new(first)), &p).await?
                    else {
                        bail!("No preview")
                    };
                    println!("{}", apply(&fs, &plan, scratch.path(), &p).await?);
                    let Output::Review(plan) =
                        run(&fs, d.clone(), Job::Review(Box::new(next)), &p).await?
                    else {
                        bail!("No update")
                    };
                    ensure!(
                        plan.rows[1].locked && !plan.rows[1].selected,
                        "Settings not protected"
                    );
                    if device.supports_rename() {
                        println!("{}", apply(&fs, &plan, scratch.path(), &p).await?);
                        let backup = fs::read_dir(scratch.path())?
                            .flatten()
                            .map(|e| e.path().join("files").join(&data))
                            .find(|a| a.is_file())
                            .context("No backup")?;
                        ensure!(fs::read(&backup)? == b"original", "Backup differs");
                        let mut restore = plan.rows[0].clone();
                        std::mem::swap(&mut restore.old, &mut restore.new);
                        let mut undo = Plan::new("Restore".into())?;
                        undo.add(
                            data.clone(),
                            fs::File::open(backup)?,
                            restore.new.as_deref(),
                            &p,
                        )?;
                        undo.rows[0].old = restore.old;
                        println!("{}", apply(&fs, &undo, scratch.path(), &p).await?);
                    }
                    ensure!(
                        current(&fs, &config, &p).await? == allowed[1].1,
                        "Settings changed"
                    );
                    println!("Starting {len} byte transfer");
                    let start = std::time::Instant::now();
                    println!("{}", apply(&fs, &big, scratch.path(), &p).await?);
                    let (dir, e) = lookup(&fs, &large, false)
                        .await?
                        .context("Missing test folder")?;
                    let out = tempfile::tempdir()?;
                    export(
                        &fs,
                        &dir,
                        e.context("Missing test file")?,
                        out.path().into(),
                        &p,
                    )
                    .await?;
                    ensure!(
                        digest(&out.path().join("large.bin"))? == digest(&fixture)?,
                        "Round trip differs"
                    );
                    println!("Round trip including SHA-256 checks {:?}", start.elapsed());
                    Ok::<(), anyhow::Error>(())
                }
                .await;
                if let Err(e) = &work {
                    println!("Work failed {e:#}");
                }
                let dir = resolve(&fs, &["switch".into(), folder.clone()]).await?;
                ensure!(dir.parent == Some(handle), "Folder changed");
                for entry in list(&fs, &dir).await? {
                    let target = format!("{path}/{}", entry.name);
                    let sum = inventory::checksum(&fs, &dir, &entry, &p).await?;
                    ensure!(
                        allowed.contains(&(target, Some(sum))),
                        "Unknown file left untouched"
                    );
                    manage::remove(&fs, &dir, &entry).await?;
                }
                ensure!(
                    s.list_objects(Some(handle)).await?.is_empty(),
                    "Unexpected files"
                );
                s.delete(handle).await?;
                ensure!(
                    !s.list_objects(root.parent)
                        .await?
                        .iter()
                        .any(|e| e.filename == folder),
                    "Check cleanup"
                );
                println!("Verified removal of {path}");
                work
            }
            .await;
            let close = device.close().await;
            result?;
            close?;
            Ok(())
        })
}
