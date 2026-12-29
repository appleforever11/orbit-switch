//! The desktop ships two builds of one app. A USB product name selects a build,
//! never the USB PID (both models use the same one) or the gallery preview.
use crate::{
    homebrew,
    library::{Drive, Source},
    model::Generation,
};
use anyhow::{Context, Result, ensure};
use std::{
    fs::File,
    io::{Read, Seek, SeekFrom},
    path::{Path, PathBuf},
};

pub const DIRECTORY: &str = "OrbitStorage";
pub const DESTINATION: &str = "/switch/OrbitStorage/OrbitStorage.nro";
pub const LEGACY: &str = "/switch/OrbitLink/OrbitLink.nro";
pub const THEMES: &str = "/switch/OrbitThemes/OrbitThemes.nro";

pub fn target(drive: &Drive, local_model: Generation) -> Option<Generation> {
    if !drive.writable {
        return None;
    }
    match &drive.source {
        Source::Local(_) => Some(local_model),
        Source::Usb { .. } if drive.is_sd() => drive.source.generation(),
        _ => None,
    }
}

pub fn filename(model: Generation) -> &'static str {
    match model {
        Generation::Switch => "Orbit-Switch1.nro",
        Generation::Two => "Orbit-Switch2.nro",
    }
}

fn resource_dir(exe: &Path) -> Option<PathBuf> {
    let dir = exe.parent()?;
    let base = dir.parent()?;
    // Never fall through from a packaged app to another copy on disk.
    Some(if dir.ends_with("Contents/MacOS") {
        base.join("Resources/Orbit")
    } else if dir.ends_with("bin") {
        base.join("share/orbit-switch/Orbit")
    } else if dir.ends_with("target/debug") || dir.ends_with("target/release") {
        base.join("companions")
    } else {
        dir.join("Orbit")
    })
}
pub fn bundled(model: Generation) -> Option<PathBuf> {
    let path = resource_dir(&std::env::current_exe().ok()?)?.join(filename(model));
    path.symlink_metadata().ok()?.is_file().then_some(path)
}

// The model marker lives in the publisher field of the first NACP entry.
// Read only the fixed header and control block, even for a very large NRO.
fn control(path: &Path) -> Result<Option<Vec<u8>>> {
    let mut f = File::open(path)?;
    let size = f.metadata()?.len();
    let mut head = [0; 128];
    f.read_exact(&mut head)?;
    let Some(end) = homebrew::image_end(&head, size) else {
        return Ok(None);
    };
    f.seek(SeekFrom::Start(end))?;
    let mut asset = [0; 40];
    f.read_exact(&mut asset)?;
    let Some(offset) = homebrew::control_offset(&asset, end, size) else {
        return Ok(None);
    };
    f.seek(SeekFrom::Start(offset))?;
    let mut data = vec![0; homebrew::CONTROL_LEN];
    f.read_exact(&mut data)?;
    Ok(Some(data))
}
fn marker(data: &[u8]) -> Option<Generation> {
    if !data.starts_with(b"Orbit\0") {
        return None;
    }
    let publisher = data.get(512..768)?;
    if publisher.starts_with(b"Orbit - Switch 1\0") {
        Some(Generation::Switch)
    } else if publisher.starts_with(b"Orbit - Switch 2\0") {
        Some(Generation::Two)
    } else {
        None
    }
}
pub fn validate(path: &Path, model: Generation) -> Result<semver::Version> {
    let data = control(path)?.context("Orbit is missing console metadata")?;
    ensure!(
        marker(&data) == Some(model),
        "Wrong Orbit build. Choose the NRO for {}.",
        model.title()
    );
    let (_, version) = homebrew::metadata(&data).context("Missing Orbit version")?;
    semver::Version::parse(&version).context("Invalid Orbit version")
}

// Preserve old download names when installing a file chosen by the user.
// Even a renamed unified build must match the selected USB microSD.
pub fn manual(path: &Path, drive: &Drive) -> Result<Option<&'static str>> {
    let name = path
        .file_stem()
        .and_then(|v| v.to_str())
        .unwrap_or_default()
        .to_ascii_lowercase();
    let data = control(path)?;
    let embedded = data.as_deref().and_then(marker);
    if matches!(name.as_str(), "orbit-switch1" | "orbit-switch2") {
        ensure!(
            embedded
                .is_some_and(|model| filename(model).eq_ignore_ascii_case(&format!("{name}.nro"))),
            "Orbit filename and console metadata disagree"
        );
    }
    let (model, folder) = if let Some(model) = embedded {
        (model, DIRECTORY)
    } else if data
        .as_deref()
        .is_some_and(|d| d.starts_with(b"Orbit Link - Switch 1\0"))
    {
        (Generation::Switch, "OrbitLink")
    } else if data
        .as_deref()
        .is_some_and(|d| d.starts_with(b"Orbit Link - Switch 2\0"))
    {
        (Generation::Two, "OrbitLink")
    } else {
        match name.as_str() {
            "orbitlink-switch1" => (Generation::Switch, "OrbitLink"),
            "orbitlink-switch2" => (Generation::Two, "OrbitLink"),
            "orbitstorage-switch1" => (Generation::Switch, DIRECTORY),
            "orbitstorage" => (Generation::Two, DIRECTORY),
            _ => return Ok(None),
        }
    };
    ensure!(
        target(drive, model) == Some(model),
        "Select the matching console's writable microSD for this companion."
    );
    Ok(Some(folder))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn resource_search_is_isolated_to_each_distribution() {
        for (exe, expected) in [
            (
                "/Orbit.app/Contents/MacOS/Orbit",
                "/Orbit.app/Contents/Resources/Orbit",
            ),
            ("/usr/bin/orbit-switch", "/usr/share/orbit-switch/Orbit"),
            ("/home/portable/orbit-switch", "/home/portable/Orbit"),
            (
                "/build/target/release/orbit-switch",
                "/build/target/companions",
            ),
            (
                "/build/target/debug/orbit-switch",
                "/build/target/companions",
            ),
        ] {
            assert_eq!(
                resource_dir(Path::new(exe)).as_deref(),
                Some(Path::new(expected))
            );
        }
    }
    #[test]
    fn usb_requires_the_matching_writable_card() {
        let mut d = Drive {
            source: Source::Usb {
                product: "Nintendo Switch".into(),
                pid: 0x201d,
                location: 22,
            },
            title: "microSD".into(),
            id: 1,
            capacity: 1,
            free: 1,
            writable: true,
        };
        assert_eq!(target(&d, Generation::Two), Some(Generation::Switch));
        d.title = "User".into();
        assert_eq!(target(&d, Generation::Switch), None);
        d.source = Source::Local("card".into());
        assert_eq!(target(&d, Generation::Two), Some(Generation::Two));
        d.writable = false;
        assert_eq!(target(&d, Generation::Two), None);
    }
    #[test]
    #[ignore = "Build both console artifacts first with scripts/build-companion.sh"]
    fn verify_both_artifacts() {
        for model in [Generation::Switch, Generation::Two] {
            let path = Path::new("target/companions").join(filename(model));
            validate(&path, model).unwrap();
            let other = if model == Generation::Switch {
                Generation::Two
            } else {
                Generation::Switch
            };
            assert!(validate(&path, other).is_err());
        }
    }
}
