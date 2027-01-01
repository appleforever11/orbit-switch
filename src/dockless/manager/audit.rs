#[cfg(unix)]
use std::os::unix::fs::OpenOptionsExt;
use super::*;
use std::{fs, io::Write, sync::Mutex};
static LOCK: Mutex<()> = Mutex::new(());
// Keep a small, display-only receiver history. Desktop polling never
// opens the log, waits for the writer or receives paths and arguments.
static DISPLAY: Mutex<VecDeque<Value>> = Mutex::new(VecDeque::new());
fn remember(rows: &mut VecDeque<Value>, row: &Value) {
    if rows.len() == 12 {
        rows.pop_back();
    }
    rows.push_front(json!({"time":row["time"],"agent":row["agent"],
        "operation":row["operation"],"result":row["result"]}));
}
pub(super) fn display() -> VecDeque<Value> {
    DISPLAY
        .try_lock()
        .map(|rows| rows.clone())
        .unwrap_or_default()
}
pub(super) fn actor(m: &Manager, id: Id) -> String {
    if id == 0 {
        return "Orbit desktop".into();
    }
    let label = m
        .clients
        .get(&id)
        .map(|c| c.label.as_str())
        .unwrap_or("Unknown");
    let name = match label {
        "codex-mcp-client" => "ChatGPT",
        other => other,
    };
    format!("{} #{}", name, id)
}
fn detail(v: &Value) -> String {
    let mut fields = Vec::new();
    for k in [
        "path",
        "to",
        "name",
        "buttons",
        "hold_ms",
        "lx",
        "ly",
        "rx",
        "ry",
        "target",
        "audio",
        "max_seconds",
        "action",
        "id",
    ] {
        if let Some(x) = v.get(k) {
            fields.push(format!("{k}={x}"))
        }
    }
    fields.join(" ").chars().take(1600).collect()
}
pub(super) fn append(actor: &str, op: &str, v: &Value, outcome: &str) {
    if cfg!(test) {
        return;
    }
    let row = json!({"time":chrono::Local::now().format("%b %d %Y %I:%M:%S%.3f %p %:z").to_string(),"agent":actor,"server":if matches!(actor,"Droppy"|"Orbit desktop"){"Local controls"}else{"Orbit USB MCP"},"operation":op,"detail":detail(v),"result":outcome});
    if let Ok(mut rows) = DISPLAY.try_lock() {
        remember(&mut rows, &row);
    }
    if save(row).is_err() {
        eprintln!("Orbit audit file unavailable")
    }
}
fn save(row: Value) -> Result<()> {
    let _lock = LOCK.lock().unwrap();
    let p = service::root().join("activity.jsonl");
    if fs::symlink_metadata(&p).is_ok_and(|m| m.len() > 2_097_152) {
        fs::rename(&p, p.with_extension("previous.jsonl"))?;
    }
    #[cfg(windows)]
    let mut f={
        use std::os::windows::fs::OpenOptionsExt;
        fs::OpenOptions::new().create(true).append(true).custom_flags(0x00200000).open(p)?
    };

    #[cfg(unix)]
    let mut f = fs::OpenOptions::new()
        .create(true)
        .append(true)
        .mode(0o600)
        .custom_flags(libc::O_NOFOLLOW)
        .open(p)?;
    writeln!(f, "{row}")?;
    Ok(())
}
#[cfg(target_os = "macos")]
pub(super) fn recent() -> Vec<Value> {
    use std::io::{Read, Seek, SeekFrom};
    let _lock = LOCK.lock().unwrap();
    let mut rows = vec![];
    for name in ["activity.jsonl", "activity.previous.jsonl"] {
        let Ok(mut f) = fs::OpenOptions::new()
            .read(true)
            .custom_flags(libc::O_NOFOLLOW)
            .open(service::root().join(name))
        else {
            continue;
        };
        let _ = f.seek(SeekFrom::End(-32768));
        let mut b = vec![];
        let _ = f.take(32768).read_to_end(&mut b);
        for line in b.split(|x| *x == 10).rev() {
            if let Ok(mut row) = serde_json::from_slice::<Value>(line) {
                if let Some(d) = row["detail"].as_str() {
                    row["detail"] = json!(d.chars().take(300).collect::<String>());
                }
                rows.push(row);
                if rows.len() == 24 {
                    return rows;
                }
            }
        }
    }
    rows
}
#[test]
fn privacy() {
    let d = detail(
        &json!({"path":"/a","to":"/b","instance":"secret","nonce":"secret","message":"secret"}),
    );
    assert!(d.contains("/a") && d.contains("/b") && !d.contains("secret"));
}

#[test]
fn desktop_audit_is_bounded_and_omits_arguments() {
    let mut rows = VecDeque::new();
    for i in 1..=18 {
        remember(
            &mut rows,
            &json!({"time":i,"agent":"Test","operation":"press","result":"OK","detail":"secret-path","session":"secret-token"}),
        );
    }
    assert_eq!(rows.len(), 12);
    assert_eq!(rows.front().unwrap()["time"], 18);
    assert_eq!(rows.back().unwrap()["time"], 7);
    assert!(!serde_json::to_string(&rows).unwrap().contains("secret"));
}
