//! Reports are sent only from a reviewed snapshot. Usage events have a
//! separate closed schema and cannot contain a report, a path or a device ID.
use anyhow::{Result, ensure};
use serde::{Deserialize, Serialize};
use std::{
    fs::{self, File},
    path::{Path, PathBuf},
    time::{Duration, SystemTime, UNIX_EPOCH},
};

pub const PLATFORM: &str = if cfg!(target_os = "macos") {
    "macOS"
} else {
    "Linux"
};
pub const VERSION: &str = env!("CARGO_PKG_VERSION");
const URL: &str = include_str!("../services/google/endpoint.txt");

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Metric {
    Active,
    Files,
    Captures,
    Homebrew,
    Backups,
    Studio,
    Colors,
    Link,
    Releases,
}

#[derive(Clone, Copy, Default, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Kind {
    #[default]
    Bug,
    Feature,
    Feedback,
}
impl Kind {
    pub fn label(self) -> &'static str {
        match self {
            Self::Bug => "Bug report",
            Self::Feature => "Feature request",
            Self::Feedback => "Feedback",
        }
    }
    pub fn github(self) -> &'static str {
        match self {
            Self::Bug => concat!(env!("CARGO_PKG_REPOSITORY"), "/issues/new?template=bug.md"),
            _ => concat!(env!("CARGO_PKG_REPOSITORY"), "/issues/new?template=idea.md"),
        }
    }
}

#[derive(Clone, Debug, Serialize)]
#[serde(tag = "type", rename = "report")]
pub struct Report {
    pub kind: Kind,
    pub title: String,
    pub message: String,
    pub log: String,
    pub platform: &'static str,
    pub version: &'static str,
}
impl Report {
    pub fn text(&self) -> String {
        let mut body = format!(
            "{} · {}\nOrbit {} · {}\n\n{}",
            self.kind.label(),
            self.title,
            self.version,
            self.platform,
            self.message
        );
        if !self.log.is_empty() {
            body.push_str("\n\nSession diagnostics\n\n```text\n");
            body.push_str(&self.log);
            body.push_str("\n```");
        }
        body
    }
    pub fn send(&self) -> Result<()> {
        ensure!(!self.title.trim().is_empty() && !self.message.trim().is_empty());
        // Older deployments accept only numeric versions. Preserve the build in the report.
        let mut wire = self.clone();
        if let Some((stable, _)) = self.version.split_once('-') {
            wire.version = stable;
            wire.message = format!("Build {}\n{}", self.version, self.message);
        }
        send(&wire)
    }
}
#[derive(Serialize)]
#[serde(tag = "type", rename = "count")]
struct Count {
    platform: &'static str,
    metric: Metric,
}

fn endpoint(url: &str) -> Option<&str> {
    let url = url.trim();
    let id = url
        .strip_prefix("https://script.google.com/macros/s/")?
        .strip_suffix("/exec")?;
    (id.len() >= 30
        && id
            .bytes()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, b'_' | b'-')))
    .then_some(url)
}

fn send(data: &impl Serialize) -> Result<()> {
    let url = endpoint(URL).ok_or_else(|| anyhow::anyhow!("No service configured"))?;
    let agent = ureq::Agent::new_with_config(
        ureq::Agent::config_builder()
            .https_only(true)
            .max_redirects(0)
            .max_redirects_will_error(false)
            .timeout_global(Some(Duration::from_secs(18)))
            .user_agent("Orbit")
            .build(),
    );
    let mut reply = agent.post(url).send_json(data)?;
    // ContentService responds with a single-use receipt. Fetch it as
    // a GET. Never replay a POST across an HTTP redirect.
    if matches!(reply.status().as_u16(), 302 | 303) {
        let next = reply
            .headers()
            .get("Location")
            .ok_or_else(|| anyhow::anyhow!("Missing receipt"))?
            .to_str()?;
        ensure!(next.starts_with("https://script.googleusercontent.com/macros/echo?"));
        reply = agent.get(next).call()?;
    }
    ensure!(reply.status().as_u16() == 200);
    ensure!(reply.body_mut().with_config().limit(64).read_to_string()? == "accepted");
    Ok(())
}

// A separate file keeps an old preferences snapshot (or a second instance
// exiting) from accidentally restoring consent. No pending event queue.
#[derive(Default, Serialize, Deserialize)]
struct Choice {
    granted: bool,
    day: u64,
    counted: Vec<Metric>,
}
fn state_path() -> PathBuf {
    super::config().with_file_name("optional-usage.json")
}
fn read(path: &Path) -> Option<Choice> {
    serde_json::from_slice(&fs::read(path).ok()?).ok()
}
pub fn consent() -> Option<bool> {
    read(&state_path()).map(|c| c.granted)
}

fn change<T>(path: &Path, edit: impl FnOnce(&mut Choice) -> (T, bool)) -> Result<T> {
    let folder = path.parent().expect("settings directory");
    fs::create_dir_all(folder)?;
    let lock = File::options()
        .create(true)
        .truncate(false)
        .write(true)
        .open(path.with_extension("lock"))?;
    lock.lock()?;
    let mut state = read(path).unwrap_or_default();
    let (answer, dirty) = edit(&mut state);
    if dirty {
        let temp = tempfile::NamedTempFile::new_in(folder)?;
        serde_json::to_writer(&temp, &state)?;
        temp.as_file().sync_all()?;
        temp.persist(path)?;
    }
    Ok(answer)
}
fn choose(path: &Path, grant: bool) -> Result<()> {
    change(path, |state| {
        state.granted = grant;
        ((), true)
    })
}
pub fn set_consent(grant: bool) -> Result<()> {
    choose(&state_path(), grant)
}

fn reserve(path: &Path, day: u64, metric: Metric) -> Result<bool> {
    change(path, |state| {
        if !state.granted {
            return (false, false);
        }
        if day != state.day {
            state.day = day;
            state.counted.clear();
        }
        if state.counted.contains(&metric) {
            return (false, false);
        }
        state.counted.push(metric);
        (true, true)
    })
}
pub fn today() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs()
        / 86400
}
pub fn record(metric: Metric) {
    // Reserve first. An offline day may be undercounted, but a failed
    // receipt never results in a duplicate transmission or offline backlog.
    let path = state_path();
    std::thread::spawn(move || {
        if matches!(reserve(&path, today(), metric), Ok(true)) && consent() == Some(true) {
            let _ = send(&Count {
                platform: PLATFORM,
                metric,
            });
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn no_collection_without_consent_and_no_identifiers() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let file = dir.path().join("choice");
        assert!(!reserve(&file, 10, Metric::Active)?);
        assert!(!file.exists());
        choose(&file, true)?;
        assert!(reserve(&file, 10, Metric::Active)?);
        assert!(!reserve(&file, 10, Metric::Active)?);
        assert!(reserve(&file, 10, Metric::Files)?);
        choose(&file, false)?;
        assert!(!reserve(&file, 11, Metric::Active)?);
        choose(&file, true)?;
        assert!(reserve(&file, 11, Metric::Active)?);
        fs::write(&file, "invalid")?;
        assert!(!reserve(&file, 12, Metric::Active)?);
        let json = serde_json::to_value(Count {
            platform: PLATFORM,
            metric: Metric::Files,
        })?;
        assert_eq!(
            json,
            serde_json::json!({"type":"count","metric":"files","platform":PLATFORM})
        );
        Ok(())
    }
    #[test]
    fn reject_redirects_and_edit_urls() {
        assert!(endpoint("https://script.google.com@example.com/macros/s/fake/exec").is_none());
        assert!(
            endpoint("https://script.google.com/macros/s/aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa/dev")
                .is_none()
        );
        assert!(endpoint(URL).is_some());
    }
    #[test]
    #[ignore = "delivers one synthetic, explicitly requested owner test message"]
    fn private_delivery() -> Result<()> {
        Report {
            kind: Kind::Feedback,
            title: "Orbit delivery test".into(),
            message:
                "Synthetic release check from the Orbit client. No user content or usage events."
                    .into(),
            log: "Orbit test session\n+0s   Application opened".into(),
            platform: PLATFORM,
            version: VERSION,
        }
        .send()
    }
}
