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
        #[cfg(unix)]
        let root = manager::service::root();
        #[cfg(windows)]
        let root = {
            let dir = PathBuf::from(std::env::var_os("LOCALAPPDATA")?).join("Orbit");
            std::fs::create_dir_all(&dir).ok()?;
            dir
        };
        Some(root.join(format!("names-{tag:x}.json")))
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
fn add(hints: &mut Hints, path: &str, dir: bool) {
    if path.is_ascii() || !drive::valid(path) || path == "/" {
        return;
    }
    let mut prefix = String::new();
    for part in path[1..].split('/') {
        prefix.push('/');
        prefix.push_str(part);
        if !part.is_ascii() {
            hints.insert(prefix.clone(), prefix != path || dir);
        }
    }
}
fn persist(p: &PathBuf, entries: &Hints) {
    if entries.len() > 5000 {
        return;
    }
    if let Ok(mut tmp) = tempfile::NamedTempFile::new_in(p.parent().unwrap())
        && serde_json::to_writer(&mut tmp, entries).is_ok()
    {
        let _ = tmp.persist(p);
    }
}
pub(super) fn remember(p: Option<&PathBuf>, file: &str, dir: bool) {
    let Some(p) = p else {
        return;
    };
    if file.is_ascii() || !drive::valid(file) {
        return;
    }
    let _guard = LOCK.lock().unwrap();
    let mut entries = load(p);
    if entries.get(file) == Some(&dir) {
        return;
    }
    add(&mut entries, file, dir);
    persist(p, &entries);
}
pub(super) fn moved(p: Option<&PathBuf>, old: &str, new: &str) {
    let Some(p) = p else { return };
    let _guard = LOCK.lock().unwrap();
    let mut entries = load(p);
    let before = entries.clone();
    for (name, kind) in &before {
        if let Some(tail) = name.strip_prefix(old)
            && (tail.is_empty() || tail.starts_with('/'))
        {
            entries.remove(name);
            add(&mut entries, &format!("{new}{tail}"), *kind);
        }
    }
    if before != entries {
        persist(p, &entries);
    }
}
// A legacy receiver did not store hints. Recover candidate spellings from
// successful operations only. Never assume a log entry proves existence.
fn legacy_candidates(text: &str, entries: &mut Hints) {
    for line in text.lines().filter(|l| !l.is_ascii() && l.len() < 8192) {
        let Ok(row) = serde_json::from_str::<Value>(line) else {
            continue;
        };
        if !matches!(row["result"].as_str(), Some("Completed" | "OK")) {
            continue;
        }
        let Some(detail) = row["detail"].as_str() else {
            continue;
        };
        let Some(raw) = detail.strip_prefix("path=") else {
            continue;
        };
        let mut it = serde_json::Deserializer::from_str(raw).into_iter::<String>();
        let Some(Ok(path)) = it.next() else { continue };
        match row["operation"].as_str() {
            Some("upload_file" | "download_file" | "replace_file") => add(entries, &path, false),
            Some("create_directory" | "list_directory") => add(entries, &path, true),
            Some("move_file") => {
                if let Some(dest) = raw[it.byte_offset()..].strip_prefix(" to=")
                    && let Some(Ok(new)) = serde_json::Deserializer::from_str(dest)
                        .into_iter::<String>()
                        .next()
                {
                    let dir = entries.remove(&path).unwrap_or(false);
                    add(entries, &new, dir);
                }
            }
            _ => {}
        }
    }
}
fn historical(p: &std::path::Path) -> Hints {
    let mut hints = Hints::new();
    let Some(base) = p.parent() else { return hints };
    for name in ["activity.previous.jsonl", "activity.jsonl"] {
        let file = base.join(name);
        if file
            .symlink_metadata()
            .is_ok_and(|m| m.is_file() && m.len() <= 2_200_000)
            && let Ok(text) = std::fs::read_to_string(file)
        {
            legacy_candidates(&text, &mut hints);
        }
    }
    hints
}
pub(super) fn missing(
    p: Option<&PathBuf>,
    parent: &str,
    rows: &[drive::Entry],
) -> Vec<(String, bool)> {
    let Some(p) = p else { return vec![] };
    // Snapshot the bounded pre-upgrade journal once per receiver. Current
    // operations are reflected directly in this pairing's private index.
    #[cfg(not(test))]
    let mut candidates = {
        static JOURNAL: std::sync::OnceLock<Hints> = std::sync::OnceLock::new();
        JOURNAL.get_or_init(|| historical(p)).clone()
    };
    #[cfg(test)]
    let mut candidates = historical(p);
    candidates.extend(load(p));
    let parent = nfc(parent.trim_end_matches('/'));
    let seen = rows
        .iter()
        .map(|r| nfc(&r.name).to_ascii_lowercase())
        .collect::<std::collections::HashSet<_>>();
    candidates
        .into_iter()
        .filter(|(path, _)| {
            let Some((base, name)) = path.rsplit_once('/') else {
                return false;
            };
            drive::valid(path)
                && !name.is_ascii()
                && nfc(base).eq_ignore_ascii_case(&parent)
                && !seen.contains(&nfc(name).to_ascii_lowercase())
        })
        .collect()
}
pub(super) fn split_variant(path: &str) -> String {
    let composed = nfc(path);
    if composed != path {
        return composed;
    }
    icu_normalizer::DecomposingNormalizerBorrowed::new_nfd()
        .normalize(path)
        .into_owned()
}
#[test]
fn old_unicode_and_moved_parents() {
    let tmp = tempfile::tempdir().unwrap();
    let path = tmp.path().join("hints");
    let log = |result: &str, path: &str| {
        json!({"operation":"upload_file","result":result,"detail":format!("path={} name=\"fixture\"",json!(path))}).to_string()
    };
    std::fs::write(
        tmp.path().join("activity.jsonl"),
        format!(
            "{}\n{}",
            log("OK", "/旅行/Résumé 01.txt"),
            log("Failed", "/旅行/bäd.txt")
        ),
    )
    .unwrap();
    assert_eq!(missing(Some(&path), "/", &[]), vec![("/旅行".into(), true)]);
    assert_eq!(
        missing(Some(&path), "/旅行", &[]),
        vec![("/旅行/Résumé 01.txt".into(), false)]
    );
    remember(Some(&path), "/plain/café", false);
    moved(Some(&path), "/plain", "/new");
    assert!(missing(Some(&path), "/plain", &[]).is_empty());
    assert_eq!(missing(Some(&path), "/new", &[]).len(), 1);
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
