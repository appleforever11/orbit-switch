use super::*;

fn field<'a>(v: &'a Value, key: &str) -> &'a str {
    v[key].as_str().unwrap_or_default()
}

fn scope(agent: &Value) -> String {
    let count = agent["mask"].as_u64().unwrap_or(0).count_ones();
    match (count, agent["control"] == true, agent["fullAccess"] == true) {
        (0, false, _) => "No grants".into(),
        (0, true, _) => "Control eligibility only".into(),
        (9, true, true) => "Full access · Saved".into(),
        (1, _, _) => "1 permission".into(),
        (n, _, _) => format!("{n} permissions"),
    }
}

fn when(s: &str) -> String {
    // Audit rows carry a local offset and use a twelve-hour clock.
    let mut parts = s.split_whitespace().skip(3);
    match (parts.next(), parts.next()) {
        (Some(t), Some(suffix @ ("AM" | "PM"))) => {
            format!(
                "{} {suffix}",
                t.split('.').next().unwrap_or(t).trim_start_matches('0')
            )
        }
        _ => String::new(),
    }
}

fn area(ui: &mut Ui, rect: Rect, key: &str) -> Ui {
    let mut content = ui.new_child(
        UiBuilder::new()
            .max_rect(rect)
            .id_salt(key)
            .layout(Layout::top_down(Align::Min)),
    );
    content.set_clip_rect(rect.intersect(ui.clip_rect()));
    content.spacing_mut().item_spacing.y = 0.;
    content
}

fn title(ui: &Ui, rect: Rect, label: &str, symbol: &str) {
    left(ui, rect.left_top() + vec2(0., 14.), label, 19., INK, true);
    icon(
        ui.painter(),
        rect.right_top() + vec2(-13., 14.),
        symbol,
        22.,
        DIM,
    );
}

fn activity(ui: &mut Ui, bounds: Rect, dash: &Value, compact: bool) {
    let rows = dash["history"]
        .as_array()
        .map(Vec::as_slice)
        .unwrap_or_default();
    let mut body = area(ui, bounds, "eclipse_activity");
    if rows.is_empty() {
        body.add_space(18.);
        body.label(RichText::new("No recent agent activity").color(DIM));
        return;
    }
    ScrollArea::vertical()
        .id_salt("history")
        .auto_shrink([false, false])
        .show(&mut body, |ui| {
            let height = if compact { 51. } else { 61. };
            for entry in rows {
                let (r, response) =
                    ui.allocate_exact_size(vec2(ui.available_width() - 8., height), Sense::hover());
                if !ui.is_rect_visible(r) {
                    continue;
                }
                ui.painter()
                    .hline(r.x_range(), r.top(), Stroke::new(1_f32, SOFT_EDGE));
                let stamp = field(entry, "time");
                let time = when(stamp);
                let op = field(entry, "operation").replace('_', " ");
                let actor = field(entry, "agent");
                let result = field(entry, "result");
                let healthy = matches!(result, "OK" | "Completed");
                let shade = if healthy { GOLD } else { ROSE };
                icon(
                    ui.painter(),
                    r.left_center() + vec2(11., 0.),
                    if healthy { "activity" } else { "circle-alert" },
                    17.,
                    shade,
                );
                let x = r.left() + 30.;
                let y = r.center().y;
                left(
                    ui,
                    pos2(x, y - 10.),
                    &fint(ui, actor, r.width() - 128., 14.),
                    14.,
                    INK,
                    true,
                );
                right(ui, pos2(r.right(), y - 10.), &time, 11., DIM, false);
                left(
                    ui,
                    pos2(x, y + 10.),
                    &fint(ui, &format!("{op} · {result}"), r.width() - 30., 12.),
                    12.,
                    if healthy { DIM } else { ROSE },
                    false,
                );
                response.on_hover_text(format!("{stamp}\n{actor}\n{op} · {result}"));
            }
        });
}

impl App {
    pub(super) fn agents_screen(&mut self, ui: &mut Ui, rect: Rect, status: &Value) {
        let dash = &status["dashboard"];
        let compact = rect.width() < 980. || rect.height() < 535.;
        let gap = if compact { 14. } else { 21. };
        let pad = if compact { 16. } else { 24. };
        let frame = if compact {
            rect
        } else {
            rect.shrink2(vec2(30., 9.))
        };
        let heading = if compact { 58. } else { 77. };
        let width = (frame.width() - gap) * 0.5;
        let height = frame.height() - heading;
        let connected = status["connected"] == true;
        let pending = self.bench.eclipse_pending();
        let ready = connected
            && status["fresh"] == true
            && status["studio"]["busy"] != true
            && status["studio"]["owner"] != "agent"
            && !pending;
        let mut agents = dash["agents"]
            .as_array()
            .into_iter()
            .flatten()
            .collect::<Vec<_>>();
        agents.sort_by_key(|row| match field(row, "role") {
            "Owner" => 0,
            r if r.starts_with("Waiting") => 1,
            _ => 2,
        });
        let queue = dash["queue"].as_u64().unwrap_or(0);
        let n = agents.len();
        let summary = if !connected {
            "Receiver offline".to_owned()
        } else {
            format!(
                "{n} agent{}  ·  {queue} waiting",
                if n == 1 { "" } else { "s" }
            )
        };
        left(
            ui,
            frame.left_top() + vec2(0., 22.),
            "Agent control",
            if compact { 29. } else { 35. },
            INK,
            true,
        );
        right(
            ui,
            frame.right_top()
                + vec2(
                    if cfg!(any(windows,target_os = "linux")) && dash.is_object() {
                        -159.
                    } else {
                        0.
                    },
                    24.,
                ),
            &summary,
            14.,
            DIM,
            false,
        );

        let a = box_at(frame, 0., heading, width, height);
        let b = box_at(frame, width + gap, heading, width, height);
        glass(ui, a, 22);
        glass(ui, b, 22);
        let l = a.shrink(pad);
        let r = b.shrink(pad);
        title(ui, l, "Controller access", "gamepad-2");
        title(ui, r, "Recent activity", "clock-3");
        let inner_h = if compact { 40. } else { 48. };
        let hint_h = if compact { 60. } else { 71. };
        let base = l.bottom() - 39.;
        let hint = bx(l.left(), base - hint_h - 14., l.width(), hint_h);
        let rows = Rect::from_min_max(
            l.left_top() + vec2(0., inner_h),
            pos2(l.right(), hint.top() - 8.),
        );
        let mut viewer = area(ui, rows, "eclipse_agents");
        let mut target = None;
        if agents.is_empty() {
            viewer.add_space(24.);
            viewer.heading(if connected {
                "No agents connected"
            } else {
                "Connect your Switch 2"
            });
            viewer.add_space(10.);
            note(
                &mut viewer,
                if connected {
                    "Open MCP setup to connect an app. Its session appears here after the first request."
                } else {
                    "Start the USB receiver and connect over USB-C. Access requires your approval unless you’ve saved it for a verified app."
                },
            );
        } else {
            let row_h = if compact { 77. } else { 94. };
            ScrollArea::vertical()
                .id_salt("agent_list")
                .auto_shrink([false, false])
                .show(&mut viewer, |ui| {
                    for agent in &agents {
                        let (line, _) = ui.allocate_exact_size(
                            vec2(ui.available_width() - 8., row_h),
                            Sense::hover(),
                        );
                        if !ui.is_rect_visible(line) {
                            continue;
                        }
                        ui.painter().hline(
                            line.x_range(),
                            line.top(),
                            Stroke::new(1_f32, SOFT_EDGE),
                        );
                        let id = agent["id"].as_u64().unwrap_or_default();
                        let role = field(agent, "role");
                        let owner = role == "Owner";
                        let name = field(agent, "name");
                        let verified = agent["trusted"] == true;
                        let dim = if compact { 35. } else { 45. };
                        let avatar = Rect::from_center_size(
                            line.left_center() + vec2(dim * 0.5, 0.),
                            Vec2::splat(dim),
                        );
                        if verified {
                            self.eclipse.avatar(ui, avatar, name)
                        } else {
                            icon(ui.painter(), avatar.center(), "bot", 22., DIM);
                        }
                        let x = avatar.right() + 12.;
                        let y = line.center().y;
                        let width = line.right() - x - 116.;
                        let label = format!("{name} #{id}");
                        let sub = format!(
                            "{} · {}",
                            if verified {
                                if cfg!(windows){"Native host"}else{"Verified"}
                            } else if agent["native"].is_string() {
                                "Native CLI"
                            } else {
                                "Session only"
                            },
                            scope(agent)
                        );
                        let detail = field(agent, "activity");
                        let state = if detail.is_empty() {
                            role.to_owned()
                        } else {
                            format!("{role} · {detail}")
                        };
                        left(
                            ui,
                            pos2(x, y - 20.),
                            &fint(ui, &label, width, 14.),
                            14.,
                            INK,
                            true,
                        );
                        left(
                            ui,
                            pos2(x, y + 1.),
                            &fint(ui, &sub, width, 12.),
                            12.,
                            DIM,
                            false,
                        );
                        left(
                            ui,
                            pos2(x, y + 19.),
                            &fint(ui, &state, width, 12.),
                            12.,
                            if owner { JADE } else { DIM },
                            false,
                        );
                        let explanation = dash["rows"]
                            .as_array()
                            .and_then(|rows| {
                                rows.iter().find(|v| {
                                    v[0].as_str()
                                        .is_some_and(|s| s.contains(&format!(" #{id} · ")))
                                })
                            })
                            .and_then(|v| v[1].as_str())
                            .unwrap_or("");
                        ui.interact(
                            bx(x, line.top() + 1., width, line.height() - 2.),
                            ui.id().with(("agent_details", id)),
                            Sense::hover(),
                        )
                        .on_hover_text(format!("{label}\n{sub}\n{state}\n{explanation}"));
                        if owner {
                            let active = dash["armed"] == true && status["fresh"] == true;
                            ui.painter().circle_filled(
                                line.right_center() - vec2(83., 0.),
                                3.5,
                                if active { JADE } else { GOLD },
                            );
                            right(
                                ui,
                                line.right_center(),
                                if active { "In control" } else { "Input off" },
                                13.,
                                if active { JADE } else { GOLD },
                                true,
                            );
                        } else if agent["control"] == true {
                            if button(
                                ui,
                                bx(line.right() - 109., y - 18., 109., 36.),
                                &format!("Give control to {label}"),
                                "",
                                "Give control",
                                Paint::Soft,
                                ready,
                            ) {
                                target = Some(id);
                            }
                        } else {
                            right(
                                ui,
                                line.right_center(),
                                if agent["mask"] == 0 {
                                    "No access"
                                } else {
                                    "Observer"
                                },
                                12.,
                                DIM,
                                true,
                            );
                        }
                    }
                });
        }
        if let Some(id) = target {
            self.bench.eclipse_send(
                ui.ctx(),
                json!({"action":"give_control","id":id,"generation":dash["generation"]}),
            );
        }
        ui.painter()
            .rect_filled(hint, 12, Color32::from_white_alpha(10));
        icon(
            ui.painter(),
            hint.left_center() + vec2(21., 0.),
            "shield-check",
            18.,
            GOLD,
        );
        let x = hint.left() + 41.;
        let heading = if !connected {
            "Waiting for the USB receiver"
        } else if status["fresh"] != true {
            "Waiting for fresh video"
        } else if !ready {
            "Handoffs resume when active work finishes"
        } else if dash["owner"].is_null() {
            "No one holds control"
        } else if dash["armed"] == true {
            "Only the current owner can send input"
        } else {
            "Owner assigned · Input off"
        };
        left(
            ui,
            pos2(x, hint.center().y - 10.),
            &fint(ui, heading, hint.width() - 49., 13.),
            13.,
            INK,
            true,
        );
        let input = field(dash, "input");
        let detail = if !connected {
            "Choose receiver tools to get connected."
        } else if input.is_empty() || input == "No agent input held" {
            "Changing owners releases held buttons."
        } else {
            input
        };
        left(
            ui,
            pos2(x, hint.center().y + 10.),
            &fint(ui, detail, hint.width() - 49., 12.),
            12.,
            DIM,
            false,
        );
        #[cfg(any(windows,target_os = "linux"))]
        self.linux_permissions(ui, frame, l, base, status, &agents);
        #[cfg(target_os = "macos")]
        if button(
            ui,
            bx(l.left(), base, 163., 39.),
            "Agent permissions",
            "lock",
            "Permissions",
            Paint::Soft,
            true,
        ) {
            self.eclipse.sheet = Some(Sheet::Access);
        }
        let advanced = if connected {
            "MCP setup"
        } else {
            "Receiver tools"
        };
        let button_w = if cfg!(any(windows,target_os = "linux")) && connected {
            104.
        } else if connected {
            123.
        } else {
            149.
        };
        if button(
            ui,
            bx(l.right() - button_w, base, button_w, 39.),
            "Receiver tools and MCP setup",
            "settings",
            advanced,
            Paint::Plain,
            true,
        ) {
            self.eclipse_to(Some(Panel::Bench));
        }
        let timeline = Rect::from_min_max(r.left_top() + vec2(0., inner_h), r.max);
        activity(ui, timeline, dash, compact);
    }
}

// Keep edits in memory only. A permission draft never follows a replacement
// process, attachment, reconnected receiver or different control owner.
#[cfg(any(windows,target_os = "linux"))]
#[derive(Clone, Default)]
struct SessionEditor {
    id: u64,
    mask: u64,
    control: bool,
    revision: String,
    remember: bool,
}
#[cfg(any(windows,target_os = "linux"))]
impl SessionEditor {
    fn from_agent(agent: &Value, dash: &Value) -> Self {
        Self {
            id: agent["id"].as_u64().unwrap_or_default(),
            mask: agent["mask"].as_u64().unwrap_or_default(),
            control: agent["control"] == true,
            revision: field(dash, "revision").to_owned(),
            remember: false,
        }
    }
}
#[cfg(any(windows,target_os = "linux"))]
impl App {
    fn linux_permissions(
        &mut self,
        ui: &mut Ui,
        frame: Rect,
        l: Rect,
        base: f32,
        status: &Value,
        agents: &[&Value],
    ) {
        let dash = &status["dashboard"];
        let available = status["connected"] == true && !self.bench.eclipse_pending();
        let key = Id::new("orbit-session-permissions");
        let mut editor = ui.ctx().data_mut(|d| d.remove_temp::<SessionEditor>(key));
        if button(
            ui,
            bx(
                l.left(),
                base,
                if status["connected"] == true {
                    116.
                } else {
                    163.
                },
                39.,
            ),
            "Agent permissions",
            "lock",
            "Permissions",
            Paint::Soft,
            !self.bench.eclipse_pending(),
        ) {
            if !(available && !agents.is_empty())
                && !dash["nativeSaved"]
                    .as_object()
                    .is_some_and(|s| !s.is_empty())
            {
                self.eclipse.sheet = Some(Sheet::Access);
                return;
            }
            let mut draft =
                SessionEditor::from_agent(agents.first().copied().unwrap_or(&Value::Null), dash);
            if draft.id == 0 || !available {
                draft.id = u64::MAX;
            }
            editor = Some(draft);
        }
        let armed = dash["armed"] == true;
        let can_arm = dash["inputSupported"] == true
            && status["fresh"] == true
            && agents
                .iter()
                .any(|a| a["control"] == true && (a["mask"].as_u64().unwrap_or_default() & 1) != 0);
        if status["connected"] == true
            && button(
                ui,
                bx(l.left() + 121., base, (l.width() - 230.).min(133.), 39.),
                "Toggle controller input",
                "",
                if armed {
                    "Disable input"
                } else {
                    "Enable input"
                },
                Paint::Soft,
                available && (armed || can_arm),
            )
        {
            self.bench.eclipse_send(
                ui.ctx(),
                json!({"action":"session_input","enabled":!armed,
                "revision":dash["revision"],"generation":dash["generation"]}),
            );
        }
        if dash.is_object()
            && button(
                ui,
                bx(frame.right() - 150., frame.top() + 5., 150., 38.),
                "Pause USB receiver",
                "pause",
                "Pause receiver",
                Paint::Soft,
                !self.bench.eclipse_pending(),
            )
        {
            editor = Some(SessionEditor::from_agent(&Value::Null, dash));
        }
        let Some(mut edit) = editor else { return };
        let mut close = false;
        let modal=Modal::new(key.with("editor"))
            .frame(Frame::new().fill(Color32::from_rgb(34,32,55)).corner_radius(22)
                .stroke(Stroke::new(1_f32,BORDER)).inner_margin(24))
            .show(ui.ctx(),|ui|{
            ui.set_width(420.);
            let pause=edit.id==0;
            ui.heading(if pause{"Pause USB receiver?"}else{"Session permissions"});
            ui.separator();
            if edit.revision!=field(dash,"revision") || !dash.is_object(){
                ui.label("The session changed. Reopen this panel to review current access.");
                close=ui.button("Close").clicked();
                return;
            }
            if pause{
                ui.label("Pausing disconnects the shared video feed and ends agent access. Start the receiver from Orbit to resume.");
                ui.horizontal(|ui|{
                    if ui.button("Cancel").clicked(){close=true}
                    if ui.button("Pause receiver").clicked(){
                        self.bench.eclipse_send(ui.ctx(),json!({"action":"pause_receiver","revision":edit.revision}));
                        close=true;
                    }
                });
                return;
            }
            if let Some(saved)=dash["nativeSaved"].as_object().filter(|v|!v.is_empty()){
                ui.collapsing("Saved native clients",|ui|{
                    ScrollArea::vertical().max_height(100.).show(ui,|ui|{
                        for (key,rights) in saved{
                            let Some((path,hash))=key.split_once('|') else{continue};
                            ui.horizontal(|ui|{
                                ui.label(format!("{path} · {}",hash.chars().take(10).collect::<String>())).on_hover_text(format!("SHA-256 {hash}"));
                                if ui.button("Forget").clicked(){
                                    self.bench.eclipse_send(ui.ctx(),json!({"action":"forget_native","revision":edit.revision,"native":key}));
                                    close=true;
                                }
                            });
                            let names=dash["scopes"].as_array().into_iter().flatten().filter(|scope|scope[0].as_u64().unwrap_or(0)&rights[0].as_u64().unwrap_or(0)!=0).filter_map(|s|s[1].as_str()).collect::<Vec<_>>().join(" · ");
                            ui.small(format!("{} · {names}",if rights[1]==true{"May request control"}else{"Observer"}));
                        }
                    });
                });
            }
            if edit.id==u64::MAX{if ui.button("Close").clicked(){close=true}return;}
            let label=|a:&Value|format!("#{}  {}",a["id"],field(a,"name"));
            let Some(selected)=agents.iter().find(|a|a["id"]==edit.id) else{close=true;return};
            ComboBox::from_id_salt("agent").width(ui.available_width())
                .selected_text(label(selected)).show_ui(ui,|ui|{
                    for a in agents{
                        if ui.selectable_label(a["id"]==edit.id,label(a)).clicked(){
                            edit=SessionEditor::from_agent(a,dash);
                        }
                    }
                });
            ui.add_space(5.);
            let native=agents.iter().find(|a|a["id"]==edit.id).and_then(|a|a["native"].as_str());
            if let Some((path,hash))=native.and_then(|key|key.split_once('|')){
                ui.checkbox(&mut edit.remember,format!("Remember selected access for {path}"));
                ui.small(format!("System install · SHA-256 {}…",hash.chars().take(16).collect::<String>())).on_hover_text(hash);
                if edit.remember {ui.small("Applies to future sessions of this exact executable. Other active sessions of this client lose their grants.");}
            }else{ui.label("Check the ID in MCP control_status. The name is self-reported. This client only supports session access.");}
            ui.add_space(6.);
            Grid::new("session-scopes").num_columns(2).spacing([14.,8.]).show(ui,|ui|{
                ui.checkbox(&mut edit.control,"May request control");
                for (i,scope) in dash["scopes"].as_array().into_iter().flatten().enumerate(){
                    let Some(bit)=scope[0].as_u64() else{continue};
                    let mut on=edit.mask & bit!=0;
                    if ui.checkbox(&mut on,scope[1].as_str().unwrap_or("Permission")).changed(){
                        if on {edit.mask|=bit}else{edit.mask&=!bit}
                    }
                    if i%2==0{ui.end_row();}
                }
            });
            ui.add_space(6.);
            ui.small("Input requires screen access, control eligibility and Enable input. Changing controller access disables input.");
            ui.separator();
            ui.horizontal(|ui|{
                let revoke=ui.button(RichText::new("Revoke session").color(ROSE)).clicked();
                if ui.button("Cancel").clicked(){close=true}
                if revoke||ui.add_enabled(available,Button::new(if edit.remember{"Save and apply"}else{"Apply to session"})).clicked(){
                    self.bench.eclipse_send(ui.ctx(),json!({"action":"session_access","id":edit.id,
                        "mask":if revoke{0}else{edit.mask},"control":!revoke&&edit.control,
                        "native":native,"remember":!revoke&&edit.remember,
                        "revision":edit.revision,"generation":dash["generation"]}));
                    close=true;
                }
            });
        });
        if !close && !modal.should_close() {
            ui.ctx().data_mut(|d| d.insert_temp(key, edit))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn access_summary_does_not_imply_more_than_the_live_grant() {
        let mut a = json!({"mask":0,"control":false,"fullAccess":true});
        assert_eq!(scope(&a), "No grants");
        a["mask"] = json!(1);
        assert_eq!(scope(&a), "1 permission");
        a["mask"] = json!(511);
        a["control"] = json!(true);
        assert_eq!(scope(&a), "Full access · Saved");
        a["fullAccess"] = json!(false);
        assert_eq!(scope(&a), "9 permissions");
    }
    #[test]
    fn audit_time_keeps_period() {
        assert_eq!(when("Dec 28 2026 05:46:39.006 PM -05:00"), "5:46:39 PM");
        assert_eq!(when("unknown"), "");
    }
}
