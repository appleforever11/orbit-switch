// Explicitly opt-in. Only a newly created, randomly named child of /switch
// is ever passed to the update planner. No real installed app is a target.
use super::*;
use crate::store::updates::plan;

#[test]
#[ignore = "Writes and removes isolated Switch 2 update fixtures"]
fn physical_quick_updates() -> Result<()> {
    ensure!(
        std::env::var("ORBIT_QA_WRITE").as_deref() == Ok("isolated"),
        "Explicit QA opt-in required"
    );
    let cancel = Cancel::default();
    let p = Progress {
        cancel: &cancel,
        update: &|_| {},
    };
    let packages: Vec<_> = crate::homebrew::bundled()
        .into_iter()
        .filter(|pkg| matches!(pkg.id(), "akira" | "brewstore" | "ouncemtp"))
        .collect();
    ensure!(packages.len() == 3, "Expected three standalone packages");
    let tmp = tempfile::tempdir()?;
    let mut allowed = Vec::new();
    let mut files = vec![];
    for pkg in &packages {
        let name = format!("{}.nro", pkg.id());
        let local = tmp.path().join(&name);
        let mut bytes = vec![0; 256 + 56 + crate::homebrew::CONTROL_LEN];
        bytes[16..20].copy_from_slice(b"NRO0");
        bytes[24..28].copy_from_slice(&256u32.to_le_bytes());
        let asset = &mut bytes[256..];
        asset[..4].copy_from_slice(b"ASET");
        asset[24..32].copy_from_slice(&56u64.to_le_bytes());
        asset[32..40].copy_from_slice(&(crate::homebrew::CONTROL_LEN as u64).to_le_bytes());
        asset[56..56 + pkg.title.len()].copy_from_slice(pkg.title.as_bytes());
        asset[56 + 0x3060..56 + 0x3065].copy_from_slice(b"0.0.1");
        fs::write(&local, bytes)?;
        allowed.push((name.clone(), manage::digest(&local)?));
        allowed.push((name, manage::digest(pkg.download(&p)?.path())?));
        files.push(local);
    }
    println!("Verified three downloads");
    let sources: Vec<_> = discover()?
        .into_iter()
        .filter(|s| matches!(s,Source::Usb{product,..} if product=="Nintendo Switch 2"))
        .collect();
    let [src @ Source::Usb { location, .. }] = sources.as_slice() else {
        bail!("Connect one Switch 2")
    };
    let Output::Drives(drives) = perform(src.clone(), None, Task::Probe, &p)? else {
        bail!("No drives")
    };
    let mut cards = drives.into_iter().filter(Drive::is_sd);
    let drive = cards.next().context("No card")?;
    ensure!(
        cards.next().is_none() && drive.writable && drive.free > 256 * 1024 * 1024,
        "Need writable card"
    );
    let folder = format!(
        "OrbitQA-{:016x}",
        getrandom::u64().map_err(|_| anyhow::anyhow!("No randomness"))?
    );
    let path = vec!["switch".to_owned(), folder.clone()];
    let prefix = format!("/switch/{folder}/");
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
                let s = stores
                    .iter()
                    .find(|s| s.id().0 == drive.id && s.info().total_capacity == drive.capacity)
                    .context("Card changed")?;
                let fs = Fs::Remote(s);
                let root = resolve(&fs, &path[..1]).await?;
                ensure!(
                    root.parent.is_some()
                        && !s
                            .list_objects(root.parent)
                            .await?
                            .iter()
                            .any(|o| o.filename.eq_ignore_ascii_case(&folder)),
                    "Name conflict"
                );
                let handle = s.create_folder(root.parent, &folder).await?;
                println!("Temporary folder {prefix}");
                let work = async {
                    ensure!(
                        resolve(&fs, &path).await?.parent == Some(handle),
                        "Wrong folder"
                    );
                    queue::send(
                        &fs,
                        &drive,
                        queue::Batch {
                            files,
                            path: path.clone(),
                            ..Default::default()
                        },
                        &p,
                    )
                    .await?;
                    for step in 0..=2 {
                        let dir = resolve(&fs, &path).await?;
                        ensure!(dir.parent == Some(handle), "Folder changed");
                        let mut apps = inventory::scan(&fs, dir, &packages, &p).await?;
                        ensure!(apps.len() == 3, "Expected exactly three test apps");
                        for app in &mut apps {
                            let name = app
                                .path
                                .strip_prefix("/switch/")
                                .context("Path outside test")?;
                            ensure!(
                                !name.contains('/')
                                    && allowed.contains(&(
                                        name.into(),
                                        app.checksum.clone().context("No digest")?
                                    )),
                                "Unexpected fixture"
                            );
                            app.path = format!("{prefix}{name}");
                        }
                        let single = format!("{prefix}brewstore.nro");
                        let task = plan(
                            &packages,
                            &apps,
                            (step == 0).then_some(single.as_str()),
                            true,
                        );
                        if step == 2 {
                            ensure!(
                                task.is_none()
                                    && apps.iter().all(|a| packages
                                        .iter()
                                        .any(|pkg| pkg.status(a) == "Up to date")),
                                "Rescan differs"
                            );
                            println!("Rescan confirmed all three checksums");
                            break;
                        }
                        let Some(Task::Manage(mut changes, true, count)) = task else {
                            bail!("No quick updates")
                        };
                        ensure!(
                            changes.len() == step + 1
                                && changes.iter().all(|c| c.target().starts_with(&prefix)),
                            "Unexpected targets"
                        );
                        manage::prepare(&mut changes, &p).await?;
                        manage::run(&fs, &drive, &changes, tmp.path(), &count, &p).await?;
                        ensure!(
                            count.load(std::sync::atomic::Ordering::Acquire) == step + 1,
                            "Missing verification"
                        );
                        println!(
                            "{} verified {} app(s)",
                            if step == 0 { "Update" } else { "Update All" },
                            step + 1
                        );
                    }
                    ensure!(manage::history(tmp.path())?.len() == 3, "Missing backups");
                    Ok::<(), anyhow::Error>(())
                }
                .await;
                if let Err(e) = &work {
                    println!("Update failed: {e:#}");
                }
                let dir = resolve(&fs, &path).await?;
                ensure!(dir.parent == Some(handle), "Folder changed");
                for entry in list(&fs, &dir).await? {
                    let sum = inventory::checksum(&fs, &dir, &entry, &p).await?;
                    ensure!(
                        allowed.contains(&(entry.name.clone(), sum)),
                        "Unexpected file, preserving"
                    );
                    manage::remove(&fs, &dir, &entry).await?;
                }
                ensure!(
                    s.list_objects(Some(handle)).await?.is_empty(),
                    "Unexpected contents"
                );
                s.delete(handle).await?;
                ensure!(
                    !s.list_objects(root.parent)
                        .await?
                        .iter()
                        .any(|o| o.filename == folder),
                    "Check cleanup"
                );
                println!("Verified test directory removed");
                work
            }
            .await;
            device.close().await?;
            result
        })
}
