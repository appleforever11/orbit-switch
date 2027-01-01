// Menu bar receiver. MCP clients cannot change these settings.
use super::*;
mod profiles;
use profiles::Rule;
#[cfg(target_os = "macos")]
use std::ffi::{CStr, CString, c_char, c_void};
use std::{
    fs,
    os::unix::process::CommandExt,
    process::{Command, Stdio},
};
#[cfg(target_os = "macos")]
unsafe extern "C" {
    fn orbit_bar(ctx: *mut c_void);
    fn orbit_parent(id: i32, path: *mut c_char, hash: *mut u8) -> i32;
    fn orbit_claude_signed(pid: i32, launcher: i32) -> i32;
    fn orbit_team(
        id: i32,
        team: *mut c_char,
        size: i32,
        identifier: *mut c_char,
        capacity: i32,
    ) -> i32;
    fn orbit_disk_identity(
        path: *const c_char,
        hash: *const u8,
        team: *mut c_char,
        size: i32,
    ) -> i32;
}
fn home() -> PathBuf {
    PathBuf::from(std::env::var_os("HOME").expect("HOME"))
}
pub(in crate::dockless) fn root() -> PathBuf {
    home().join(".orbit-usb")
}
fn paused() -> PathBuf {
    root().join("paused")
}
#[cfg(target_os = "macos")]
fn login() -> PathBuf {
    home().join("Library/LaunchAgents/local.orbit.usb.plist")
}
#[cfg(target_os = "macos")]
fn login_enabled() -> bool {
    login().exists()
}
#[cfg(target_os = "linux")]
fn login_enabled() -> bool {
    false
}
fn forget(path: PathBuf) -> Result<()> {
    match fs::remove_file(path) {
        Err(e) if e.kind() != std::io::ErrorKind::NotFound => Err(e.into()),
        _ => Ok(()),
    }
}
#[cfg(target_os = "macos")]
fn toggle_login() -> Result<()> {
    let path = login();
    if path.try_exists()? {
        return forget(path);
    }
    fs::create_dir_all(path.parent().unwrap())?;
    let exe = std::env::current_exe()?
        .to_string_lossy()
        .replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;");
    let mut f = fs::OpenOptions::new()
        .create_new(true)
        .write(true)
        .open(path)?;
    write!(
        f,
        r#"<plist version="1.0"><dict><key>Label</key><string>local.orbit.usb</string><key>ProgramArguments</key><array><string>{exe}</string><string>--background-agent</string></array><key>RunAtLoad</key><true/></dict></plist>"#
    )?;
    Ok(())
}
pub(crate) fn launch(manual: bool) -> Result<()> {
    if manual {
        forget(paused())?;
    }
    ensure!(
        !paused().try_exists()?,
        "Auto-start paused. Start the receiver from Orbit."
    );
    let mut child = Command::new(std::env::current_exe()?)
        .arg("--background-agent")
        .process_group(0)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()?;
    thread::spawn(move || {
        let _ = child.wait();
    });
    Ok(())
}
#[cfg(target_os = "macos")]
fn process(id: u32) -> Option<(u32, String, [u8; 20])> {
    let mut path = [0i8; 4096];
    let mut hash = [0u8; 20];
    let p = unsafe { orbit_parent(id as i32, path.as_mut_ptr(), hash.as_mut_ptr()) };
    if p <= 0 {
        return None;
    }
    Some((
        p as u32,
        unsafe { CStr::from_ptr(path.as_ptr()) }
            .to_str()
            .ok()?
            .to_owned(),
        hash,
    ))
}
#[cfg(target_os = "macos")]
fn current_identity(id: u32) -> Option<String> {
    let (parent, exe, h) = process(id)?;
    let (_, ours, local) = process(std::process::id())?;
    if h != local || exe != ours {
        return None;
    }
    host_identity(parent)
}
// Earlier signed Orbit bridges are eligible only for an explicitly
// saved full profile. Ordinary permissions still require the current build.
fn verified_host(id: u32, rules: &Rules, recheck: bool) -> Option<String> {
    if let Some(k) = current_identity(id) {
        return Some(k);
    }
    let k = profiles::interactive_host(id, recheck)?;
    rules.get(&k).is_some_and(|r| r.full()).then_some(k)
}
pub(super) fn identity(id: u32) -> Option<String> {
    current_identity(id).or_else(|| verified_host(id, &rules(), false))
}
pub(super) fn saved_input(id: Id) -> bool {
    let r = rules();
    verified_host(id, &r, true)
        .and_then(|k| r.get(&k).copied())
        .is_some_and(Rule::full)
}
#[cfg(any(test, target_os = "macos"))]
fn host_name(host: &str) -> Option<&'static str> {
    if host
        .split('/')
        .skip(1)
        .any(|c| matches!(c, "" | "." | ".."))
        || host.contains('|')
    {
        return None;
    }
    ["ChatGPT", "Codex", "ZCode", "Zode"]
        .into_iter()
        .find(|name| host.starts_with(&format!("/Applications/{name}.app/Contents/")))
}
#[cfg(target_os = "macos")]
const CLAUDE_MAIN: &str = "/Applications/Claude.app/Contents/MacOS/Claude";
#[cfg(target_os = "macos")]
const CLAUDE_LAUNCHER: &str = "/Applications/Claude.app/Contents/Helpers/disclaimer";

#[cfg(target_os = "macos")]
fn claude_host(pid: u32) -> Option<String> {
    let first = process(pid)?;
    let launcher = first.1 == CLAUDE_LAUNCHER;
    let main = if launcher { first.0 } else { pid };
    let app = process(main)?;
    if app.1 != CLAUDE_MAIN
        || (launcher && unsafe { orbit_claude_signed(pid as i32, 1) } != 1)
        || unsafe { orbit_claude_signed(main as i32, 0) } != 1
        || process(main)? != app
        || process(pid)? != first
    {
        return None;
    }
    Some(format!("Claude|{CLAUDE_MAIN}|Q6L2SF6YDW"))
}

#[cfg(all(test, target_os = "macos"))]
#[test]
#[ignore = "requires a running Claude Desktop launcher"]
fn live_claude_parent() {
    let parent = std::env::var("ORBIT_TEST_CLAUDE_LAUNCHER_PID")
        .unwrap()
        .parse()
        .unwrap();
    assert_eq!(process(parent).unwrap().1, CLAUDE_LAUNCHER);
    let expected = format!("Claude|{CLAUDE_MAIN}|Q6L2SF6YDW");
    assert_eq!(host_identity(parent), Some(expected.clone()));
    assert_eq!(host_identity(process(parent).unwrap().0), Some(expected));
    assert_eq!(unsafe { orbit_claude_signed(parent as i32, 0) }, 0);
    assert!(claude_host(std::process::id()).is_none());
}

// Keep 2.1 profile keys readable by older receivers. A signed helper can move
// within its own app during an update. Never match by team or MCP label alone.
#[cfg(any(test, target_os = "macos"))]
fn signed_profile(path: &str, team: &str, identifier: &str) -> Option<String> {
    let name = host_name(path)?;
    let expected = match name {
        "ChatGPT" => Some((
            "/Applications/ChatGPT.app/Contents/Resources/codex-cli/CodexCLI.app/Contents/MacOS/codex",
            "2DC432GLL2",
            "codex",
            "/codex",
        )),
        "ZCode" => Some((
            "/Applications/ZCode.app/Contents/Frameworks/ZCode Helper.app/Contents/MacOS/ZCode Helper",
            "8A5X4JJ39T",
            "dev.zcode.app.helper",
            "/ZCode Helper",
        )),
        _ => None,
    };
    let canonical = match expected {
        Some((key, signer, id, suffix))
            if team == signer && identifier == id && path.ends_with(suffix) =>
        {
            key
        }
        // Never let a different helper inherit an approval by occupying the old path.
        Some((key, _, _, _)) if path == key => return None,
        _ => path,
    };
    Some(format!("{name}|{canonical}|{team}"))
}

#[cfg(target_os = "macos")]
fn host_identity(parent: u32) -> Option<String> {
    let first = process(parent)?;
    let (_, host, code) = &first;
    if matches!(host.as_str(), CLAUDE_MAIN | CLAUDE_LAUNCHER) {
        return claude_host(parent);
    }
    let name = host_name(host)?;
    let mut team = [0i8; 32];
    let mut identifier = [0i8; 256];
    let signed = unsafe {
        orbit_team(
            parent as i32,
            team.as_mut_ptr(),
            team.len() as i32,
            identifier.as_mut_ptr(),
            identifier.len() as i32,
        )
    };
    if process(parent)? != first {
        return None;
    }
    if signed != 1 {
        return Some(format!("{name}|{host}|{code:x?}"));
    }
    let team = unsafe { CStr::from_ptr(team.as_ptr()) }.to_str().ok()?;
    let identifier = unsafe { CStr::from_ptr(identifier.as_ptr()) }
        .to_str()
        .ok()?;
    signed_profile(host, team, identifier)
}

#[test]
fn signed_updates_preserve_only_the_expected_helper() {
    for (old, new, team, id) in [
        (
            "/Applications/ChatGPT.app/Contents/Resources/codex-cli/CodexCLI.app/Contents/MacOS/codex",
            "/Applications/ChatGPT.app/Contents/Resources/2027/codex",
            "2DC432GLL2",
            "codex",
        ),
        (
            "/Applications/ZCode.app/Contents/Frameworks/ZCode Helper.app/Contents/MacOS/ZCode Helper",
            "/Applications/ZCode.app/Contents/Frameworks/Versions/2/ZCode Helper",
            "8A5X4JJ39T",
            "dev.zcode.app.helper",
        ),
    ] {
        let expected = signed_profile(old, team, id).unwrap();
        assert_eq!(signed_profile(new, team, id).unwrap(), expected);
        assert!(signed_profile(old, team, "other").is_none());
        assert!(signed_profile(old, "other", id).is_none());
        assert_ne!(signed_profile(new, team, "other").unwrap(), expected);
        assert_ne!(signed_profile(new, "other", id).unwrap(), expected);
        assert!(signed_profile(&new.replace("/Applications/", "/tmp/"), team, id).is_none());
    }
}
#[cfg(target_os = "linux")]
fn current_identity(_: u32) -> Option<String> {
    None
}
#[cfg(target_os = "linux")]
fn load_rules() -> Result<Rules> {
    Ok(Rules::new())
}
#[cfg(target_os = "linux")]
fn save(_: &Rules) -> Result<()> {
    bail!("Linux permissions are session only.")
}
type Rules = BTreeMap<String, Rule>;
fn rules_path() -> PathBuf {
    root().join("trusted-apps.json")
}
// Earlier builds keyed rules on the exact code hash: "Name|/path|[cd, hash]".
#[cfg(any(test, target_os = "macos"))]
fn legacy_key(key: &str) -> Option<(&str, &str, [u8; 20])> {
    let mut parts = key.splitn(3, '|');
    let name = parts.next()?;
    let path = parts.next()?;
    host_name(path).filter(|known| *known == name)?;
    let bytes = parts
        .next()?
        .strip_prefix('[')?
        .strip_suffix(']')?
        .split(", ")
        .map(|b| u8::from_str_radix(b, 16).ok())
        .collect::<Option<Vec<_>>>()?;
    Some((name, path, <[u8; 20]>::try_from(bytes).ok()?))
}
// Each legacy rule moves to its signing team once, and only while its recorded
// hash is still the validly signed binary at that exact path.
#[cfg(target_os = "macos")]
fn carry_legacy(r: &mut Rules) -> bool {
    let legacy = r
        .iter()
        .filter_map(|(k, v)| {
            legacy_key(k).map(|(n, p, h)| (k.clone(), n.to_owned(), p.to_owned(), h, *v))
        })
        .collect::<Vec<_>>();
    let mut moved = false;
    for (k, name, path, hash, rule) in legacy {
        let Ok(path) = CString::new(path) else {
            continue;
        };
        let mut team = [0i8; 32];
        let signed = unsafe {
            orbit_disk_identity(
                path.as_ptr(),
                hash.as_ptr(),
                team.as_mut_ptr(),
                team.len() as i32,
            ) == 1
        };
        if signed
            && let (Ok(team), Ok(path)) = (
                unsafe { CStr::from_ptr(team.as_ptr()) }.to_str(),
                path.to_str(),
            )
        {
            r.remove(&k);
            r.entry(format!("{name}|{path}|{team}")).or_insert(rule);
            moved = true;
        }
    }
    moved
}
#[cfg(target_os = "macos")]
fn load_rules() -> Result<Rules> {
    let mut rules = match fs::read(rules_path()) {
        Ok(bytes) => serde_json::from_slice(&bytes)?,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Rules::new(),
        Err(e) => return Err(e.into()),
    };
    // Persist once after a successful write. A failed write must not
    // silently disable migration for the rest of this receiver lifetime.
    static CARRIED: std::sync::Mutex<bool> = std::sync::Mutex::new(false);
    let mut carried = CARRIED.lock().unwrap_or_else(|e| e.into_inner());
    if !*carried {
        if carry_legacy(&mut rules) {
            save(&rules)?;
        }
        *carried = true;
    }
    Ok(rules)
}
fn rules() -> Rules {
    load_rules().unwrap_or_default()
}
#[cfg(target_os = "macos")]
fn save(r: &Rules) -> Result<()> {
    let mut f = tempfile::NamedTempFile::new_in(root())?;
    serde_json::to_writer(&mut f, r)?;
    f.as_file().sync_all()?;
    f.persist(rules_path())?;
    Ok(())
}
pub(in crate::dockless) fn apply(st: &mut State, id: u32) {
    if !st.background || !st.connected || st.manager.blocked {
        return;
    }
    #[cfg(target_os = "linux")]
    if let Some(host) = st.manager.native.get(&id).filter(|h| h.valid(id))
        && let Some(&(mask, control)) = st.manager.saved.as_ref().and_then(|s| s.get(&host.key))
        && let Some(c) = st.manager.clients.get_mut(&id)
    {
        c.mask = mask;
        c.control = control;
        st.access.mask |= mask;
        if control {
            st.block_manual_input();
        }
    }
    let r = rules();
    if let Some(key) = verified_host(id, &r, true) {
        apply_saved(st, id, &key, &r);
    }
}
fn apply_saved(st: &mut State, id: u32, key: &str, rules: &Rules) {
    if let Some(rule) = rules.get(key).copied()
        && let Some(c) = st.manager.clients.get_mut(&id)
    {
        (c.mask, c.control) = rule.rights();
        st.access.mask |= c.mask;
        st.auto_input_grant(id, rule.full());
    }
}
pub(in crate::dockless) fn restore(st: &mut State) {
    for id in st.manager.clients.keys().copied().collect::<Vec<_>>() {
        apply(st, id)
    }
}
pub(super) fn emergency(st: &mut State) -> Result<()> {
    st.reset_agents();
    if st.background {
        st.manager.blocked = true;
        #[cfg(target_os = "macos")]
        forget(rules_path())?;
        #[cfg(target_os = "linux")]
        if let Some(saved) = st.manager.saved.as_mut() {
            saved.clear();
            linux::persist(saved)?;
        }
    }
    Ok(())
}
fn action(st: &mut State, cmd: &str) -> Result<bool> {
    match cmd {
        "stop" => emergency(st)?,
        #[cfg(target_os = "macos")]
        "login" => toggle_login()?,
        "quit" => {
            ensure!(
                !st.pin() && !st.studio.active(),
                "Finish active transfers and recordings first"
            );
            fs::write(paused(), b"paused")?;
            st.reset_agents();
            return Ok(true);
        }
        "arm" => {
            if st.armed {
                st.block_manual_input()
            } else {
                ensure!(
                    st.capable
                        && st.fresh()
                        && st
                            .manager
                            .clients
                            .values()
                            .any(|c| c.control && c.mask & VIEW != 0),
                    "Grant viewing and May control to an agent first"
                );
                st.allow_manual_input();
            }
        }
        "" => (),
        _ => {
            let (key, op) = cmd.rsplit_once('/').context("Invalid action")?;
            let (pid, token) = key.split_once('/').context("Missing client")?;
            let id = pid.parse::<u32>()?;
            let c = st.manager.clients.get(&id).context("Agent exited")?;
            ensure!(c.nonce == token, "Client changed");
            if op == "full" {
                profiles::remember_full(st, id)?;
            } else if let Some(epoch) = op.strip_prefix("trial-") {
                ensure!(
                    st.background
                        && st.access.epoch == epoch.parse::<u64>()?
                        && st.fresh()
                        && st.capable
                        && !st.armed
                        && st.manager.owner.is_none()
                        && st.manager.queue.is_empty()
                        && !st.pin()
                        && st
                            .manager
                            .clients
                            .values()
                            .all(|v| !v.control && v.mask == 0),
                    "Session changed"
                );
                let c = st.manager.clients.get_mut(&id).unwrap();
                c.mask = VIEW | LIST | GET | RECORD | AUDIO;
                c.control = true;
                st.access.mask = c.mask;
                st.access.epoch += 1;
                st.armed = true;
                st.manager.trial = Some((
                    id,
                    token.to_string(),
                    Instant::now() + Duration::from_secs(300),
                ));
            } else if matches!(op, "view" | "operator" | "revoke") {
                let mut r = load_rules()?;
                let host = profiles::interactive_host(id, true);
                if op == "revoke" {
                    if let Some(k) = &host {
                        r.remove(k);
                    }
                    for (&i, c) in &mut st.manager.clients {
                        if i == id
                            || (host.is_some() && profiles::interactive_host(i, true) == host)
                        {
                            c.mask = 0;
                            c.control = false;
                        }
                    }
                    let revoke_ids = st
                        .manager
                        .clients
                        .iter()
                        .filter(|(_, c)| !c.control)
                        .map(|(i, _)| *i)
                        .collect::<Vec<_>>();
                    for i in revoke_ids {
                        st.auto_input_grant(i, false);
                    }
                    st.disarm();
                    st.access.epoch += 1;
                    st.sweep();
                } else {
                    let key = host.context("Host identity unavailable")?;
                    let level = Rule::Legacy(if op == "operator" { 2 } else { 1 });
                    if r.get(&key) == Some(&level) {
                        r.remove(&key);
                    } else {
                        r.insert(key, level);
                    }
                    st.manager.blocked = false;
                }
                save(&r)?;
            } else {
                ensure!(st.connected, "USB disconnected");
                if op != "control" {
                    ensure!(
                        op.parse::<u32>()
                            .is_ok_and(|bit| LABELS.iter().any(|(b, _)| *b == bit)),
                        "Unknown setting"
                    );
                }
                st.auto_input_grant(id, false);
                let c = st.manager.clients.get_mut(&id).unwrap();
                if op == "control" {
                    c.control = !c.control;
                } else {
                    let bit = op.parse::<u32>()?;
                    ensure!(LABELS.iter().any(|(b, _)| *b == bit), "Unknown permission");
                    c.mask ^= bit;
                    st.access.mask |= bit;
                }
                st.access.epoch += 1;
                if st.manager.owner == Some(id) {
                    st.disarm();
                    st.studio.revoke(0);
                }
                st.sweep();
            }
        }
    }
    Ok(false)
}
pub(super) fn input(st: &State) -> String {
    if let Some((until, ref value)) = st.manager.pad {
        let now = Instant::now();
        if st.armed && until > now {
            return format!("Sending · {value}");
        }
        if now.saturating_duration_since(until) < Duration::from_secs(6) {
            return format!("Last sent · {value}");
        }
    }
    "No agent input held".into()
}
fn snapshot(st: &State) -> Value {
    let m = &st.manager;
    let mut live = BTreeMap::new();
    let mut clients = vec![];
    let r = rules();
    let mut owner = "No owner".to_owned();
    for (&id, c) in &m.clients {
        let host = profiles::interactive_host(id, false);
        let name =
            host.as_deref()
                .and_then(|x| x.split('|').next())
                .unwrap_or(match c.label.as_str() {
                    "codex-mcp-client" => "ChatGPT (Codex)",
                    _ => &c.label,
                });
        let key = format!("{id}/{}/", c.nonce);
        let role = if m.owner == Some(id) {
            owner = format!("{name} #{id}");
            "Owner".into()
        } else if let Some(i) = m.queue.iter().position(|&x| x == id) {
            format!("Waiting #{}", i + 1)
        } else if c.mask != 0 {
            "Observer".into()
        } else {
            if c.control {
                "May request control".into()
            } else {
                "No grants".into()
            }
        };
        let busy = m
            .busy
            .as_ref()
            .filter(|x| x.0 == id)
            .map(|x| x.1.as_str())
            .or_else(|| {
                m.file_op
                    .as_ref()
                    .filter(|x| x.0 == id)
                    .map(|x| x.1.as_str())
            })
            .unwrap_or("");
        live.insert(key.clone(), format!("{name} #{id} · {role} {busy}"));
        let mut choices = vec![json!(["May control", "control", c.control])];
        let mut rights = vec![];
        if c.control {
            rights.push("May control");
        }
        for (b, l) in LABELS {
            let yes = c.mask & st.access.mask & b != 0;
            choices.push(json!([l, b.to_string(), yes]));
            if yes {
                rights.push(l);
            }
        }
        clients.push(json!({"key":key,"host":if host.is_some(){"Verified app · remember applies to new sessions"}else{"Session only · unverified display name"},"trustedHost":host.is_some(),"full":host.as_ref().and_then(|k|r.get(k)).is_some_and(|p|p.full()),"remember":host.as_ref().and_then(|k|r.get(k)).copied().map(Rule::legacy).unwrap_or(0),"profile":host.as_ref().and_then(|k|r.get(k)).is_some_and(|v|matches!(v,Rule::Profile{..})),"choices":choices,"rights":if rights.is_empty(){"No access".into()}else{rights.join(" · ")}}));
    }
    let mode = if !st.connected {
        "Offline"
    } else if !st.fresh() {
        "Waiting for video"
    } else if st.studio.active() {
        match st.studio.droplet_recording() {
            "Paused" => "● Paused",
            "Saving" => "Saving MP4",
            _ => "● Recording",
        }
    } else if m.owner.is_some() {
        "Owner"
    } else if m.clients.values().any(|c| c.mask & VIEW != 0) {
        "View enabled"
    } else {
        "Connected"
    };
    let pad = st.input_label();
    let title = if m.owner.is_some() {
        format!(
            "Orbit · {}{}",
            if st.studio.active() { "● " } else { "" },
            owner
        )
    } else {
        format!("Orbit · {mode}")
    };
    json!({"title":title,"input":input(st),"summary":format!("{mode} · {owner} · {pad}"),"live":live,"clients":clients,"connected":st.connected,"ready":st.armed||st.capable&&st.fresh(),"armed":st.armed,"login":login_enabled()})
}
#[cfg(target_os = "macos")]
struct Bar {
    session: Shared,
    error: String,
}
#[cfg(target_os = "macos")]
#[unsafe(no_mangle)]
unsafe extern "C" fn orbit_snapshot(ctx: *mut c_void, raw: *const c_char) -> *mut c_char {
    let bar = unsafe { &mut *ctx.cast::<Bar>() };
    let mut st = bar.session.data.lock().unwrap();
    let mut quit = false;
    if !raw.is_null() {
        let cmd = unsafe { CStr::from_ptr(raw) }.to_str().unwrap_or("");
        bar.error.clear();
        match action(&mut st, cmd) {
            Ok(q) => quit = q,
            Err(e) => bar.error = e.to_string(),
        }
    }
    let mut v = snapshot(&st);
    v["epoch"] = json!(st.access.epoch);
    v["quit"] = json!(quit);
    v["error"] = json!(bar.error);
    CString::new(v.to_string()).unwrap().into_raw()
}
#[cfg(target_os = "macos")]
#[unsafe(no_mangle)]
unsafe extern "C" fn orbit_free_snapshot(p: *mut c_char) {
    drop(unsafe { CString::from_raw(p) });
}
pub(crate) fn background() {
    if paused().exists() {
        return;
    }
    let mut panel = PanelState::default();
    panel.start(true);
    let Some(session) = panel.session.clone() else {
        return;
    };
    #[cfg(target_os = "linux")]
    {
        session.data.lock().unwrap().manager.saved = linux::load().ok();
    }
    let worker = session.clone();
    let _maintenance = thread::spawn(move || {
        while !worker.done.load(Ordering::Acquire) {
            {
                let mut st = worker.data.lock().unwrap();
                if let Some((i, ref nonce, end)) = st.manager.trial
                    && (Instant::now() >= end
                        || !st.manager.clients.get(&i).is_some_and(|v| {
                            &v.nonce == nonce && unsafe { kill(i as i32, 0) } == 0
                        }))
                {
                    st.reset_agents();
                }
                st.sweep();
                st.studio.poll();
                st.keep_pad();
            }
            thread::sleep(Duration::from_millis(100));
        }
    });
    #[cfg(target_os = "macos")]
    {
        let mut bar = Bar {
            session,
            error: String::new(),
        };
        unsafe { orbit_bar((&mut bar as *mut Bar).cast()) }
    }
    #[cfg(target_os = "linux")]
    {
        // No AppKit run loop. Keep PanelState and its exclusive lock alive
        // until Pause or a process shutdown. Its Drop handler neutralizes USB.
        use std::sync::atomic::AtomicBool;
        static QUIT: AtomicBool = AtomicBool::new(false);
        extern "C" fn quit(_: libc::c_int) {
            QUIT.store(true, Ordering::Release);
        }
        // SAFETY: the handler performs only one lock-free atomic store.
        unsafe {
            libc::signal(libc::SIGTERM, quit as *const () as libc::sighandler_t);
            libc::signal(libc::SIGINT, quit as *const () as libc::sighandler_t);
        }
        while !session.done.load(Ordering::Acquire)
            && !QUIT.load(Ordering::Acquire)
            && !_maintenance.is_finished()
        {
            thread::sleep(Duration::from_millis(100));
        }
        session.done.store(true, Ordering::Release);
        let _ = _maintenance.join();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn shows_held_and_recent_input_and_enforces_arming() {
        let mut st = State::default();
        fixture(&mut st);
        let id = std::process::id();
        st.connected = true;
        st.capable = true;
        st.access.mask = VIEW;
        st.frame = Some((Instant::now(), Arc::new(image::RgbImage::new(2, 2))));
        assert!(action(&mut st, "arm").is_err());
        assert!(action(&mut st, &format!("{id}/wrong/control")).is_err());
        action(&mut st, &format!("{id}/fixture/control")).unwrap();
        assert!(!st.armed);
        assert_eq!(st.manager.owner, None);
        st.manager.assign(Some(id));
        action(&mut st, "arm").unwrap();
        let cmd = json!({"buttons":["A","R"],"lx":0.5,"hold_ms":1000});
        st.track_input(&cmd, report(&cmd).unwrap());
        let display = dashboard(&st).to_string();
        assert!(display.contains("May control") && !display.contains("fixture"));
        let v = snapshot(&st);
        assert!(
            v["title"]
                .as_str()
                .unwrap()
                .contains(&format!("test #{id}"))
        );
        assert!(v["input"].as_str().unwrap().contains("A + R + lx 0.50"));
        assert!(
            v["clients"][0]["rights"]
                .as_str()
                .unwrap()
                .contains("May control")
        );
        action(&mut st, "stop").unwrap();
        assert!(input(&st).starts_with("Last sent"));
        assert!(!st.armed && st.manager.owner.is_none() && st.allowed(id) == 0);
    }
    #[test]
    fn legacy_rules_parse_and_stay_bound_to_their_recorded_hash() {
        let hash = [
            0x45, 0xba, 0xc2, 0x8c, 0xc9, 0x51, 0x41, 0x4c, 0xba, 0x21, 0x3a, 0x1f, 0x9a, 0xd7,
            0x1a, 0xca, 0x3, 0x3f, 0x81, 0x76,
        ];
        let host = "/Applications/ZCode.app/Contents/Frameworks/ZCode Helper.app/Contents/MacOS/ZCode Helper";
        // The exact Debug form earlier builds wrote for a code directory hash.
        assert_eq!(
            legacy_key(&format!("ZCode|{host}|{hash:x?}")),
            Some(("ZCode", host, hash))
        );
        // A team key is not legacy. Neither is another app at this path.
        assert!(legacy_key(&format!("ZCode|{host}|ABCDEF1234")).is_none());
        assert!(legacy_key(&format!("Zode|{host}|{hash:x?}")).is_none());
        assert!(
            legacy_key(&format!(
                "ZCode|/Applications/Other.app/Contents/MacOS/Other|{hash:x?}"
            ))
            .is_none()
        );
    }
    #[test]
    fn rejects_ambiguous_host_paths() {
        assert_eq!(
            host_name("/Applications/ChatGPT.app/Contents/Resources/codex"),
            Some("ChatGPT")
        );
        for p in [
            "/Applications/ZCode.app/Contents/../../Other",
            "/Applications/ChatGPT.app/Contents/|name",
            "/Applications/Codex.app/Contents//other",
        ] {
            assert!(host_name(p).is_none());
        }
    }
    #[cfg(target_os = "macos")]
    #[test]
    #[ignore = "Explicit read-only verification of a running host"]
    fn verified_running_host_matches_disk() {
        let pid = std::env::var("ORBIT_TEST_HOST_PID")
            .unwrap()
            .parse()
            .unwrap();
        let (_, path, hash) = process(pid).unwrap();
        let host = host_identity(pid).unwrap();
        let mut team = [0i8; 32];
        let p = CString::new(path).unwrap();
        assert_eq!(
            unsafe { orbit_disk_identity(p.as_ptr(), hash.as_ptr(), team.as_mut_ptr(), 32) },
            1
        );
        let name = unsafe { CStr::from_ptr(team.as_ptr()) }.to_str().unwrap();
        assert!(host.ends_with(&format!("|{name}")));
        let mut bad = hash;
        bad[0] ^= 1;
        assert_eq!(
            unsafe { orbit_disk_identity(p.as_ptr(), bad.as_ptr(), team.as_mut_ptr(), 32) },
            0
        );
    }
    #[test]
    fn disconnect_preserves_service_and_clears_grants() {
        let inner = Inner::default();
        let id = std::process::id();
        {
            let mut st = inner.data.lock().unwrap();
            fixture(&mut st);
            st.connected = true;
            st.armed = true;
            st.access.mask = VIEW;
            st.manager.assign(Some(id));
            st.manager.queue.push_back(id);
        }
        inner.disconnect();
        let st = inner.data.lock().unwrap();
        assert!(!st.armed && !st.connected && !inner.done.load(Ordering::Acquire));
        assert!(st.manager.owner.is_none() && st.manager.queue.is_empty() && st.allowed(id) == 0);
    }
    #[test]
    #[cfg(target_os = "macos")]
    #[ignore = "Run with an isolated temporary HOME"]
    fn isolated_preferences_and_lock() {
        assert!(home().join("test-only").exists());
        let (_listener, path, lock) = socket().unwrap();
        assert!(socket().is_err());
        assert!(path.exists());
        drop(_listener);
        drop(lock);
        let _reopened = socket().unwrap();
        toggle_login().unwrap();
        assert!(login().exists());
        assert!(
            Command::new("/usr/bin/plutil")
                .arg("-lint")
                .arg(login())
                .status()
                .unwrap()
                .success()
        );
        toggle_login().unwrap();
        assert!(!login().exists());
        let mut st = State {
            background: true,
            ..Default::default()
        };
        fixture(&mut st);
        save(&Rules::from([("test".to_string(), Rule::Legacy(2))])).unwrap();
        assert_eq!(rules()["test"], Rule::Legacy(2));
        st.connected = true;
        restore(&mut st);
        assert!(!st.manager.eligible(std::process::id()));
        action(&mut st, "stop").unwrap();
        assert!(rules().is_empty());
        assert!(action(&mut st, "quit").unwrap());
        assert!(launch(false).is_err());
    }
}

// The desktop panel watches the existing receiver without becoming an MCP client.
// Send display strings only. Session nonces and trust identifiers stay in the receiver.
pub(in crate::dockless) fn dashboard(st: &State) -> Value {
    let v = snapshot(st);
    let rows = v["clients"]
        .as_array()
        .unwrap()
        .iter()
        .map(|c| {
            let key = c["key"].as_str().unwrap();
            json!([v["live"][key], c["rights"]])
        })
        .collect::<Vec<_>>();
    json!({"summary":v["summary"],"input":v["input"],"rows":rows})
}
fn droplet_state(st: &State) -> Value {
    let mut v = dashboard(st);
    let m = &st.manager;
    let owner = m.owner.and_then(|id| {
        m.clients.get(&id).map(|c| {
            let host = profiles::interactive_host(id, false);
            let name = host
                .as_deref()
                .and_then(|key| key.split('|').next())
                .unwrap_or(match c.label.as_str() {
                    "codex-mcp-client" => "ChatGPT",
                    s => s,
                });
            format!("{name} #{id}")
        })
    });
    let files = if !st.connected {
        "Offline"
    } else if let Some((_, op)) = &m.file_op {
        match op.as_str() {
            "download_file" => "Downloading",
            "upload_file" | "replace_file" => "Uploading",
            "list_directory" => "Browsing",
            _ => "Updating",
        }
    } else if st.browser_busy || m.files {
        "Active"
    } else if let Some((t, success)) = m.recent_file
        && t.elapsed() < Duration::from_secs(4)
    {
        if success { "Completed" } else { "Failed" }
    } else {
        "Idle"
    };
    v["connected"] = json!(st.connected);
    v["fresh"] = json!(st.fresh());
    v["owner"] = json!(owner);
    v["armed"] = json!(st.armed);
    v["recording"] = json!(st.studio.droplet_recording());
    v["files"] = json!(files);
    if let Some((id, op)) = &m.file_op {
        v["transferAgent"] = json!(audit::actor(m, *id));
        if matches!(
            op.as_str(),
            "download_file" | "upload_file" | "replace_file"
        ) {
            v["bytes"] = json!(m.copy_bytes.unwrap_or((0, 0)));
        }
    }
    v["queue"] = json!(m.queue.len());
    v["grants"] = json!(
        st.armed
            || m.owner.is_some()
            || !m.queue.is_empty()
            || m.clients.values().any(|c| c.control || c.mask != 0)
            || (cfg!(target_os = "macos") && rules_path().exists())
    );
    v
}
#[cfg(target_os = "macos")]
pub(in crate::dockless) fn droplet(peer: &UnixStream, s: &Shared, stop: bool) -> Result<Value> {
    if stop {
        let (_, host, _) = process(pid(peer)?).context("Missing app identity")?;
        ensure!(
            host == "/Applications/Droppy.app/Contents/MacOS/Droppy",
            "Only installed Droppy may stop agent access"
        );
    }
    let mut st = s.data.lock().unwrap();
    if stop {
        emergency(&mut st)?;
        if !st.background {
            forget(rules_path())?;
        }
    }
    let mut v = access_view(&st);
    drop(st);
    if stop {
        audit::append("Droppy", "Stop agents", &Value::Null, "OK");
    }
    if let Ok(id) = pid(peer)
        && process(id).is_some_and(|p| p.1 == "/Applications/Droppy.app/Contents/MacOS/Droppy")
        && unsafe { orbit_signed_droppy(id as i32) }
    {
        v["history"] = json!(audit::recent());
    }
    Ok(v)
}
#[cfg(test)]
#[test]
fn droplet_status_and_stop() {
    let mut st = State::default();
    fixture(&mut st);
    let id = std::process::id();
    st.connected = true;
    st.armed = true;
    st.manager.assign(Some(id));
    st.manager.file_op = Some((id, "upload_file".into()));
    let v = droplet_state(&st);
    assert_eq!(v["files"], "Uploading");
    assert_eq!(v["owner"], format!("test #{id}"));
    assert_eq!(v["recording"], "Off");
    assert!(!v.to_string().contains("fixture"));
    emergency(&mut st).unwrap();
    assert_eq!(droplet_state(&st)["armed"], false);
    assert!(droplet_state(&st)["owner"].is_null());
    let (a, _b) = UnixStream::pair().unwrap();
    assert!(droplet(&a, &Arc::new(Inner::default()), true).is_err());
}

#[cfg(test)]
#[test]
fn review_is_explicit_read_only_and_revocable() {
    let mut st = State::default();
    fixture(&mut st);
    let id = std::process::id();
    st.manager.clients.get_mut(&id).unwrap().mask = 0;
    st.background = true;
    st.connected = true;
    st.capable = true;
    st.frame = Some((Instant::now(), Arc::new(image::RgbImage::new(2, 2))));
    let key = format!("{id}/fixture/trial-0");
    assert!(action(&mut st, &format!("{id}/wrong/trial-0")).is_err());
    assert!(action(&mut st, &format!("{id}/fixture/trial-2")).is_err());
    assert!(!st.armed && st.allowed(id) == 0);
    action(&mut st, &key).unwrap();
    assert_eq!(st.allowed(id), VIEW | GET | LIST | AUDIO | RECORD);
    assert!(st.armed && st.manager.eligible(id) && st.manager.owner.is_none());
    assert!(action(&mut st, &key).is_err());
    st.reset_agents();
    assert!(st.manager.trial.is_none() && !st.armed && st.allowed(id) == 0);
    assert!(action(&mut st, &key).is_err());
}

#[cfg(target_os = "linux")]
pub(in crate::dockless) fn droplet(_: &UnixStream, _: &Shared, _: bool) -> Result<Value> {
    bail!("Use Agent control in Orbit.")
}
#[cfg(target_os = "linux")]
pub(in crate::dockless) fn change_from_droppy(
    _: &UnixStream,
    _: &Shared,
    _: &Value,
) -> Result<Value> {
    bail!("Use Agent control in Orbit.")
}
fn session_key(c: &Client) -> String {
    use sha2::{Digest, Sha256};
    format!("{:x}", Sha256::digest(c.nonce.as_bytes()))
}
fn can_trial(st: &State) -> bool {
    st.background
        && st.fresh()
        && st.capable
        && !st.armed
        && st.manager.owner.is_none()
        && st.manager.queue.is_empty()
        && st.manager.trial.is_none()
        && !st.pin()
        && st
            .manager
            .clients
            .values()
            .all(|v| !v.control && v.mask == 0)
}
fn access_view(st: &State) -> Value {
    let mut v = droplet_state(st);
    if !st.background {
        return v;
    }
    let m = &st.manager;
    let saved = rules();
    let catalog = profiles::Catalog::collect(st, &saved, false);
    v["profiles"] = catalog.view(&saved);
    v["autoInputPaused"] = json!(m.auto_input_paused);
    let clients=m.clients.iter().map(|(&id,c)|{
        let host=catalog.by_id.get(&id).cloned();
        let name=host.as_deref().and_then(|k|k.split('|').next()).unwrap_or(match c.label.as_str(){"codex-mcp-client"=>"ChatGPT",s=>s});
        let role=if m.owner==Some(id){"Owner".into()}else if let Some(i)=m.queue.iter().position(|x|*x==id){format!("Waiting #{}",i+1)}else if c.mask!=0{"Observer".into()}else if c.control{"Eligible".into()}else{"No grants".into()};
        let remaining=m.trial.as_ref().filter(|t|t.0==id).map(|t|t.2.saturating_duration_since(Instant::now()).as_secs());
        json!({"id":id,"name":name,"role":role,"session":session_key(c),"mask":st.allowed(id),"control":c.control,"remaining":remaining,"fullAccess":host.as_ref().and_then(|k|saved.get(k)).is_some_and(|p|p.full()),"trusted":host.is_some(),"profileKey":host.as_ref().and_then(|k|catalog.handle(k)),"saved":host.as_ref().and_then(|k|saved.get(k)).copied().map(Rule::legacy).unwrap_or_default()})
    }).collect::<Vec<_>>();
    v["agents"] = json!(clients);
    v["epoch"] = json!(st.access.epoch);
    v["generation"] = json!(m.generation);
    v["canTrial"] = json!(can_trial(st));
    v
}
// The signed desktop receives a display-only projection. The raw session,
// profile handles, trust identifiers, and permission editor stay on the receiver.
pub(in crate::dockless) fn desktop_dashboard(st: &State) -> Value {
    let v = access_view(st);
    let mut owner = Value::Null;
    let agents = v["agents"]
        .as_array()
        .into_iter()
        .flatten()
        .map(|a| {
            let id = a["id"].as_u64().unwrap_or_default() as Id;
            let name = a["name"].as_str().unwrap_or("Agent");
            if st.manager.owner == Some(id) {
                owner = json!(format!("{name} #{id}"));
            }
            json!({
                "id":id,"name":name,"role":a["role"],"control":a["control"],
                "mask":a["mask"],"fullAccess":a["fullAccess"],"trusted":a["trusted"],
                "activity":st.manager.clients.get(&id).map(|c|c.activity.as_str()).unwrap_or("")
            })
        })
        .collect::<Vec<_>>();
    #[cfg_attr(target_os = "macos", allow(unused_mut))]
    let mut projection = json!({
        "summary":v["summary"],"input":v["input"],"rows":v["rows"],
        "owner":owner,"agents":agents,"armed":st.armed,"queue":st.manager.queue.len(),
        "grants":v["grants"],"generation":st.manager.generation,
        "revision":desktop_revision(st),"history":audit::display(),
        "scopes":LABELS,"inputSupported":st.capable
    });
    #[cfg(target_os = "linux")]
    if let Some(saved) = &st.manager.saved {
        projection["nativeSaved"] = json!(saved);
        if !saved.is_empty() {
            projection["grants"] = json!(true);
        }
        for a in projection["agents"].as_array_mut().into_iter().flatten() {
            if let Some(host) = st
                .manager
                .native
                .get(&(a["id"].as_u64().unwrap_or_default() as Id))
            {
                a["native"] = json!(host.key);
            }
        }
    }
    projection
}

// A PID can be reused without a control handoff. Bind the button to the
// displayed roster and grants too, without transmitting any session nonce.
fn desktop_revision(st: &State) -> String {
    use sha2::{Digest, Sha256};
    let mut hash = Sha256::new();
    #[cfg(target_os = "linux")]
    {
        hash.update(st.desktop_token.as_bytes());
        hash.update(serde_json::to_vec(&st.manager.saved).unwrap_or_default());
        for (id, h) in &st.manager.native {
            hash.update(id.to_le_bytes());
            hash.update(h.key.as_bytes());
        }
    }
    hash.update(st.access.epoch.to_le_bytes());
    hash.update(st.manager.generation.to_le_bytes());
    for (id, c) in &st.manager.clients {
        hash.update(id.to_le_bytes());
        hash.update(session_key(c).as_bytes());
        hash.update(c.mask.to_le_bytes());
        hash.update([u8::from(c.control)]);
    }
    format!("{:x}", hash.finalize())
}

// Called only after the desktop peer and attachment have been checked.
// Existing user grants remain the sole authority for a handoff.
pub(in crate::dockless) fn desktop_action(st: &mut State, cmd: &Value) -> Result<()> {
    st.sweep();
    match cmd["action"].as_str() {
        Some("stop_agents") => emergency(st),
        #[cfg(target_os = "linux")]
        Some("session_access" | "session_input") => linux_access(st, cmd),
        Some("give_control") => {
            ensure!(
                cmd["generation"].as_u64() == Some(st.manager.generation)
                    && cmd["revision"] == desktop_revision(st),
                "Agent session changed. Check the current owner."
            );
            ensure!(
                !st.manager.blocked && st.fresh() && !st.pin() && !st.browser_busy,
                "Wait for a fresh picture and finish current work first."
            );
            let id = Id::try_from(cmd["id"].as_u64().context("Missing agent")?)?;
            ensure!(
                id != 0 && st.manager.eligible(id),
                "Agent cannot request control."
            );
            let c = st.manager.clients.get(&id).context("Agent exited")?;
            let give = json!({"action":"give","id":id,"session":session_key(c),"epoch":st.access.epoch,"generation":st.manager.generation});
            access_change(st, &give)
        }
        _ => bail!("Unsupported desktop agent action"),
    }
}
// Scope changes are available only through the verified desktop socket.
// The bridge's name is a display hint. Bind approval to this exact roster,
// USB attachment, owner generation and agent instance. Saving requires an
// explicit desktop choice and a second check of the originating executable.
#[cfg(target_os = "linux")]
fn linux_access(st: &mut State, cmd: &Value) -> Result<()> {
    ensure!(
        st.background
            && st.connected
            && cmd["generation"].as_u64() == Some(st.manager.generation)
            && cmd["revision"] == desktop_revision(st),
        "Session changed. Review agent permissions again."
    );
    if cmd["action"] == "session_input" {
        let enable = cmd["enabled"].as_bool().context("Missing input choice")?;
        ensure!(
            enable != st.armed,
            "USB input changed. Refresh agent controls."
        );
        if enable {
            ensure!(
                !st.manager.blocked && !st.pin() && !st.browser_busy,
                "Finish active work first."
            );
            action(st, "arm")?;
        } else {
            st.block_manual_input();
        }
        st.access.epoch += 1;
        return Ok(());
    }
    let id = Id::try_from(cmd["id"].as_u64().context("Missing agent")?)?;
    let mask = u32::try_from(cmd["mask"].as_u64().context("Missing permissions")?)?;
    let control = cmd["control"].as_bool().context("Missing control choice")?;
    let known = LABELS.iter().fold(0_u32, |acc, (bit, _)| acc | bit);
    ensure!(mask & !known == 0, "Unknown permission.");
    ensure!(
        id != 0 && st.manager.clients.contains_key(&id),
        "Agent exited."
    );
    ensure!(
        !st.pin() && !st.browser_busy,
        "Finish active work or use Emergency Stop."
    );
    if cmd["remember"] == true {
        let host = st
            .manager
            .native
            .get(&id)
            .filter(|h| h.valid(id))
            .context("Native identity unavailable")?;
        ensure!(
            cmd["native"] == host.key && (mask != 0 || control),
            "Review native client"
        );
        let key = host.key.clone();
        change_native(st, &key, Some((mask, control)))?;
    }
    let c = st.manager.clients.get_mut(&id).context("Agent exited")?;
    if (mask, control) == (c.mask, c.control) {
        return Ok(());
    }
    let was_controller = c.control;
    c.mask = mask;
    c.control = control;
    // Never let a previously armed receiver silently enable a new controller.
    if st.manager.owner == Some(id) || was_controller || control {
        st.block_manual_input();
    }
    st.auto_input_grant(id, false);
    st.manager.blocked = false;
    st.access.remove_baseline(id);
    st.access.mask = st
        .manager
        .clients
        .values()
        .fold(0, |bits, client| bits | client.mask);
    st.access.epoch += 1;
    st.sweep();
    Ok(())
}

#[cfg(target_os = "linux")]
fn change_native(st: &mut State, key: &str, value: Option<(u32, bool)>) -> Result<()> {
    let mut saved = st
        .manager
        .saved
        .clone()
        .context("Native profile storage unavailable")?;
    if let Some(rights) = value {
        saved.insert(key.into(), rights);
    } else {
        ensure!(saved.remove(key).is_some(), "Profile unavailable");
    }
    linux::persist(&saved)?;
    st.manager.saved = Some(saved);
    st.access.epoch += 1;
    for (&id, h) in &st.manager.native {
        if h.key == key
            && let Some(c) = st.manager.clients.get_mut(&id)
        {
            c.control = false;
            c.mask = 0;
            st.access.remove_baseline(id);
        }
    }
    st.block_manual_input();
    st.sweep();
    Ok(())
}
#[cfg(target_os = "linux")]
pub(in crate::dockless) fn forget_native(st: &mut State, cmd: &Value) -> Result<()> {
    ensure!(
        st.background
            && cmd["token"].as_str() == Some(st.desktop_token.as_str())
            && cmd["revision"] == desktop_revision(st)
            && !st.pin()
            && !st.browser_busy,
        "Receiver changed or busy."
    );
    change_native(st, cmd["native"].as_str().context("Missing profile")?, None)
}
#[cfg(target_os = "linux")]
pub(in crate::dockless) fn pause(s: &Shared, st: &mut State, cmd: &Value) -> Result<()> {
    ensure!(
        st.background
            && cmd["token"].as_str() == Some(st.desktop_token.as_str())
            && cmd["revision"] == desktop_revision(st),
        "Receiver changed. Review current activity."
    );
    ensure!(
        !st.browser_busy && !st.pin() && !st.studio.active(),
        "Finish active transfers and recordings first."
    );
    action(st, "quit")?;
    s.done.store(true, Ordering::Release);
    Ok(())
}
fn access_change(st: &mut State, cmd: &Value) -> Result<()> {
    ensure!(
        st.background
            && cmd["epoch"].as_u64() == Some(st.access.epoch)
            && cmd["generation"].as_u64() == Some(st.manager.generation),
        "State changed · review access"
    );
    let id = u32::try_from(cmd["id"].as_u64().context("Missing client")?)?;
    if id == 0 {
        return profiles::change(st, cmd);
    }
    let c = st.manager.clients.get(&id).context("Agent exited")?;
    ensure!(cmd["session"] == session_key(c), "Session changed");
    let prefix = format!("{id}/{}/", c.nonce);
    let op = text(cmd, "action")?;
    match op.as_str() {
        "test" => {
            ensure!(can_trial(st), "Session busy");
            action(st, &format!("{prefix}trial-{}", st.access.epoch))?;
        }
        "revoke" => {
            action(st, &format!("{prefix}revoke"))?;
        }
        "disarm" => {
            st.block_manual_input();
            st.access.epoch += 1;
        }
        "arm" => {
            ensure!(!st.armed, "Already armed");
            action(st, "arm")?;
            st.access.epoch += 1;
        }
        "give" => {
            ensure!(
                st.fresh() && !st.pin() && c.control && st.manager.owner != Some(id),
                "Check access and finish active work first"
            );
            st.neutral();
            st.manager.assign(Some(id));
        }
        other => {
            let (key, val) = other.split_once(':').context("Unknown setting")?;
            ensure!(matches!(val, "0" | "1"), "Invalid setting");
            let yes = val == "1";
            if matches!(key, "remember" | "eligible") {
                let k = identity(id).context("Unrecognized app")?;
                let mut r = load_rules()?;
                match (key, yes) {
                    ("remember", false) => {
                        r.remove(&k);
                    }
                    ("eligible", true) => {
                        r.insert(k, Rule::Legacy(2));
                    }
                    _ => {
                        r.insert(k, Rule::Legacy(1));
                    }
                }
                save(&r)?;
                st.access.epoch += 1;
                st.manager.blocked = false;
            } else {
                let current = if key == "control" {
                    c.control
                } else {
                    let bit = key.parse::<u32>()?;
                    ensure!(LABELS.iter().any(|x| x.0 == bit), "Unknown permission");
                    c.mask & bit != 0
                };
                if current != yes {
                    action(st, &format!("{prefix}{key}"))?;
                }
            }
        }
    }
    Ok(())
}
#[cfg(target_os = "macos")]
unsafe extern "C" {
    fn orbit_signed_droppy(id: i32) -> bool;
}
#[cfg(target_os = "macos")]
pub(in crate::dockless) fn change_from_droppy(
    peer: &UnixStream,
    s: &Shared,
    cmd: &Value,
) -> Result<Value> {
    let id = pid(peer)?;
    ensure!(
        process(id).is_some_and(|p| p.1 == "/Applications/Droppy.app/Contents/MacOS/Droppy")
            && unsafe { orbit_signed_droppy(id as i32) },
        "Signed Droppy required"
    );
    let mut st = s.data.lock().unwrap();
    st.sweep();
    let result = access_change(&mut st, cmd);
    audit::append(
        "Droppy",
        "Permission change",
        cmd,
        if result.is_ok() { "OK" } else { "Denied" },
    );
    let mut v = access_view(&st);
    if let Err(e) = result {
        v["notice"] = json!(e.to_string());
    }
    Ok(v)
}

#[cfg(test)]
#[test]
fn droppy_panel_actions() {
    let mut st = State::default();
    fixture(&mut st);
    let id = std::process::id();
    st.background = true;
    st.connected = true;
    st.capable = true;
    st.frame = Some((Instant::now(), Arc::new(image::RgbImage::new(2, 2))));
    st.manager.clients.get_mut(&id).unwrap().mask = 0;
    let change = |s: &State, op: &str| json!({"epoch":s.access.epoch,"generation":s.manager.generation,"id":id,"session":session_key(&s.manager.clients[&id]),"action":op});
    let old = change(&st, "test");
    for key in [
        "1:1",
        "control:1",
        "give",
        "arm",
        "disarm",
        "4:1",
        "4:0",
        "control:0",
        "1:0",
    ] {
        let cmd = change(&st, key);
        access_change(&mut st, &cmd).unwrap();
    }
    assert!(access_change(&mut st, &old).is_err());
    assert!(can_trial(&st));
    let cmd = change(&st, "test");
    access_change(&mut st, &cmd).unwrap();
    assert!(st.armed && st.allowed(id) == VIEW | LIST | GET | RECORD | AUDIO);
    assert!(access_view(&st)["agents"][0]["remaining"].is_number());
    let stale = change(&st, "8:1");
    st.reset_agents();
    assert!(access_change(&mut st, &stale).is_err());
    assert!(!st.armed && st.allowed(id) == 0);
    let (a, _b) = UnixStream::pair().unwrap();
    assert!(change_from_droppy(&a, &Arc::new(Inner::default()), &cmd).is_err());
}

#[cfg(test)]
#[test]
fn desktop_handoff_verifies_current_roster_and_existing_grants() {
    let mut st = State {
        background: true,
        connected: true,
        capable: true,
        frame: Some((Instant::now(), Arc::new(image::RgbImage::new(3, 2)))),
        ..Default::default()
    };
    fixture(&mut st);
    let id = std::process::id();
    let cmd = |st: &State| json!({"action":"give_control","id":id,"revision":desktop_revision(st),"generation":st.manager.generation});
    let refused = cmd(&st);
    assert!(desktop_action(&mut st, &refused).is_err());
    assert!(st.manager.owner.is_none());
    let c = st.manager.clients.get_mut(&id).unwrap();
    c.control = true;
    c.activity = "Checking a menu".into();
    st.access.mask = VIEW;
    let stale = cmd(&st);
    st.manager.clients.get_mut(&id).unwrap().nonce = "changed".into();
    assert!(desktop_action(&mut st, &stale).is_err());
    let give = cmd(&st);
    st.manager.files = true;
    assert!(desktop_action(&mut st, &give).is_err());
    st.manager.files = false;
    assert!(desktop_action(&mut st, &json!({"action":"control","id":id})).is_err());
    desktop_action(&mut st, &give).unwrap();
    let view = desktop_dashboard(&st);
    assert_eq!(view["agents"][0]["activity"], "Checking a menu");
    assert_eq!(view["agents"][0]["role"], "Owner");
    assert_eq!(view["agents"][0]["mask"], VIEW);
    assert_eq!(view["owner"], format!("test #{id}"));
    assert_eq!(view["armed"], false);
    assert!(view["agents"][0].get("session").is_none());
    assert!(view["agents"][0].get("profileKey").is_none());
    assert!(!view.to_string().contains("changed"));
    assert!(desktop_action(&mut st, &give).is_err());
}

#[cfg(all(target_os = "linux", test))]
mod linux_tests {
    use super::*;
    fn session() -> (State, Id) {
        let mut st = State {
            background: true,
            connected: true,
            capable: true,
            desktop_token: "attachment".into(),
            frame: Some((Instant::now(), Arc::new(image::RgbImage::new(2, 2)))),
            ..Default::default()
        };
        fixture(&mut st);
        let id = std::process::id();
        st.manager.clients.get_mut(&id).unwrap().mask = 0;
        (st, id)
    }
    fn permissions(st: &State, id: Id, mask: u32, control: bool) -> Value {
        json!({"action":"session_access","generation":st.manager.generation,
            "revision":desktop_revision(st),"id":id,"mask":mask,"control":control})
    }
    fn arm(st: &State) -> Value {
        json!({"action":"session_input","generation":st.manager.generation,
            "revision":desktop_revision(st),"enabled":true})
    }
    #[test]
    fn only_explicit_session_access_and_separate_input() {
        let (mut st, id) = session();
        st.manager.clients.get_mut(&id).unwrap().label = "ChatGPT".into();
        restore(&mut st);
        assert!(identity(id).is_none() && !saved_input(id));
        assert_eq!(st.allowed(id), 0);
        let initial = arm(&st);
        assert!(desktop_action(&mut st, &initial).is_err());
        let mask = LABELS.iter().fold(0_u32, |bits, (b, _)| bits | b);
        let grant = permissions(&st, id, mask, true);
        desktop_action(&mut st, &grant).unwrap();
        assert!(st.manager.eligible(id) && st.allowed(id) == mask);
        assert!(!st.armed && st.manager.auto_input_sessions.is_empty());
        let d = desktop_dashboard(&st);
        assert_eq!(d["agents"][0]["trusted"], false);
        assert_eq!(d["agents"][0]["fullAccess"], false);
        assert_eq!(d["scopes"].as_array().unwrap().len(), 9);
        st.manager.assign(Some(id));
        st.arm_requested_input(id, |_| true);
        assert!(!st.armed);
        let enable = arm(&st);
        desktop_action(&mut st, &enable).unwrap();
        assert!(st.armed);
        let revoke = permissions(&st, id, 0, false);
        desktop_action(&mut st, &revoke).unwrap();
        assert!(!st.armed && st.manager.owner.is_none() && st.allowed(id) == 0);
        assert!(desktop_action(&mut st, &grant).is_err());
        let fresh = permissions(&st, id, VIEW, true);
        desktop_action(&mut st, &fresh).unwrap();
        emergency(&mut st).unwrap();
        restore(&mut st);
        assert!(st.manager.blocked && !st.armed && st.allowed(id) == 0);
        assert!(desktop_action(&mut st, &fresh).is_err());
    }
    #[test]
    fn invalid_stale_and_busy_changes_cannot_grant() {
        let (mut st, id) = session();
        let mut forged = permissions(&st, id, 7, true);
        forged["remember"] = json!(true);
        forged["native"] = json!("/usr/bin/codex");
        for request in [
            forged,
            permissions(&st, id, 512, true),
            permissions(&st, 0, VIEW, true),
            json!({"action":"remember-full","id":id}),
        ] {
            assert!(desktop_action(&mut st, &request).is_err());
        }
        let grant = permissions(&st, id, VIEW, true);
        st.manager.files = true;
        assert!(desktop_action(&mut st, &grant).is_err());
        st.manager.files = false;
        st.manager.clients.get_mut(&id).unwrap().nonce = "replacement".into();
        assert!(desktop_action(&mut st, &grant).is_err());
        let grant = permissions(&st, id, VIEW, true);
        st.desktop_token = "different attachment".into();
        assert!(desktop_action(&mut st, &grant).is_err());
        assert!(!st.armed && !st.manager.eligible(id) && st.allowed(id) == 0);
    }
}
