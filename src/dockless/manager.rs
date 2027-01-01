use super::*;
use agent::*;
use std::{
    collections::{BTreeMap, BTreeSet, VecDeque},

};
#[cfg(unix)] use std::os::fd::AsRawFd;
mod audit;
#[cfg(any(windows,target_os = "linux"))]
#[cfg_attr(windows,path="manager/windows.rs")]
pub(crate) mod linux;
#[cfg(unix)]
fn alive(id:Id)->bool{unsafe{kill(id as i32,0)==0}}
#[cfg(windows)]
fn alive(id:Id)->bool{linux::alive(id)}
pub(crate) mod service;
const LEASE: u64 = 90;
type Id = u32;
struct Client {
    label: String,
    nonce: String,
    seen: Instant,
    mask: u32,
    control: bool,
    activity: String,
}
#[derive(Default)]
pub(super) struct Manager {
    local: Option<(u64, Instant)>,
    pub(super) copy_bytes: Option<(u64, u64)>,
    clients: BTreeMap<Id, Client>,
    #[cfg(any(windows,target_os = "linux"))]
    native: BTreeMap<Id, linux::Host>,
    #[cfg(any(windows,target_os = "linux"))]
    saved: Option<linux::Saved>,
    owner: Option<Id>,
    // Only a receiver-verified profile may populate this set. Session grants
    // and the permission mask alone never enable automatic controller input.
    auto_input_sessions: BTreeSet<Id>,
    pub(super) auto_input_owner: Option<(Id, u64)>,
    auto_input_paused: bool,
    queue: VecDeque<Id>,
    messages: VecDeque<Value>,
    busy: Option<(Id, String)>,
    pub(super) files: bool,
    trial: Option<(u32, String, Instant)>,
    recent_file: Option<(Instant, bool)>,
    blocked: bool,
    file_op: Option<(Id, String)>,
    pad: Option<(Instant, String)>,
    until: Option<Instant>,
    generation: u64,
}
#[cfg(unix)]
unsafe extern "C" {
    #[cfg(target_os = "macos")]
    fn getsockopt(fd: i32, level: i32, opt: i32, value: *mut i32, len: *mut u32) -> i32;
    fn kill(pid: i32, sig: i32) -> i32;
}
#[cfg(any(windows,target_os = "linux"))]
use linux::bridge as pid;
#[cfg(target_os = "macos")]
fn pid(peer: &UnixStream) -> Result<Id> {
    let mut id = 0;
    let mut n = 4;
    // Darwin LOCAL_PEERPID. Client names are display hints, never credentials.
    ensure!(
        unsafe { getsockopt(peer.as_raw_fd(), 0, 2, &mut id, &mut n) } == 0 && n == 4 && id > 0,
        "Missing local peer"
    );
    Ok(id as Id)
}
fn text(v: &Value, key: &str) -> Result<String> {
    let s = v[key].as_str().context("Expected text")?.trim();
    ensure!(
        !s.is_empty() && s.len() <= 240 && !s.chars().any(char::is_control),
        "Invalid text"
    );
    Ok(s.to_owned())
}
impl Manager {
    pub(super) fn transfer(&self) -> Value {
        let Some((id, op)) = &self.file_op else {
            return Value::Null;
        };
        json!({"desktop":*id==0,"actor":audit::actor(self,*id),"op":op,"bytes":self.copy_bytes})
    }
    pub(super) fn has_operator(&self) -> bool {
        self.owner.is_some() || !self.queue.is_empty()
    }
    pub(super) fn local_active(&self) -> bool {
        self.local.is_some() && !self.files && self.busy.is_none()
    }
    pub(super) fn locked(&self) -> bool {
        self.local.is_some()
            || self.busy.is_some()
            || self.files
            || self.until.is_some_and(|t| t > Instant::now())
    }
    fn eligible(&self, id: Id) -> bool {
        self.clients.get(&id).is_some_and(|c| c.control)
    }
    fn assign(&mut self, id: Option<Id>) {
        self.owner = id;
        self.generation += 1;
        if let Some(i) = id {
            self.queue.retain(|&x| x != i);
            if let Some(c) = self.clients.get_mut(&i) {
                c.seen = Instant::now();
            }
        }
    }
    fn event(&mut self, id: Id, s: String) {
        if self.messages.len() >= 24 {
            self.messages.pop_front();
        }
        self.messages.push_back(json!({"from":id,"message":s}));
    }
    fn summary(&self, id: Id) -> Value {
        let clients:Vec<_>=self.clients.iter().map(|(&i,c)|json!({"id":i,"name":c.label,"activity":c.activity,"operator_allowed":c.control,"auto_input_allowed":self.auto_input_sessions.contains(&i),"idle_s":c.seen.elapsed().as_secs()})).collect();
        json!({"self_id":id,"owner":self.owner,"controlling":self.owner==Some(id),"auto_input_active":self.auto_input_owner==Some((id,self.generation)),"auto_input_paused":self.auto_input_paused,"clients":clients,"queue":self.queue,"busy":self.busy,"files_busy":self.files,"lease_seconds":LEASE,"generation":self.generation})
    }
}
impl State {
    fn auto_input_grant(&mut self, id: Id, eligible: bool) {
        if eligible && self.manager.clients.contains_key(&id) {
            self.manager.auto_input_sessions.insert(id);
        } else {
            self.manager.auto_input_sessions.remove(&id);
            if self
                .manager
                .auto_input_owner
                .is_some_and(|(owner, _)| owner == id)
            {
                self.disarm();
            }
        }
    }

    pub(super) fn allow_manual_input(&mut self) {
        self.manager.auto_input_owner = None;
        self.manager.auto_input_paused = false;
        self.armed = true;
    }

    pub(super) fn block_manual_input(&mut self) {
        self.manager.auto_input_paused = true;
        self.disarm();
    }

    pub(super) fn begin_input_connection(&mut self) {
        // A user pause applies to the entire USB attachment. Emergency Stop
        // revokes the saved rules and remains effective across attachments.
        self.manager.auto_input_paused = self.manager.blocked;
    }

    fn auto_input_eligible(&self, id: Id) -> bool {
        self.background
            && self.connected
            && self.capable
            && !self.manager.blocked
            && !self.manager.auto_input_paused
            && self.manager.trial.is_none()
            && self.manager.owner == Some(id)
            && self.manager.eligible(id)
            && self.manager.auto_input_sessions.contains(&id)
            && LABELS.iter().all(|(bit, _)| self.allowed(id) & bit != 0)
    }

    pub(super) fn auto_input_valid(&self) -> bool {
        self.manager
            .auto_input_owner
            .is_none_or(|(id, generation)| {
                generation == self.manager.generation && self.auto_input_eligible(id)
            })
    }

    // Called only when an explicit request returns with ownership. Polls,
    // assignment from the queue and bare transfers cannot arm an agent.
    fn arm_requested_input(&mut self, id: Id, verify: impl FnOnce(Id) -> bool) {
        self.expire_input();
        if !self.auto_input_eligible(id) || !self.fresh() {
            return;
        }
        if !verify(id) {
            self.auto_input_grant(id, false);
            return;
        }
        if !self.armed {
            self.manager.auto_input_owner = Some((id, self.manager.generation));
            self.armed = true;
        }
    }

    pub(super) fn track_input(&mut self, cmd: &Value, p: [u8; 20]) {
        let mut keys = KEYS
            .iter()
            .enumerate()
            .filter(|(i, _)| u32::from_le_bytes(p[4..8].try_into().unwrap()) & (1 << i) != 0)
            .map(|(_, k)| k.to_string())
            .collect::<Vec<_>>();
        for k in ["lx", "ly", "rx", "ry"] {
            if let Some(x) = cmd[k].as_f64()
                && x != 0.
            {
                keys.push(format!("{k} {x:.2}"));
            }
        }
        let ms = u32::from_le_bytes(p[16..].try_into().unwrap());
        let source = self
            .manager
            .owner
            .and_then(|id| {
                self.manager
                    .clients
                    .get(&id)
                    .map(|c| format!("{} #{id}", c.label))
            })
            .unwrap_or_else(|| "Orbit".into());
        self.manager.pad = Some((
            Instant::now() + Duration::from_millis(ms.into()),
            format!("{source} · {} · {ms} ms", keys.join(" + ")),
        ));
    }

    pub(super) fn take_back(&mut self) {
        self.block_manual_input();
        self.access.epoch += 1;
        self.manager.queue.clear();
        self.manager.assign(None);
        for c in self.manager.clients.values_mut() {
            c.control = false;
        }
        self.studio.revoke(0);
    }
    pub(super) fn reset_agents(&mut self) {
        self.manager.trial = None;
        self.manager.auto_input_sessions.clear();
        self.take_back();
        self.access.revoke();
        self.manager.messages.clear();
        for c in self.manager.clients.values_mut() {
            c.mask = 0;
            c.activity.clear();
        }
    }
    fn pin(&self) -> bool {
        self.manager.locked() || self.studio.agent_capture()
    }
    pub(super) fn sweep(&mut self) {
        self.expire_local();
        #[cfg(any(windows,target_os = "linux"))]
        {
            let invalid = self
                .manager
                .native
                .iter()
                .filter(|(id, h)| !h.valid(**id))
                .map(|(&id, _)| id)
                .collect::<Vec<_>>();
            for id in invalid {
                self.manager.native.remove(&id);
                if let Some(c) = self.manager.clients.get_mut(&id) {
                    c.mask = 0;
                    c.control = false;
                }
                if self.manager.owner == Some(id) {
                    self.block_manual_input();
                }
                self.access.remove_baseline(id);
                self.access.epoch += 1;
            }
        }
        let m = &mut self.manager;
        let active = m.busy.as_ref().map(|p| p.0);
        m.clients.retain(|&i, c| {
            let keep = Some(i) == active
                || (c.seen.elapsed().as_secs() < 600 && alive(i));
            if !keep {
                self.access.remove_baseline(i);
            }
            keep
        });
        #[cfg(any(windows,target_os = "linux"))]
        m.native.retain(|id, _| m.clients.contains_key(id));
        m.auto_input_sessions
            .retain(|id| m.clients.contains_key(id));
        m.queue.retain(|i| {
            m.clients
                .get(i)
                .is_some_and(|c| c.control && c.seen.elapsed().as_secs() < LEASE)
        });
        if !m.files
            && m.owner.is_some_and(|i| {
                active != Some(i)
                    && m.clients
                        .get(&i)
                        .is_none_or(|c| !c.control || c.seen.elapsed().as_secs() >= LEASE)
            })
        {
            self.studio.revoke(0);
            self.manager.assign(None);
            self.neutral();
        }
        if !self.auto_input_valid() {
            self.disarm();
        }
        if self.manager.owner.is_none()
            && !self.pin()
            && let Some(&next) = self.manager.queue.front()
        {
            self.manager.assign(Some(next));
        }
    }
    fn neutral(&mut self) {
        self.expire_input();
        // Manual consent is connection-wide. A saved profile's consent
        // belongs to the previous lease alone.
        let manual = self.armed && self.manager.auto_input_owner.is_none();
        self.disarm();
        self.armed = manual;
    }
    fn allowed(&self, id: Id) -> u32 {
        self.manager.clients.get(&id).map_or(0, |c| c.mask) & self.access.mask
    }
}
fn kind(op: &str, v: &Value) -> Result<(u32, bool, bool)> {
    Ok(match op {
        "screen" | "read_screen" | "find_text" | "compare_screens" | "wait_for_change"
        | "capture_status" => (VIEW, false, false),
        "press" | "run_test" => (VIEW, true, false),
        "record_session" | "save_screenshot" | "save_replay" | "start_recording"
        | "pause_recording" | "resume_recording" | "stop_recording" => (
            VIEW | RECORD
                | if op == "start_recording" && v["audio"] == true {
                    AUDIO
                } else {
                    0
                },
            true,
            false,
        ),
        "capture_profile" => (VIEW | CONFIG, true, false),
        #[cfg(windows)]
        "check_ultrahand" => (LIST|GET,false,true),
        "list_directory" => (LIST, false, true),
        "download_file" => (GET, false, true),
        "upload_file" | "create_directory" => (PUT, true, true),
        "move_file" | "trash_file" => (EDIT, true, true),
        "replace_file" => (EDIT | PUT, true, true),
        _ => bail!("Unknown command"),
    })
}
fn encode(v: Value) -> Result<Vec<u8>> {
    Ok(serde_json::to_vec(&v)?)
}
pub(super) fn dispatch(peer: &UnixStream, s: &Shared, v: Value) -> Result<Vec<u8>> {
    let id = pid(peer)?;
    let op = text(&v, "op")?;
    if matches!(
        op.as_str(),
        "status"
            | "control_status"
            | "capture_status"
            | "list_agents"
            | "agent_messages"
            | "set_activity"
    ) {
        return dispatch_inner(id, s, v);
    }
    let label = service::identity(id)
        .map(|x| x.split('|').next().unwrap_or("").to_owned())
        .unwrap_or_else(|| "Unverified".into());
    let actor = format!(
        "{} · {} #{}",
        label,
        v["client"]
            .as_str()
            .unwrap_or("?")
            .chars()
            .take(40)
            .collect::<String>(),
        id
    );
    let result = dispatch_inner(id, s, v.clone());
    audit::append(
        &actor,
        &op,
        &v,
        if result.is_ok() {
            "OK"
        } else {
            "Failed or denied"
        },
    );
    result
}
fn dispatch_inner(id: Id, s: &Shared, mut v: Value) -> Result<Vec<u8>> {
    let op = text(&v, "op")?;
    let token = text(&v, "instance").context("Restart your MCP client with Orbit 1.2.1")?;
    let name = text(&v, "client")?;
    #[cfg(any(windows,target_os = "linux"))]
    let native = if !s.data.lock().unwrap().manager.clients.contains_key(&id) {
        linux::Host::identify(id)
    } else {
        None
    };
    let mut st = s.data.lock().unwrap();
    st.sweep();
    ensure!(
        st.manager.clients.len() < 32 || st.manager.clients.contains_key(&id),
        "Too many clients"
    );
    let new_client = !st.manager.clients.contains_key(&id);
    let c = st.manager.clients.entry(id).or_insert_with(|| Client {
        label: name.chars().take(40).collect(),
        nonce: token.clone(),
        seen: Instant::now(),
        mask: 0,
        control: false,
        activity: String::new(),
    });
    ensure!(c.nonce == token, "Client session changed");
    c.seen = Instant::now();
    if new_client {
        #[cfg(any(windows,target_os = "linux"))]
        if let Some(host) = native.filter(|host| host.valid(id)) {
            st.manager.native.insert(id, host);
        }
        service::apply(&mut st, id);
    }
    let mask = st.allowed(id);
    let mine = st.manager.owner == Some(id);
    let op = op.as_str();
    match op {
        "status" => {
            return encode(
                json!({"video_source":if st.wifi_host.is_some(){"Wi-Fi"}else{"USB-C"},"receiver":if !st.background{"panel"}else if cfg!(any(windows,target_os="linux")){"background"}else{"menu bar"},"connected":st.connected,"fresh":st.fresh(),"armed":st.armed&&mine&&mask&VIEW!=0&&st.fresh(),"input_paused":st.armed&&mine&&mask&VIEW!=0&&!st.fresh(),"controller_build":st.capable,"version":env!("CARGO_PKG_VERSION"),"permissions":LABELS.iter().filter(|(b,_)|mask&b!=0).map(|(_,l)|l).collect::<Vec<_>>(),"control":st.manager.summary(id)}),
            );
        }
        "control_status" | "list_agents" => return encode(st.manager.summary(id)),
        "block" => {
            ensure!(mine || mask != 0, "No grants");
            service::emergency(&mut st)?;
            return Ok(b"All agents blocked".to_vec());
        }
        "request_control" | "wait_for_control" => {
            ensure!(
                st.manager.eligible(id),
                "Enable May control in Orbit Agent Manager"
            );
            if !mine && !st.manager.queue.contains(&id) {
                st.manager.queue.push_back(id);
            }
            let wait = if op == "wait_for_control" {
                v["seconds"].as_u64().unwrap_or(15).min(45)
            } else {
                0
            };
            let start = Instant::now();
            let attachment = st.desktop_token.clone();
            loop {
                st.sweep();
                if st.manager.owner == Some(id) {
                    ensure!(
                        st.desktop_token == attachment
                            && st
                                .manager
                                .clients
                                .get(&id)
                                .is_some_and(|c| c.nonce == token),
                        "Control session changed"
                    );
                    st.arm_requested_input(id, service::saved_input);
                    return encode(st.manager.summary(id));
                }
                if !st.manager.queue.contains(&id) || start.elapsed().as_secs() >= wait {
                    return encode(st.manager.summary(id));
                }
                drop(st);
                thread::sleep(Duration::from_millis(150));
                st = s.data.lock().unwrap();
            }
        }
        "release_control" | "transfer_control" => {
            if !mine && op == "release_control" {
                st.manager.queue.retain(|&i| i != id);
                return encode(st.manager.summary(id));
            }
            ensure!(mine, "Not the operator");
            ensure!(!st.pin(), "Operation, capture or input in progress");
            let next = if op == "transfer_control" {
                let target = u32::try_from(v["target"].as_u64().context("Missing target")?)?;
                ensure!(
                    target != id && st.manager.eligible(target),
                    "Target not authorized"
                );
                Some(target)
            } else {
                None
            };
            st.neutral();
            st.manager.assign(next);
            st.sweep();
            return encode(st.manager.summary(id));
        }
        "set_activity" | "agent_messages" => {
            ensure!(mask != 0 || st.manager.eligible(id), "No grants");
            if op == "set_activity" {
                st.manager.clients.get_mut(&id).unwrap().activity = text(&v, "activity")?;
                return encode(st.manager.summary(id));
            }
            if v.get("message").is_some() {
                st.manager.event(id, text(&v, "message")?);
            }
            return encode(json!({"untrusted_messages":st.manager.messages}));
        }
        _ => {}
    }
    let (bits, exclusive, file) = kind(op, &v)?;
    ensure!(mask & bits == bits, "Permission disabled for this agent");
    if op == "save_replay" && st.studio.replay_audio() {
        ensure!(mask & AUDIO != 0, "Audio permission required");
    }
    if file || op == "capture_profile" {
        stable_profile(&st)?;
        ensure!(
            !st.manager.files && !st.browser_busy,
            "USB file operation in progress"
        );
    }
    if exclusive {
        ensure!(mine, "Observer only. Request control first");
        ensure!(st.manager.busy.is_none(), "Another operation is active");
        if matches!(op, "press" | "run_test") {
            ensure!(
                st.manager.until.is_none_or(|t| Instant::now() >= t),
                "Previous input still held"
            );
        }
        st.manager.busy = Some((id, op.to_string()));
    }
    if file {
        st.manager.copy_bytes = None;
        st.manager.files = true;
        st.manager.file_op = Some((id, op.into()));
    }
    v["_mask"] = json!(mask);
    v["_pid"] = json!(id);
    v["_epoch"] = json!(st.access.epoch);
    drop(st);
    let mut result = request(s, v.clone());
    let mut st = s.data.lock().unwrap();
    if exclusive {
        st.manager.busy = None;
        if result.is_ok() && op == "press" {
            st.manager.until =
                Some(Instant::now() + Duration::from_millis(v["hold_ms"].as_u64().unwrap_or(100)));
        }
        if let Some(c) = st.manager.clients.get_mut(&id) {
            c.seen = Instant::now();
        }
    }
    if file {
        st.manager.recent_file = Some((Instant::now(), result.is_ok()));
        st.manager.files = false;
        st.manager.file_op = None;
    }
    if matches!(
        op,
        "capture_status"
            | "save_replay"
            | "start_recording"
            | "pause_recording"
            | "resume_recording"
            | "stop_recording"
            | "capture_profile"
    ) && let Ok(b) = &result
    {
        let mut j: Value = serde_json::from_slice(b)?;
        if let Some(o) = j.as_object_mut() {
            if mask & AUDIO == 0 {
                o.remove("game_audio");
            }
            if mask & RECORD == 0 {
                o.remove("last");
            }
        }
        result = encode(j);
    }
    result
}
pub(super) fn ui(ui: &mut egui::Ui, st: &mut State) {
    st.sweep();
    ui.strong(format!(
        "{} · {}",
        st.manager
            .owner
            .and_then(|id| st
                .manager
                .clients
                .get(&id)
                .map(|c| format!("Owner · {} #{id}", c.label)))
            .unwrap_or_else(|| "No agent owns control".into()),
        st.input_label()
    ));
    ui.label(service::input(st));
    ui.horizontal_wrapped(|ui| {
        ui.strong("Agent Manager");
        ui.label(format!("{} clients", st.manager.clients.len()));
        if ui
            .button(egui::RichText::new("Take Back Control").color(CORAL))
            .clicked()
        {
            st.take_back();
        }
        if ui.button("Block all agents").clicked() {
            st.reset_agents();
        }
    });
    ui.small("Set session limits under Agent access. Approve each process here. Names are client supplied. Control expires after 90 seconds idle. Only use trusted local clients.");
    let locked = st.pin();
    if let Some((_, op)) = &st.manager.busy {
        ui.label(format!("Running · {op}"));
    }
    if st.manager.files {
        ui.label("USB files busy");
    }
    let mut give = None;
    let mut changed = false;
    let mut revoke = false;
    let owner = st.manager.owner;
    for (&id, c) in &mut st.manager.clients {
        let mine = owner == Some(id);
        let pos = st.manager.queue.iter().position(|x| *x == id);
        let role = if mine {
            "Controlling".into()
        } else if let Some(i) = pos {
            format!("Queued #{}", i + 1)
        } else if c.mask & st.access.mask != 0 {
            "Observing".into()
        } else {
            "Standby".into()
        };
        ui.group(|ui| {
            ui.horizontal_wrapped(|ui| {
                ui.strong(&c.label);
                ui.small(format!("PID {id} · {role}"));
                if ui.checkbox(&mut c.control, "May control").changed() {
                    revoke |= mine;
                }
                if ui
                    .add_enabled(
                        !locked && !mine && c.control,
                        egui::Button::new("Transfer control"),
                    )
                    .clicked()
                {
                    give = Some(id);
                }
            });
            let rights = LABELS
                .iter()
                .filter(|(b, _)| c.mask & st.access.mask & b != 0)
                .map(|(_, l)| *l)
                .collect::<Vec<_>>();
            ui.small(if rights.is_empty() {
                "No permissions".into()
            } else {
                rights.join(" · ")
            });
            if !c.activity.is_empty() {
                ui.label(&c.activity);
            }
            ui.push_id(id, |ui| {
                ui.collapsing("Permissions", |ui| {
                    ui.horizontal_wrapped(|ui| {
                        for (bit, label) in LABELS {
                            let mut yes = c.mask & bit != 0;
                            if ui
                                .add_enabled(
                                    st.access.mask & bit != 0,
                                    egui::Checkbox::new(&mut yes, label),
                                )
                                .changed()
                            {
                                changed = true;
                                if yes {
                                    c.mask |= bit;
                                } else {
                                    c.mask &= !bit;
                                    revoke |= mine;
                                }
                            }
                        }
                    });
                })
            });
        });
    }
    if changed {
        st.access.epoch += 1;
        for id in st.manager.clients.keys() {
            st.access.remove_baseline(*id);
        }
    }
    if revoke {
        st.disarm();
        st.studio.revoke(0);
        st.manager.assign(None);
        st.access.epoch += 1;
    }
    if let Some(id) = give {
        st.neutral();
        st.manager.assign(Some(id));
    }
}
#[cfg(test)]
pub(super) fn fixture(st: &mut State) {
    st.manager.clients.insert(
        std::process::id(),
        Client {
            label: "test".into(),
            nonce: "fixture".into(),
            seen: Instant::now(),
            mask: VIEW,
            control: false,
            activity: String::new(),
        },
    );
}
#[cfg(test)]
mod tests {
    use super::*;
    fn trusted_session() -> (State, Id) {
        let mut st = State {
            background: true,
            connected: true,
            capable: true,
            frame: Some((Instant::now(), Arc::new(image::RgbImage::new(1, 1)))),
            ..Default::default()
        };
        fixture(&mut st);
        let id = std::process::id();
        let c = st.manager.clients.get_mut(&id).unwrap();
        c.control = true;
        c.mask = LABELS.iter().fold(0, |mask, (bit, _)| mask | bit);
        st.access.mask = c.mask;
        st.auto_input_grant(id, true);
        (st, id)
    }

    #[test]
    fn saved_input_requires_an_explicit_request_after_queue_or_transfer() {
        let (mut st, id) = trusted_session();
        assert!(!st.armed && st.manager.owner.is_none());
        st.manager.queue.push_back(id);
        st.sweep();
        assert_eq!(st.manager.owner, Some(id));
        let shared = Arc::new(Inner {
            data: Mutex::new(st),
            ..Default::default()
        });
        for op in ["status", "control_status", "list_agents"] {
            let cmd = json!({"op":op,"instance":"fixture","client":"test"});
            let reply: Value =
                serde_json::from_slice(&dispatch_inner(id, &shared, cmd).unwrap()).unwrap();
            assert_ne!(reply["armed"], true);
            assert_ne!(reply["auto_input_active"], true);
        }
        let mut st = shared.data.lock().unwrap();
        assert!(!st.armed);
        st.arm_requested_input(id, |_| true);
        assert!(st.armed && st.auto_input_valid());
        let other = id + 1;
        st.manager.clients.insert(
            other,
            Client {
                label: "Second agent".into(),
                nonce: "second".into(),
                seen: Instant::now(),
                mask: 511,
                control: true,
                activity: String::new(),
            },
        );
        // Same full permission mask, yet no saved input profile for this peer.
        st.neutral();
        st.manager.assign(Some(other));
        assert!(!st.armed && st.manager.auto_input_owner.is_none());
        st.arm_requested_input(other, |_| panic!("No profile"));
        st.arm_requested_input(id, |_| panic!("Observer"));
        assert!(!st.armed);
        st.auto_input_grant(other, true);
        assert!(!st.armed);
        st.arm_requested_input(other, |_| true);
        assert!(st.armed);
        assert_eq!(st.manager.summary(id)["auto_input_active"], false);
        assert_eq!(st.manager.summary(other)["auto_input_active"], true);
        st.auto_input_grant(other, false);
        assert!(!st.armed && st.manager.auto_input_owner.is_none());
    }

    #[test]
    fn saved_input_rechecks_authority_and_expires_with_lease() {
        let (mut st, id) = trusted_session();
        st.manager.assign(Some(id));
        st.manager.clients.get_mut(&id).unwrap().control = false;
        st.arm_requested_input(id, |_| panic!("Ineligible"));
        st.manager.clients.get_mut(&id).unwrap().control = true;
        st.access.mask &= !EDIT;
        st.arm_requested_input(id, |_| panic!("Incomplete permission mask"));
        assert!(!st.armed);
        st.access.mask |= EDIT;
        st.arm_requested_input(id, |_| true);
        assert!(st.armed);
        st.arm_requested_input(id, |_| false);
        assert!(!st.armed && !st.manager.auto_input_sessions.contains(&id));
        st.auto_input_grant(id, true);
        st.arm_requested_input(id, |_| true);
        st.manager.clients.get_mut(&id).unwrap().seen =
            Instant::now() - Duration::from_secs(LEASE + 1);
        st.sweep();
        assert!(st.manager.owner.is_none() && !st.armed);
        st.manager.assign(Some(id));
        st.arm_requested_input(id, |_| true);
        assert!(st.armed);
        st.manager.assign(Some(id));
        st.sweep();
        assert!(!st.armed, "the next lease cannot inherit automatic input");
        st.arm_requested_input(id, |_| true);
        st.manager.clients.get_mut(&id).unwrap().seen = Instant::now() - Duration::from_secs(610);
        st.sweep();
        assert!(!st.manager.auto_input_sessions.contains(&id));
        assert!(!st.armed);
    }

    #[test]
    fn saved_input_manual_pause_take_back_and_emergency_are_latched() {
        let (mut st, id) = trusted_session();
        st.manager.assign(Some(id));
        st.arm_requested_input(id, |_| true);
        st.block_manual_input();
        st.arm_requested_input(id, |_| panic!("Manual pause"));
        assert!(!st.armed && st.manager.auto_input_paused);
        st.allow_manual_input();
        st.neutral();
        assert!(st.armed && !st.manager.auto_input_paused);
        st.take_back();
        assert!(!st.armed && !st.manager.eligible(id));
        st.manager.clients.get_mut(&id).unwrap().control = true;
        st.manager.assign(Some(id));
        st.auto_input_grant(id, true);
        st.arm_requested_input(id, |_| panic!("Taken back"));
        assert!(!st.armed);
        st.begin_input_connection();
        assert!(!st.armed && !st.manager.auto_input_paused);
        st.arm_requested_input(id, |_| true);
        assert!(st.armed);
        // Exercise the emergency state without touching the user's rule file.
        st.reset_agents();
        st.manager.blocked = true;
        st.begin_input_connection();
        assert!(st.manager.auto_input_paused && !st.armed);
        assert!(st.manager.auto_input_sessions.is_empty());
        assert!(st.manager.owner.is_none() && !st.manager.eligible(id));
        st.manager.clients.get_mut(&id).unwrap().control = true;
        st.manager.clients.get_mut(&id).unwrap().mask = 511;
        st.access.mask = 511;
        st.auto_input_grant(id, true);
        st.manager.assign(Some(id));
        st.arm_requested_input(id, |_| panic!("Emergency stop"));
        assert!(!st.armed);
    }

    #[test]
    fn saved_input_never_arms_from_a_video_frame_or_reconnect() {
        let (mut st, id) = trusted_session();
        st.manager.assign(Some(id));
        let gap = || {
            Some((
                Instant::now() - Duration::from_secs(18),
                Arc::new(image::RgbImage::new(1, 1)),
            ))
        };
        st.frame = gap();
        st.arm_requested_input(id, |_| panic!("Stale video"));
        assert!(!st.armed);
        let inner = Inner {
            data: Mutex::new(st),
            ..Default::default()
        };
        inner.publish(image::RgbImage::new(1, 1));
        {
            let mut st = inner.data.lock().unwrap();
            assert!(!st.armed);
            st.arm_requested_input(id, |_| true);
            assert!(st.armed);
            st.frame = gap();
        }
        inner.publish(image::RgbImage::new(1, 1));
        {
            let mut st = inner.data.lock().unwrap();
            assert!(!st.armed && st.manager.auto_input_owner.is_none());
            st.arm_requested_input(id, |_| true);
            assert!(st.armed);
        }
        inner.disconnect();
        let mut st = inner.data.lock().unwrap();
        assert!(!st.armed && st.manager.auto_input_owner.is_none());
        assert!(st.manager.auto_input_sessions.is_empty());
        assert!(!st.connected && st.manager.owner.is_none());
        st.begin_input_connection();
        assert!(!st.armed && !st.manager.auto_input_paused);
    }

    #[test]
    fn expiry_and_recovery() {
        let mut st = State::default();
        fixture(&mut st);
        let id = std::process::id();
        st.manager.clients.get_mut(&id).unwrap().control = true;
        st.manager.assign(Some(id));
        st.manager.clients.get_mut(&id).unwrap().seen = Instant::now() - Duration::from_secs(95);
        st.manager.busy = Some((id, "upload_file".into()));
        st.sweep();
        assert_eq!(st.manager.owner, Some(id));
        st.manager.busy = None;
        st.sweep();
        assert_eq!(st.manager.owner, None);
        st.manager.queue.push_back(id);
        st.take_back();
        assert!(st.manager.queue.is_empty() && !st.manager.eligible(id));
    }
    #[test]
    fn transfer_pin_and_timeout() {
        let mut st = State::default();
        fixture(&mut st);
        let id = std::process::id();
        st.manager.clients.get_mut(&id).unwrap().control = true;
        st.manager.queue.push_back(id);
        st.manager.files = true;
        st.sweep();
        assert!(st.pin() && st.manager.owner.is_none());
        st.manager.files = false;
        st.sweep();
        assert_eq!(st.manager.owner, Some(id));
        st.manager.until = Some(Instant::now() + Duration::from_secs(1));
        assert!(st.pin());
        st.reset_agents();
        assert!(!st.manager.eligible(id));
        assert_eq!(st.allowed(id), 0);
    }
    #[test]
    fn permissions() {
        for op in [
            "press",
            "run_test",
            "upload_file",
            "create_directory",
            "replace_file",
            "trash_file",
            "move_file",
            "capture_profile",
            "start_recording",
            "stop_recording",
            "save_replay",
            "pause_recording",
            "resume_recording",
            "save_screenshot",
            "record_session",
        ] {
            assert!(kind(op, &json!({})).unwrap().1, "{op}");
        }
        for op in [
            "list_directory",
            "download_file",
            "screen",
            "read_screen",
            "compare_screens",
            "find_text",
            "capture_status",
            "wait_for_change",
        ] {
            assert!(!kind(op, &json!({})).unwrap().1, "{op}");
        }
        assert!(kind("future_tool", &json!({})).is_err());
    }
    #[test]
    #[ignore = "Mac-only isolated multi-client test with a synthetic frame and no device"]
    fn mock_manager() {
        let dir = std::env::var_os("ORBIT_121_TEST").unwrap();
        let dir = std::path::PathBuf::from(dir);
        assert!(dir.join("test-only").is_file());
        let listener = UnixListener::bind(dir.join(".orbit-usb/agent.sock")).unwrap();
        listener.set_nonblocking(true).unwrap();
        let s = Arc::new(Inner::default());
        let start = Instant::now();
        while start.elapsed().as_secs() < 90 && !dir.join("end").exists() {
            {
                let mut st = s.data.lock().unwrap();
                st.connected = true;
                st.access.mask = 511;
                st.frame = Some((Instant::now(), Arc::new(image::RgbImage::new(64, 64))));
                if dir.join("allow").exists() {
                    for c in st.manager.clients.values_mut() {
                        c.mask = 511;
                        c.control = true;
                    }
                }
                st.sweep();
            }
            if let Ok((peer, _)) = listener.accept() {
                let inner = s.clone();
                thread::spawn(move || {
                    let _ = serve(peer, &inner);
                });
            }
            thread::sleep(Duration::from_millis(10));
        }
    }
}

// The two file clients share one reservation. A desktop transfer does not
// occupy the controller lease or temporarily grant any MCP permissions.
pub(super) fn desktop_file(s: &Shared, cmd: &Value) -> Result<Vec<u8>> {
    let op = match cmd["action"].as_str() {
        Some("locate") => "locate_name",
        Some("probe") => "test_card",
        Some("recovery_list" | "recovery_verify" | "recovery_restore" | "recovery_delete") => {
            "recovery"
        }
        Some("list") => "list_directory",
        Some("get") => "download_file",
        Some("put") => "upload_file",
        Some("mkdir") => "create_directory",
        Some("move") => "move_file",
        _ => bail!("Unknown file action"),
    };
    let mut files = DesktopFiles::acquire(s, cmd, op)?;
    let result = browser::serve(s, cmd);
    files.ok = result.is_ok();
    desktop_log(op, cmd, files.ok);
    result
}

// Homebrew keeps this gate for a whole filesystem job, including readback
// and rollback. A dead desktop socket or failed setup releases it as well.
pub(super) struct DesktopFiles<'a> {
    shared: &'a Shared,
    pub(super) ok: bool,
}
impl<'a> DesktopFiles<'a> {
    pub(super) fn acquire(s: &'a Shared, cmd: &Value, op: &str) -> Result<Self> {
        let mut st = s.data.lock().unwrap();
        desktop::attached(&st, cmd)?;
        ensure!(
            st.combo.is_some()
                || (st.wifi_full && st.wifi_files.is_some())
                || (st.wifi_files.is_some()
                    && cmd["exchange"] == true
                    && matches!(op, "list_directory" | "download_file" | "upload_file")),
            "Connect USB-C for full card access"
        );
        reserve_desktop(&mut st, op)?;
        Ok(Self {
            shared: s,
            ok: false,
        })
    }
    pub(super) fn step(&self, op: &str) {
        let mut st = self.shared.data.lock().unwrap();
        st.manager.file_op = Some((0, op.into()));
        st.manager.copy_bytes = None;
    }
}
impl Drop for DesktopFiles<'_> {
    fn drop(&mut self) {
        let mut st = self.shared.data.lock().unwrap();
        st.browser_busy = false;
        let m = &mut st.manager;
        m.files = false;
        m.file_op = None;
        m.copy_bytes = None;
        m.recent_file = Some((Instant::now(), self.ok));
    }
}
fn stable_profile(st: &State) -> Result<()> {
    ensure!(
        !st.studio.changing_profile()
            && st
                .manager
                .busy
                .as_ref()
                .is_none_or(|(_, op)| op != "capture_profile"),
        "Wait for the video mode change"
    );
    Ok(())
}
fn reserve_desktop(st: &mut State, op: &str) -> Result<()> {
    ensure!(
        !st.manager.files && !st.browser_busy,
        "A USB file operation is already in progress. Try again when it finishes."
    );
    stable_profile(st)?;
    st.browser_busy = true;
    st.manager.files = true;
    st.manager.copy_bytes = None;
    st.manager.file_op = Some((0, op.into()));
    Ok(())
}
pub(super) fn desktop_log(op: &str, cmd: &Value, ok: bool) {
    audit::append(
        "Orbit desktop",
        op,
        cmd,
        if ok { "Completed" } else { "Failed" },
    );
}
#[test]
fn wireless_gate_restricts_desktop_to_exchange() {
    let shared = Arc::new(Inner::default());
    {
        let mut st = shared.data.lock().unwrap();
        st.background = true;
        st.connected = true;
        st.desktop_token = "current".into();
        st.wifi_files = Some(([192, 168, 1, 5].into(), [7; 32]));
    }
    let cmd = json!({"exchange":true,"token":"current"});
    for op in ["list_directory", "upload_file", "download_file"] {
        assert!(DesktopFiles::acquire(&shared, &cmd, op).is_ok());
    }
    for op in ["move_file", "create_directory", "replace_file"] {
        assert!(DesktopFiles::acquire(&shared, &cmd, op).is_err());
    }
    for invalid in [
        json!({"exchange":false,"token":"current"}),
        json!({"exchange":true,"token":"stale"}),
    ] {
        assert!(DesktopFiles::acquire(&shared, &invalid, "upload_file").is_err());
    }
    shared.data.lock().unwrap().wifi_full = true;
    for op in [
        "move_file",
        "create_directory",
        "homebrew",
        "upload_file",
        "download_file",
    ] {
        assert!(
            DesktopFiles::acquire(&shared, &json!({"exchange":false,"token":"current"}), op)
                .is_ok()
        );
    }
    shared.disconnect();
    assert!(!shared.data.lock().unwrap().wifi_full);
    assert!(shared.data.lock().unwrap().wifi_files.is_none());
}

#[test]
fn desktop_and_mcp_share_one_file_gate() {
    let mut st = State::default();
    st.manager.files = true;
    st.manager.file_op = Some((12, "upload_file".into()));
    assert!(reserve_desktop(&mut st, "download_file").is_err());
    assert_eq!(st.manager.file_op.as_ref().unwrap().0, 12);
    st.manager.files = false;
    st.manager.owner = Some(12);
    reserve_desktop(&mut st, "download_file").unwrap();
    assert!(st.browser_busy && st.manager.files);
    assert_eq!(st.manager.owner, Some(12));
    assert_eq!(audit::actor(&st.manager, 0), "Orbit desktop");
    assert!(reserve_desktop(&mut st, "upload_file").is_err());
}

#[test]
fn transfer_is_visible_to_agents_and_prevents_overlapping_io() {
    let s = Arc::new(Inner::default());
    let id = std::process::id();
    let cmd = |op: &str| json!({"op":op,"client":"fixture","instance":"fixture","path":"/Orbit"});
    {
        let mut st = s.data.lock().unwrap();
        fixture(&mut st);
        st.access.mask = VIEW | LIST;
        st.manager.clients.get_mut(&id).unwrap().mask = st.access.mask;
        reserve_desktop(&mut st, "download_file").unwrap();
    }
    let status: Value =
        serde_json::from_slice(&dispatch_inner(id, &s, cmd("control_status")).unwrap()).unwrap();
    assert_eq!(status["files_busy"], true);
    assert!(
        dispatch_inner(id, &s, cmd("list_directory"))
            .unwrap_err()
            .to_string()
            .contains("USB file operation in progress")
    );
    let st = s.data.lock().unwrap();
    assert_eq!(st.manager.transfer()["actor"], "Orbit desktop");
    assert!(st.manager.files && st.browser_busy);
    assert_eq!(st.manager.owner, None);
}

#[test]
fn resolution_change_blocks_both_file_clients() {
    let s = Arc::new(Inner::default());
    let id = std::process::id();
    {
        let mut st = s.data.lock().unwrap();
        fixture(&mut st);
        st.access.mask = LIST;
        st.manager.clients.get_mut(&id).unwrap().mask = LIST;
        st.manager.busy = Some((id, "capture_profile".into()));
        assert!(reserve_desktop(&mut st, "download_file").is_err());
    }
    let cmd =
        json!({"op":"list_directory","client":"fixture","instance":"fixture","path":"/Orbit"});
    assert!(
        dispatch_inner(id, &s, cmd)
            .unwrap_err()
            .to_string()
            .contains("video mode")
    );
    let st = s.data.lock().unwrap();
    assert!(!st.manager.files && !st.browser_busy);
}

#[test]
fn failed_homebrew_job_releases_whole_session_gate() {
    let s = Arc::new(Inner::default());
    {
        let mut st = s.data.lock().unwrap();
        reserve_desktop(&mut st, "homebrew").unwrap();
    }
    let files = DesktopFiles {
        shared: &s,
        ok: false,
    };
    for step in ["upload_file", "download_file", "move_file"] {
        files.step(step);
        let mut st = s.data.lock().unwrap();
        assert!(st.manager.files && st.browser_busy);
        assert!(reserve_desktop(&mut st, "download_file").is_err());
        assert_eq!(st.manager.transfer()["op"], step);
    }
    drop(files);
    let mut st = s.data.lock().unwrap();
    assert!(!st.manager.files && !st.browser_busy);
    assert!(st.manager.transfer().is_null());
    assert!(reserve_desktop(&mut st, "download_file").is_ok());
}

// The verified desktop has its own short lease. It never grants MCP rights.
// A held key expires on the console in 135 ms even if the GUI is killed.
impl State {
    pub(super) fn send_local(&mut self, packet: &[u8; 20]) -> Result<()> {
        if let Some(tx) = self.wifi_input.as_mut() {
            return tx.send(packet);
        }
        send(
            self.out.as_mut().context("USB disconnected")?,
            packet,
            self.auth,
        )
    }
    pub(super) fn end_local(&mut self) {
        if self.manager.local.take().is_some() {
            self.manager.generation += 1;
            self.manager.pad = None;
            let mut neutral = [0; 20];
            neutral[..4].copy_from_slice(b"ORP1");
            let _ = self.send_local(&neutral);
        }
    }
    pub(super) fn expire_local(&mut self) {
        if self.manager.local.is_some_and(|(_, at)| {
            at.elapsed() > Duration::from_millis(850)
                || !self.fresh()
                || (!self.capable && self.wifi_input.is_none())
                || self.manager.owner.is_some()
                || self.manager.blocked
                || self.browser_busy
                || self.manager.files
                || self.manager.busy.is_some()
        }) {
            self.end_local();
        }
    }
    pub(super) fn local_report(&mut self, cmd: &Value) -> Result<()> {
        self.expire_local();
        let id = cmd["lease"]
            .as_u64()
            .filter(|x| *x != 0)
            .context("Missing desktop session")?;
        let action = cmd["action"].as_str().unwrap_or("");
        if action == "start" {
            ensure!(
                self.background
                    && self.fresh()
                    && !self.manager.blocked
                    && (self.wifi_input.is_some() || (self.capable && self.out.is_some())),
                "Live controller unavailable. Check the receiver and USB input."
            );
            ensure!(
                cmd["generation"].as_u64() == Some(self.manager.generation),
                "Controller changed. Try again."
            );
            ensure!(
                !self.pin() && !self.browser_busy && self.manager.trial.is_none(),
                "Finish the active operation first."
            );
            ensure!(
                self.manager.owner.is_none() || cmd["take"] == true,
                "An agent holds control."
            );
            self.manager.assign(None);
            self.neutral();
            self.manager.local = Some((id, Instant::now()));
            return Ok(());
        }
        ensure!(
            self.manager.local.is_some_and(|(key, _)| key == id),
            "Live Control ended. Enable it again."
        );
        if action == "stop" {
            self.end_local();
            return Ok(());
        }
        if action == "touch" {
            ensure!(
                self.native_touch
                    && self.fresh()
                    && (self.wifi_input.is_some() || (self.auth.is_some() && self.capable)),
                "Reconnect with Orbit Combo 2 Touch"
            );
            let wire = touch_packet(&cmd["points"])?;
            self.send_local(&wire)?;
            self.manager.local = Some((id, Instant::now()));
            return Ok(());
        }
        ensure!(action == "pad" || action == "keep", "Unknown operation");
        if action == "pad" {
            let packet = if cmd["neutral"] == true {
                let mut p = [0u8; 20];
                p[..4].copy_from_slice(b"ORP1");
                p[16..].copy_from_slice(&50u32.to_le_bytes());
                p
            } else {
                ensure!(
                    cmd["hold_ms"].as_u64().unwrap_or(100) <= 150,
                    "Invalid local hold"
                );
                report(cmd)?
            };
            self.send_local(&packet)?;
            self.track_input(cmd, packet);
        }
        self.manager.local = Some((id, Instant::now()));
        Ok(())
    }
}
#[test]
fn desktop_pad_exclusive_and_expires() {
    let mut s = State::default();
    s.connected = true;
    s.capable = true;
    s.background = true;
    s.frame = Some((Instant::now(), Arc::new(image::RgbImage::new(2, 2))));
    s.manager.local = Some((23, Instant::now()));
    assert!(s.pin());
    assert!(
        s.local_report(&json!({"action":"keep","lease":24}))
            .is_err()
    );
    assert!(
        s.local_report(&json!({"action":"pad","lease":23,"hold_ms":999}))
            .is_err()
    );
    assert!(s.local_report(&json!({"action":"keep","lease":23})).is_ok());
    assert!(!s.armed);
    s.manager.local = Some((23, Instant::now() - Duration::from_secs(1)));
    s.sweep();
    assert!(s.manager.local.is_none() && !s.pin());
    s.manager.local = Some((24, Instant::now()));
    s.block_manual_input();
    assert!(s.manager.local.is_none());
    s.manager.local = Some((25, Instant::now()));
    s.connected = false;
    s.sweep();
    assert!(s.manager.local.is_none());
}

// Contact snapshots. Zero entries releases the digitizer; the existing
// send path appends the same per-install pairing bytes as a pad report.
pub(super) fn touch_packet(points: &Value) -> Result<[u8; 20]> {
    let contacts = points.as_array().context("Missing touch contacts")?;
    ensure!(contacts.len() <= 2, "Too many touches");
    let mut bytes = [0u8; 20];
    bytes[..4].copy_from_slice(b"ORT1");
    bytes[4] = contacts.len() as u8;
    for (i, contact) in contacts.iter().enumerate() {
        let parts = contact
            .as_array()
            .filter(|a| a.len() == 3)
            .context("Bad contact")?;
        for (j, max) in [15, 1279, 719].into_iter().enumerate() {
            let v = parts[j]
                .as_u64()
                .filter(|&v| v <= max)
                .context("Touch out of bounds")?;
            let offset = 8 + 6 * i + 2 * j;
            bytes[offset..offset + 2].copy_from_slice(&(v as u16).to_le_bytes());
        }
    }
    ensure!(
        contacts.len() < 2 || bytes[8] != bytes[14],
        "Duplicate touch ID"
    );
    Ok(bytes)
}
#[test]
fn paired_touch_frames() {
    let b = touch_packet(&json!([[0, 0, 0], [1, 1279, 719]])).unwrap();
    assert_eq!(&b[..8], b"ORT1\x02\0\0\0");
    assert_eq!(&b[14..], &[1, 0, 255, 4, 207, 2]);
    assert_eq!(touch_packet(&json!([])).unwrap()[4], 0);
    for a in [
        json!([[1, 1280, 0]]),
        json!([[2, 0, 720]]),
        json!([[1, 0, 1], [1, 2, 2]]),
        json!([[0, 0, 0], [1, 0, 0], [2, 0, 0]]),
    ] {
        assert!(touch_packet(&a).is_err());
    }
}
