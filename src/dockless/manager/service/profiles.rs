// User-managed profiles. Neither the MCP label nor the model name grants access.
use super::*;
use sha2::{Digest, Sha256};

#[derive(Debug, Copy, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(untagged, deny_unknown_fields)]
pub(super) enum Rule {
    Legacy(u8),
    // Deliberate opt-in. A normal profile with every switch on never implies
    // permission to enable input after reconnect.
    Full { full_access: bool },
    Profile { mask: u32, control: bool },
}
impl Rule {
    pub(super) fn full(self) -> bool {
        matches!(self, Self::Full { full_access: true })
    }
    fn known(mask: u32) -> bool {
        mask & !LABELS.iter().fold(0, |bits, (bit, _)| bits | bit) == 0
    }
    pub(super) fn rights(self) -> (u32, bool) {
        match self {
            Self::Full { full_access: true } => (
                VIEW | LIST | GET | PUT | EDIT | EXTENDED | RECORD | AUDIO | CONFIG,
                true,
            ),
            Self::Legacy(1) => (VIEW, false),
            Self::Legacy(2) => (VIEW, true),
            Self::Profile { mask, control } if Self::known(mask) => (mask, control),
            _ => (0, false),
        }
    }
    pub(super) fn legacy(self) -> u8 {
        let (mask, control) = self.rights();
        if mask & VIEW == 0 {
            0
        } else if control {
            2
        } else {
            1
        }
    }
}

#[cfg(target_os = "macos")]
unsafe extern "C" {
    fn orbit_previous_bridge(pid: i32) -> bool;
}

// An application update can move a still-running bridge into the previous
// bundle directory. A path alone is never an identity. This only permits
// attempting the native same-user + designated-requirement signature check.
#[cfg(any(test, target_os = "macos"))]
fn known_location(path: &std::path::Path, apps: &std::path::Path) -> bool {
    let Ok(tail) = path.strip_prefix(apps) else {
        return false;
    };
    if tail == std::path::Path::new("Orbit.app/Contents/MacOS/Orbit") {
        return true;
    }
    let components = tail
        .iter()
        .map(|c| c.to_str().unwrap_or_default())
        .collect::<Vec<_>>();
    let [folder, bundle, "Contents", "MacOS", "Orbit"] = components.as_slice() else {
        return false;
    };
    if !folder.starts_with(".Orbit-") {
        return false;
    }
    let Some(version) = bundle.strip_suffix(".bundle").and_then(|s| {
        s.strip_prefix("previous-")
            .or_else(|| s.strip_prefix("rollback-"))
    }) else {
        return false;
    };
    semver::Version::parse(version).is_ok()
}
#[cfg(target_os = "linux")]
pub(super) fn interactive_host(_: u32, _: bool) -> Option<String> {
    None
}
#[cfg(target_os = "macos")]
pub(super) fn interactive_host(id: u32, recheck: bool) -> Option<String> {
    if let Some(k) = current_identity(id) {
        return Some(k);
    }
    let (parent, exe, h) = process(id)?;
    if !known_location(std::path::Path::new(&exe), &home().join("Applications"))
        && exe != "/Applications/Orbit.app/Contents/MacOS/Orbit"
    {
        return None;
    }
    let host = host_identity(parent)?;
    let key = (id, parent, h);
    // Cache the display check, never an approval. The transaction verifies
    // the running code again before writing any preference.
    type Checks = BTreeMap<(u32, u32, [u8; 20]), bool>;
    static CACHE: std::sync::Mutex<Checks> = std::sync::Mutex::new(BTreeMap::new());
    let mut cache = CACHE.lock().ok()?;
    if cache.len() > 32 {
        cache.clear()
    }
    if recheck {
        cache.remove(&key);
    }
    let ok = *cache
        .entry(key)
        .or_insert_with(|| unsafe { orbit_previous_bridge(id as i32) });
    if !ok || process(id)? != (parent, exe, h) || host_identity(parent)? != host {
        return None;
    }
    Some(host)
}

#[derive(Default)]
pub(super) struct Catalog {
    // The internal key includes exact host path and code hash. Only
    // session-bound opaque handles travel to the UI.
    by_key: BTreeMap<String, String>,
    pub(super) by_id: BTreeMap<Id, String>,
    active: BTreeMap<String, Vec<Id>>,
}

impl Catalog {
    pub(super) fn collect(st: &State, rules: &Rules, recheck: bool) -> Self {
        Self::from_hosts(st, rules, |id| interactive_host(id, recheck))
    }
    fn from_hosts(st: &State, rules: &Rules, host: impl Fn(Id) -> Option<String>) -> Self {
        let mut catalog = Self::default();
        for &id in st.manager.clients.keys() {
            if let Some(k) = host(id) {
                catalog.active.entry(k.clone()).or_default().push(id);
                catalog.by_id.insert(id, k);
            }
        }
        for host in rules.keys().chain(catalog.active.keys()) {
            let mut hash = Sha256::new();
            hash.update(host.as_bytes());
            if let Some(rule) = rules.get(host) {
                hash.update(serde_json::to_vec(rule).unwrap_or_default());
            }
            for id in catalog.active.get(host).into_iter().flatten() {
                hash.update(id.to_le_bytes());
                hash.update(session_key(&st.manager.clients[id]).as_bytes());
            }
            catalog
                .by_key
                .insert(format!("{:x}", hash.finalize()), host.clone());
        }
        catalog
    }
    pub(super) fn handle(&self, host: &String) -> Option<&String> {
        self.by_key
            .iter()
            .find_map(|(k, v)| (v == host).then_some(k))
    }
    pub(super) fn view(&self, rules: &Rules) -> Value {
        let mut rows=self.by_key.iter().filter_map(|(key,host)|{
            let name=host.split('|').next()?;
            if !matches!(name,"Codex"|"ChatGPT"|"ZCode"|"Zode"|"Claude"){return None}
            let (mask,control)=rules.get(host).copied().map(Rule::rights).unwrap_or_default();
            Some(json!({"host":name,"key":key,"mask":mask,"control":control,"fullAccess":rules.get(host).is_some_and(|p|p.full()),"active":self.active.contains_key(host)}))
        }).collect::<Vec<_>>();
        rows.sort_by_key(|r| {
            (
                !r["active"].as_bool().unwrap_or(false),
                r["host"].as_str().unwrap_or("").to_owned(),
            )
        });
        Value::Array(rows)
    }
    fn targets(&self, handles: &str, op: &str, rules: &Rules) -> Result<(Vec<String>, Rule)> {
        if op == "remember-full" {
            let host = self.by_key.get(handles).context("App session changed")?;
            ensure!(
                self.active.contains_key(host),
                "Choose a verified running app"
            );
            return Ok((vec![host.clone()], Rule::Full { full_access: true }));
        }
        let parts: Vec<_> = op.split(':').collect();
        ensure!(
            parts.len() == 3
                && matches!(parts[0], "profile" | "pair")
                && matches!(parts[2], "0" | "1"),
            "Invalid profile command"
        );
        let mask = parts[1].parse::<u32>()?;
        ensure!(Rule::known(mask), "Unknown permission");
        let control = parts[2] == "1";
        let hosts = handles
            .split(',')
            .map(|h| self.by_key.get(h).cloned().context("App session changed"))
            .collect::<Result<Vec<_>>>()?;
        if parts[0] == "pair" {
            ensure!(
                op == "pair:7:1" && hosts.len() == 2 && self.active.len() == 2,
                "Review both apps"
            );
            let mut roles = Vec::new();
            for k in &hosts {
                ensure!(self.active.contains_key(k), "App is offline");
                let name = k.split('|').next().unwrap_or("");
                ensure!(
                    matches!(name, "ChatGPT" | "Codex" | "Zode" | "ZCode"),
                    "Unknown app"
                );
                roles.push(matches!(name, "ChatGPT" | "Codex"));
                ensure!(
                    rules.get(k).is_none_or(|r| r.rights().0 & !7 == 0),
                    "Review custom access first"
                );
            }
            ensure!(roles[0] != roles[1], "Choose one agent of each kind");
        } else {
            ensure!(hosts.len() == 1, "Select one app");
            let key = &hosts[0];
            ensure!(
                self.active.contains_key(key) || rules.contains_key(key),
                "Unknown app"
            );
        }
        // Older Droppy versions cannot represent automatic input. An unchanged
        // save must not silently turn a full grant into a manual-only profile.
        // A reduction or Forget is always honored.
        for key in &hosts {
            if let Some(rule) = rules.get(key)
                && rule.full()
                && rule.rights() == (mask, control)
            {
                bail!("Full access already saved. Forget it before selecting manual input.");
            }
        }
        Ok((hosts, Rule::Profile { mask, control }))
    }
    fn change(
        &self,
        st: &mut State,
        mut rules: Rules,
        handles: &str,
        op: &str,
        write: impl FnOnce(&Rules) -> Result<()>,
    ) -> Result<()> {
        ensure!(
            st.manager.trial.is_none() && !st.pin(),
            "Finish the active operation or trial first"
        );
        let (hosts, rule) = self.targets(handles, op, &rules)?;
        let (mask, control) = rule.rights();
        let forget = mask == 0 && !control;
        let mut ids = vec![];
        for k in hosts {
            if let Some(live) = self.active.get(&k) {
                ids.extend_from_slice(live)
            }
            if forget {
                rules.remove(&k);
            } else {
                rules.insert(k, rule);
            }
        }
        write(&rules)?;
        if !forget {
            st.manager.blocked = false
        }
        if st.manager.owner.is_some_and(|id| ids.contains(&id)) {
            st.disarm();
            st.manager.assign(None);
        }
        st.manager.queue.retain(|id| !ids.contains(id));
        for id in ids {
            st.auto_input_grant(id, rule.full() && st.connected);
            st.access.remove_baseline(id);
            if let Some(client) = st.manager.clients.get_mut(&id) {
                client.mask = if st.connected { mask } else { 0 };
                client.control = st.connected && control;
                st.access.mask |= client.mask;
            }
        }
        st.access.epoch += 1;
        if !st
            .manager
            .clients
            .values()
            .any(|c| c.control && c.mask & VIEW != 0)
        {
            st.disarm()
        }
        st.sweep();
        Ok(())
    }
}

pub(super) fn remember_full(st: &mut State, id: Id) -> Result<()> {
    let rules = load_rules()?;
    let catalog = Catalog::collect(st, &rules, true);
    let host = catalog.by_id.get(&id).context("Verified app required")?;
    let key = catalog.handle(host).context("App session changed")?;
    catalog.change(st, rules, key, "remember-full", save)
}
pub(super) fn change(st: &mut State, cmd: &Value) -> Result<()> {
    ensure!(
        cmd["action"] != "remember-full",
        "Use the Orbit menu to enable full access"
    );
    let rules = load_rules()?;
    let catalog = Catalog::collect(st, &rules, true);
    catalog.change(
        st,
        rules,
        &text(cmd, "session")?,
        &text(cmd, "action")?,
        save,
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    fn sample() -> State {
        let mut st = State {
            connected: true,
            background: true,
            ..Default::default()
        };
        fixture(&mut st);
        st.manager.clients.insert(
            std::process::id() + 1,
            Client {
                label: "Other".to_string(),
                nonce: "special".into(),
                seen: Instant::now(),
                mask: 0,
                control: false,
                activity: String::new(),
            },
        );
        st
    }
    fn identity_for(id: u32) -> Option<String> {
        Some(
            if id == std::process::id() {
                "ChatGPT|A|1"
            } else {
                "Zode|B|1"
            }
            .into(),
        )
    }
    #[test]
    fn claude_profile_survives_source_changes_only_for_its_verified_host() {
        let mut st = sample();
        let id = std::process::id();
        let host = "Claude|/Applications/Claude.app/Contents/MacOS/Claude|Q6L2SF6YDW".to_owned();
        let rules = Rules::new();
        let cat = Catalog::from_hosts(&st, &rules, |_| Some(host.clone()));
        assert_eq!(cat.view(&rules)[0]["host"], "Claude");
        assert_eq!(cat.view(&rules)[0]["mask"], 0);
        let mut bytes = vec![];
        cat.change(
            &mut st,
            rules,
            cat.handle(&host).unwrap(),
            "profile:7:1",
            |r| {
                bytes = serde_json::to_vec(r)?;
                Ok(())
            },
        )
        .unwrap();
        let restored: Rules = serde_json::from_slice(&bytes).unwrap();
        for _ in 0..2 {
            st.reset_agents();
            for other in [
                "Claude",
                "Claude|other|Q6L2SF6YDW",
                "ChatGPT|A|1",
                "Zode|B|1",
            ] {
                apply_saved(&mut st, id, other, &restored);
                assert_eq!(st.allowed(id), 0);
                assert!(!st.manager.eligible(id));
            }
            apply_saved(&mut st, id, &host, &restored);
            assert_eq!(st.allowed(id), VIEW | LIST | GET);
            assert!(st.manager.eligible(id));
            assert!(!st.armed && st.manager.owner.is_none());
        }
    }
    #[test]
    fn one_click_pair_and_later_verified_sessions() {
        let mut st = sample();
        let rules = Rules::from([("Zode|B|1".to_owned(), Rule::Legacy(2))]);
        let cat = Catalog::from_hosts(&st, &rules, identity_for);
        let pair = cat.by_key.keys().cloned().collect::<Vec<_>>().join(",");
        let mut saved = Rules::new();
        cat.change(&mut st, rules, &pair, "pair:7:1", |r| {
            saved = r.clone();
            Ok(())
        })
        .unwrap();
        assert_eq!(saved.len(), 2);
        assert_eq!(st.allowed(std::process::id()), VIEW | LIST | GET);
        assert!(!st.armed && st.manager.owner.is_none());
        let bytes = serde_json::to_vec(&saved).unwrap();
        let restored: Rules = serde_json::from_slice(&bytes).unwrap();
        let mut next = sample();
        for host in ["ChatGPT|A|1", "Zode|B|1"] {
            next.reset_agents();
            let id = std::process::id();
            apply_saved(&mut next, id, host, &restored);
            assert_eq!(next.allowed(id), 7);
            assert!(next.manager.eligible(id));
            assert!(!next.armed && next.manager.owner.is_none());
            next.reset_agents();
            apply_saved(&mut next, id, "ChatGPT|A|newhash", &restored);
            assert_eq!(next.allowed(id), 0);
            assert!(!next.manager.eligible(id));
        }
        let cat = Catalog::from_hosts(&next, &saved, identity_for);
        assert!(cat.targets(&pair, "pair:7:1", &saved).is_err());
        let handle = cat.handle(&"ChatGPT|A|1".into()).unwrap();
        cat.change(&mut next, saved, handle, "profile:0:0", |r| {
            assert_eq!(r.len(), 1);
            Ok(())
        })
        .unwrap();
        assert!(!next.armed && next.allowed(std::process::id()) == 0);
    }
    #[test]
    fn bad_pair_unknown_mask_and_stale_session_cannot_change_access() {
        let mut st = sample();
        let rules = Rules::new();
        let cat = Catalog::from_hosts(&st, &rules, identity_for);
        let keys = cat.by_key.keys().cloned().collect::<Vec<_>>();
        let pair = keys.join(",");
        for op in ["pair:15:1", "pair:7:0", "profile:511:1", "pair:0:0"] {
            assert!(cat.targets(&pair, op, &rules).is_err())
        }
        assert!(
            cat.targets(&format!("{0},{0}", keys[0]), "pair:7:1", &rules)
                .is_err()
        );
        assert!(cat.targets(&keys[0], "profile:512:1", &rules).is_err());
        assert!(cat.targets(&keys[0], "profile:511:1", &rules).is_ok());
        assert!(
            cat.change(&mut st, rules.clone(), &pair, "pair:7:1", |_| bail!(
                "read-only"
            ))
            .is_err()
        );
        assert!(!st.manager.eligible(std::process::id()));
        st.manager
            .clients
            .get_mut(&std::process::id())
            .unwrap()
            .nonce = "changed".into();
        let later = Catalog::from_hosts(&st, &rules, identity_for);
        assert!(later.targets(&pair, "pair:7:1", &rules).is_err());
        let same = Catalog::from_hosts(&st, &rules, |_| None);
        assert!(same.by_key.is_empty());
        assert!(same.targets(&pair, "pair:7:1", &rules).is_err());
        st.manager.files = true;
        assert!(
            cat.change(&mut st, rules, &pair, "pair:7:1", |_| panic!())
                .is_err()
        );
    }
    #[test]
    fn full_profiles_survive_updates_and_legacy_editors_but_respect_revocation() {
        for app in ["ChatGPT", "Claude", "ZCode"] {
            let host = format!("{app}|fixture|signed");
            let mut st = sample();
            let id = std::process::id();
            let rules = Rules::from([(host.clone(), Rule::Full { full_access: true })]);
            let bytes = serde_json::to_vec(&rules).unwrap();
            let saved: Rules = serde_json::from_slice(&bytes).unwrap();
            let cat = Catalog::from_hosts(&st, &saved, |_| Some(host.clone()));
            let handle = cat.handle(&host).unwrap();
            assert_eq!(cat.view(&saved)[0]["fullAccess"], true);
            assert!(cat.targets(handle, "profile:511:1", &saved).is_err());
            assert!(cat.targets(handle, "profile:7:1", &saved).is_ok());
            apply_saved(&mut st, id, &host, &saved);
            assert_eq!(st.allowed(id), 511);
            assert!(st.manager.auto_input_sessions.contains(&id));
            cat.change(&mut st, saved, handle, "profile:0:0", |r| {
                assert!(r.is_empty());
                Ok(())
            })
            .unwrap();
            assert_eq!(st.allowed(id), 0);
            assert!(!st.manager.auto_input_sessions.contains(&id));
        }
    }
    #[test]
    fn legacy_does_not_expand_permissions() {
        let r: Rules = serde_json::from_str(r#"{"a":1,"b":2,"c":255}"#).unwrap();
        assert_eq!(r["a"].rights(), (1, false));
        assert_eq!(r["b"].rights(), (1, true));
        assert_eq!(r["c"].rights(), (0, false));
        assert_eq!(
            Rule::Profile {
                mask: 512,
                control: true
            }
            .rights(),
            (0, false)
        );
    }
}

#[cfg(test)]
mod full_tests {
    use super::*;
    #[test]
    fn opt_in_is_separate_from_all_files_or_legacy_control() {
        assert!(
            !Rule::Profile {
                mask: 511,
                control: true
            }
            .full()
        );
        assert!(!Rule::Legacy(2).full());
        let rule: Rule = serde_json::from_str(r#"{"full_access":true}"#).unwrap();
        assert_eq!(rule.rights(), (511, true));
        assert!(rule.full());
        assert_eq!(Rule::Full { full_access: false }.rights(), (0, false));
        assert!(
            serde_json::from_str::<Rule>(r#"{"full_access":true,"control":false,"mask":7}"#)
                .is_err()
        );
    }
    #[test]
    fn previous_bridge_path_requires_a_release_bundle_in_applications() {
        let apps = std::path::Path::new("/Users/test/Applications");
        for path in [
            "Orbit.app/Contents/MacOS/Orbit",
            ".Orbit-updates-123/previous-1.2.6.bundle/Contents/MacOS/Orbit",
            ".Orbit-abc/rollback-1.2.7.bundle/Contents/MacOS/Orbit",
        ] {
            assert!(known_location(&apps.join(path), apps));
        }
        for path in [
            "../Orbit.app/Contents/MacOS/Orbit",
            ".Orbit-abc/inactive-test-1.2.8.bundle/Contents/MacOS/Orbit",
            "other/previous-1.2.6.bundle/Contents/MacOS/Orbit",
            "Orbit.app/Contents/MacOS/Other",
        ] {
            assert!(!known_location(&apps.join(path), apps));
        }
    }
}

#[cfg(all(test, target_os = "macos"))]
#[test]
#[ignore = "requires verified running MCP processes with saved full profiles"]
fn verify_local_session_persistence() {
    // Exercise real process identities and disk rules in fresh, isolated receiver
    // states. No socket, hardware, settings writes or live lease operations.
    let receiver: u32 = std::env::var("ORBIT_TEST_RECEIVER")
        .unwrap()
        .parse()
        .unwrap();
    let (_, path, code) = process(receiver).unwrap();
    for entry in std::env::var("ORBIT_TEST_CLIENTS").unwrap().split(',') {
        let (app, pid) = entry.split_once('=').unwrap();
        let id: u32 = pid.parse().unwrap();
        let (parent, exe, hash) = process(id).unwrap();
        assert_eq!(exe, path);
        assert_eq!(hash, code);
        for round in 1..=2 {
            let key = host_identity(parent).expect("verified app");
            assert_eq!(key.split('|').next(), Some(app));
            let read =
                || serde_json::from_slice::<Rules>(&fs::read(rules_path()).unwrap()).unwrap();
            let rules = read();
            let rule = rules.get(&key).expect("saved profile");
            println!("{app} bridge {id} round {round}: {:?}", rule.rights());
            assert!(rule.full());
            let mut st = State {
                background: true,
                connected: true,
                capable: true,
                frame: Some((Instant::now(), Arc::new(image::RgbImage::new(1, 1)))),
                ..Default::default()
            };
            fixture(&mut st);
            let mut client = st.manager.clients.remove(&std::process::id()).unwrap();
            client.nonce = format!("fresh-{round}");
            st.manager.clients.insert(id, client);
            apply_saved(&mut st, id, &key, &rules);
            assert_eq!(st.allowed(id), 511);
            assert!(st.manager.eligible(id));
            assert!(!st.armed);
            st.manager.assign(Some(id));
            st.arm_requested_input(id, |_| {
                host_identity(parent).is_some_and(|k| k == key && read()[&k].full())
            });
            assert!(st.armed && st.auto_input_valid());
            st.manager.assign(None);
            st.expire_input();
            assert!(!st.armed);
        }
    }
}
