// Some console filesystems omit non-ASCII names from directory reads even
// though the exact path opens. Hints are private per pairing, never authority.
// Recheck every missing entry before presenting it, across USB and Wi-Fi.
use super::*;
#[cfg(not(test))]
use sha2::{Digest, Sha256};
use std::collections::BTreeMap;
type Hints = BTreeMap<String, bool>;
static LOCK: Mutex<()> = Mutex::new(());
pub(crate) fn nfc(s: &str) -> String {
    icu_normalizer::ComposingNormalizerBorrowed::new_nfc()
        .normalize(s)
        .into_owned()
}
pub(super) fn location() -> Option<PathBuf> {
    #[cfg(test)]
    {
        None
    }
    #[cfg(not(test))]
    {
        let key = drive::key().ok()?;
        let tag = Sha256::digest([b"Orbit filename hints".as_slice(), &key].concat());
        Some(manager::service::root().join(format!("names-{tag:x}.json")))
    }
}
fn load(p: &std::path::Path) -> Hints {
    let Ok(m) = p.symlink_metadata() else {
        return Hints::new();
    };
    if !m.is_file() || m.len() > 4 * 1024 * 1024 {
        return Hints::new();
    }
    std::fs::read(p)
        .ok()
        .and_then(|b| serde_json::from_slice(&b).ok())
        .unwrap_or_default()
}
pub(super) fn remember(p: Option<&PathBuf>, file: &str, dir: bool) {
    let Some(p) = p else { return };
    if file.is_ascii() || !drive::valid(file) {
        return;
    }
    let _guard = LOCK.lock().unwrap();
    let mut entries = load(p);
    if entries.get(file) == Some(&dir) || entries.len() >= 5000 {
        return;
    }
    entries.insert(file.into(), dir);
    if let Ok(mut tmp) = tempfile::NamedTempFile::new_in(p.parent().unwrap())
        && serde_json::to_writer(&mut tmp, &entries).is_ok()
    {
        let _ = tmp.persist(p);
    }
}
pub(super) fn missing(
    p: Option<&PathBuf>,
    parent: &str,
    rows: &[drive::Entry],
) -> Vec<(String, bool)> {
    let Some(p) = p else { return vec![] };
    load(p)
        .into_iter()
        .filter(|(path, _)| {
            let Some((base, name)) = path.rsplit_once('/') else {
                return false;
            };
            drive::valid(path)
                && !name.is_ascii()
                && base.eq_ignore_ascii_case(parent.trim_end_matches('/'))
                && !rows
                    .iter()
                    .any(|e| nfc(&e.name).eq_ignore_ascii_case(&nfc(name)))
        })
        .collect()
}
#[test]
fn exact_hints_are_scoped_and_do_not_duplicate_normalized_names() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("test.json");
    remember(Some(&path), "/A/Résumé.txt", false);
    assert!(missing(Some(&path), "/B", &[]).is_empty());
    assert_eq!(missing(Some(&path), "/A", &[]).len(), 1);
    let rows = [drive::Entry {
        name: "Re\u{301}sume\u{301}.txt".into(),
        dir: false,
        size: 10,
    }];
    assert!(missing(Some(&path), "/A", &rows).is_empty());
}
