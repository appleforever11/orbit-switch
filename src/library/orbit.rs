//! Homebrew is the only library consumer of the existing Dockless receiver.
//! A Folder.local path for Fs::Orbit denotes a virtual path on the console.
//! Never pass that path to std::fs or retain a handle across attachments.
use super::*;
use crate::dockless::Homebrew;
use manage::{Action, Change, digest};
use package::Job;

pub(super) const MAX_NRO_BYTES: u64 = 256 * 1024 * 1024;
pub(super) const UNSUPPORTED: &str = "Use a mounted card or MTP for this operation.";

pub(super) fn target(relative: &str) -> bool {
    let Some((root, rest)) = relative.split_once('/') else {
        return false;
    };
    matches!(root, "switch" | "config")
        && rest.split('/').all(allowed_name)
        && !rest.to_ascii_lowercase().ends_with(".nso")
        && relative.len() < 768
}

pub(super) fn authorize(task: &Task, source: &Source, drive: Option<&Drive>) -> Result<()> {
    if let Some(d) = drive {
        ensure!(
            &d.source == source && d.is_sd(),
            "The Orbit USB connection changed. Rescan the card."
        );
    }
    let valid_release = |c: &Change| {
        matches!(&c.action,Action::Release(pkg) if pkg.available() && pkg.downloadable())
            && c.current.as_ref().is_none_or(|a| a.checksum.is_some())
            && c.target().strip_prefix('/').is_some_and(target)
    };
    let allowed = match task {
        Task::Probe | Task::Inventory(_) => true,
        Task::Manage(changes, ..) => !changes.is_empty() && changes.iter().all(valid_release),
        Task::Package(Job::Release(change)) => valid_release(change),
        Task::Package(Job::Component(pkg)) => {
            pkg.available()
                && !pkg.components().is_empty()
                && pkg.components().iter().all(|(_, dest)| target(dest))
        }
        Task::Package(Job::Apply(plan)) => {
            plan.includes_main()
                && plan
                    .rows
                    .iter()
                    .all(|row| row.new.is_some() && target(&row.path))
        }
        _ => false,
    };
    ensure!(allowed, "{UNSUPPORTED}");
    if !matches!(task, Task::Probe | Task::Inventory(_)) {
        ensure!(
            drive.is_some_and(|d| d.writable),
            "Scan the writable Orbit USB card first."
        );
    }
    Ok(())
}

pub(super) fn path(dir: &Folder, name: &str) -> Result<String> {
    ensure!(allowed_name(name), "Invalid USB filename");
    let value = dir.local.join(name);
    let value = value.to_str().context("Invalid USB path")?;
    ensure!(
        value.starts_with('/') && value.len() <= 768,
        "Invalid USB path"
    );
    Ok(value.to_owned())
}

pub(super) fn swap(
    link: &Homebrew,
    dir: &Folder,
    name: &str,
    old: Option<&Entry>,
    original_hash: Option<String>,
    upload: Upload,
    p: &Progress<'_>,
) -> Result<()> {
    ensure!(
        old.is_some() == original_hash.is_some(),
        "Missing checksum for original file"
    );
    let dest = path(dir, name)?;
    let token = getrandom::u64().map_err(|_| anyhow::anyhow!("Could not create staging name"))?;
    let staged = path(dir, &format!("orbit-{token:x}.part"))?;
    let previous = path(dir, &format!("orbit-{token:x}.old"))?;
    // Materialize from the same validated open handle used by local installs.
    let local = tempfile::tempdir()?;
    let src = local.path().join("payload");
    upload.write_new(&src, p)?;
    let expected = digest(&src)?;
    let size = src.metadata()?.len();
    p.check()?;
    (p.update)(format!("Sending {name} through Orbit"));
    link.put(&src, &staged).with_context(|| {
        format!("Could not confirm upload of {staged}. Rescan before retrying.")
    })?;
    let before_commit = (|| -> Result<()> {
        p.check()?;
        (p.update)(format!("Verifying staged {name}"));
        ensure!(
            link.checksum(&staged, size, meter(p, "Verifying staged file", size))? == expected,
            "Staged file failed verification"
        );
        p.check()?;
        if let Some(original) = &original_hash {
            // The companion compares the current file with the verified backup
            // immediately before moving it to a fresh name.
            link.archive(&dest,&previous,original).with_context(||format!("Original changed or USB interrupted. Check {dest} and {previous} before retrying."))?;
        }
        Ok(())
    })();
    if let Err(error) = before_commit {
        if link.recover(&staged).is_err() {
            return Err(error.context(format!("Could not confirm staging cleanup at {staged}.")));
        }
        return Err(error);
    }
    // Do not interrupt the commit or a rollback once the old name moved.
    // Each move is no-clobber. If the response was lost, never assume that
    // a new file under the final name is ours to remove.
    if let Err(error) = link.archive(&staged, &dest, &expected) {
        if let Some(original) = &original_hash {
            if let Err(restore) = link.archive(&previous, &dest, original) {
                return Err(error.context(format!("Could not confirm restoration ({restore}). Check {dest}, {previous} and {staged} before retrying.")));
            }
        }
        if link.recover(&staged).is_err() {
            return Err(error.context(format!("Check {dest} and {staged} before retrying.")));
        }
        return Err(error.context("Could not finish the USB transfer. Rescan the card."));
    }
    // The caller reads and hashes the final file before reporting success.
    // The receiver keeps the previous file until the complete job succeeds.
    if let Some(hash)=original_hash {
        link.defer_cleanup(&previous,&dest,&hash,&expected).with_context(|| {
            format!("Updated {name}. Check the previous file at {previous} and in Orbit recovery.")
        })?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn paths_and_source_are_scoped() {
        assert!(target("switch/my app/my app.nro"));
        assert!(target("config/example/icon.jpg"));
        for bad in [
            "",
            "switch",
            "/switch/app.nro",
            "switch/../game.nro",
            "config//file",
            "switch/file.keys",
            "kaihen/plugins/test.nso",
            "Nintendo/save",
            "switch/file.nso",
        ] {
            assert!(!target(bad), "{bad}");
        }
        let a = Source::Orbit("secret".into());
        assert!(!format!("{a:?}").contains("secret"));
        assert!(authorize(&Task::Probe, &a, None).is_ok());
        assert!(authorize(&Task::List(vec![]), &a, None).is_err());
        let d = Drive {
            source: Source::Orbit("other".into()),
            id: 0,
            title: "microSD".into(),
            capacity: 0,
            free: 0,
            writable: true,
        };
        assert!(authorize(&Task::Inventory(vec![]), &a, Some(&d)).is_err());
    }
}
