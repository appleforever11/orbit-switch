use super::*;
fn quality(v: &Value) -> String {
    match v["size"][1].as_u64() {
        Some(h) => format!("{h}p  ·  {} fps", v["frame_cap"].as_u64().unwrap_or(60)),
        None => "Waiting for video".into(),
    }
}
fn running(v: &Value) -> bool {
    v["recording"] == true || v["finishing"] == true || v["profile_pending"] == true
}
fn bar(ui: &Ui, r: Rect, s: &Value) {
    let signal = s["game_audio"]["receiving"] == true && s["game_audio_enabled"] == true;
    let peak = s["game_audio"]["peak"]
        .as_f64()
        .unwrap_or(0.)
        .clamp(0., 32768.);
    let n = if signal { (peak / 32768.).sqrt() } else { 0. };
    let p = ui.painter();
    for i in 0..28 {
        let hot = (i as f64) < 28. * n;
        let color = if !hot {
            Color32::from_white_alpha(37)
        } else if i > 24 {
            ROSE
        } else if i > 19 {
            GOLD
        } else {
            JADE
        };
        let d = r.width() / 28.;
        p.rect_filled(
            box_at(r, d * i as f32, 0., (d - 2.).max(1.), r.height()),
            2,
            color,
        );
    }
}
impl App {
    fn send_capture(&mut self, cmd: Value) {
        self.bench.eclipse_send(&self.ui_ctx, cmd)
    }
    pub(super) fn start_receiver(&mut self) {
        if self.shot.is_none() && self.bench.eclipse_status().is_null() {
            match crate::dockless::launch(true) {
                Ok(()) => self.eclipse.say("Starting the Orbit USB receiver…"),
                Err(e) => self.eclipse.say(e.to_string()),
            }
        } else {
            self.eclipse_to(Some(Panel::Link));
        }
    }
    fn transport(&mut self, ui: &Ui, r: Rect, s: &Value, quick: bool) {
        let live = s["fresh"] == true;
        let pending = self.bench.eclipse_pending();
        let movie = s["recording"] == true;
        let finished = s["finishing"] == true;
        let paused = s["paused"] == true;
        let can_edit = !pending && !finished && s["owner"] != "agent";
        let ready = live && !pending && s["profile_pending"] != true;
        let recording_enabled = can_edit && (movie || ready && s["busy"] != true);
        let mut x = r.left();
        let n = if movie { 4. } else { 3. };
        let gap = if quick { 5. } else { 8. };
        let size = r.height().min(40.);
        let w = (r.width() - gap * (n - 1.) - size * (n - 2.)) * 0.5;
        let rec = if finished {
            "Saving"
        } else if s["owner"] == "agent" {
            "Agent"
        } else if movie {
            "Stop"
        } else {
            "Record"
        };
        if button(
            ui,
            bx(x, r.top(), w, r.height()),
            rec,
            if w < 78. {
                ""
            } else if movie {
                "square"
            } else {
                "circle"
            },
            rec,
            Paint::Red,
            recording_enabled,
        ) {
            if !movie && s["game_audio_enabled"] == true && s["game_audio"]["receiving"] != true {
                self.eclipse
                    .say("No game audio yet. Wait for audio or mute it before recording.");
            } else {
                self.send_capture(
                    json!({"action":if movie{"stop_recording"}else{"start_recording"}}),
                );
            }
        }
        x += w + gap;
        if movie {
            if button(
                ui,
                bx(x, r.top(), size, r.height()),
                if paused {
                    "Resume recording"
                } else {
                    "Pause recording"
                },
                if paused { "play" } else { "pause" },
                "",
                Paint::Soft,
                can_edit,
            ) {
                self.send_capture(
                    json!({"action":if paused{"resume_recording"}else{"pause_recording"}}),
                );
            }
            x += gap + size;
        }
        let sec = s["replay_seconds"].as_u64().unwrap_or(0);
        let label = if sec == 0 {
            "Replay".to_owned()
        } else if w < 80. {
            format!("{sec}s")
        } else {
            format!("Save {sec}s")
        };
        if button(
            ui,
            bx(x, r.top(), w, r.height()),
            "Instant replay",
            if w < 86. { "" } else { "rotate-ccw" },
            &label,
            Paint::Soft,
            can_edit && ready && !movie,
        ) {
            if sec == 0 {
                self.eclipse.sheet = Some(Sheet::Replay)
            } else if s["replay_ready"] != true {
                self.eclipse
                    .say("Replay is buffering. Wait for a keyframe.")
            } else {
                self.send_capture(json!({"action":"save_replay"}));
            }
        }
        if button(
            ui,
            bx(r.right() - size, r.top(), size, r.height()),
            "Save screenshot",
            "camera",
            "",
            Paint::Soft,
            ready,
        ) {
            self.send_capture(json!({"action":"save_screenshot"}));
        }
    }
    pub(super) fn quick_capture(&mut self, ui: &Ui, r: Rect, status: &Value) {
        let s = &status["studio"];
        let a = r.shrink2(vec2(if r.width() < 280. { 14. } else { 21. }, 16.));
        let compact = a.height() < 205.;
        left(ui, a.min + vec2(0., 12.), "QUICK CAPTURE", 11.5, GOLD, true);
        icon(
            ui.painter(),
            a.right_top() + vec2(-10., 12.),
            "aperture",
            18.,
            GOLD,
        );
        if status["wifi_host"].is_string() {
            left(
                ui,
                a.left_top() + vec2(0., a.height() * 0.30),
                if status["fresh"] == true {
                    "Wi-Fi live"
                } else {
                    "Wi-Fi waiting"
                },
                20.,
                INK,
                true,
            );
            left(
                ui,
                a.left_top() + vec2(0., a.height() * 0.49),
                if status["wifi_duplex"] == true {
                    "Audio + input   ·   Live Control"
                } else {
                    "Wi-Fi video   ·   Capture Studio"
                },
                12.,
                DIM,
                false,
            );
            if button(
                ui,
                bx(a.left(), a.bottom() - 43., a.width(), 38.),
                "Wi-Fi source",
                "monitor",
                "Live Control",
                Paint::Gold,
                true,
            ) {
                self.eclipse_to(Some(Panel::Live));
            }
            return;
        }
        let y = a.top() + a.height() * 0.255;
        if status["connected"] != true {
            left(
                ui,
                pos2(a.left(), y),
                "Connect your Switch",
                if compact { 17. } else { 20. },
                INK,
                true,
            );
            left(
                ui,
                pos2(a.left(), y + 29.),
                "USB-C  ·  Orbit Combo",
                13.,
                DIM,
                false,
            );
            let start = if status.is_null() {
                "Start receiver"
            } else {
                "Connection help"
            };
            if button(
                ui,
                bx(a.left(), a.bottom() - 82., a.width(), 36.),
                start,
                "usb",
                start,
                Paint::Gold,
                true,
            ) {
                self.start_receiver();
            }
        } else {
            let label = if s["recording"] == true {
                format!(
                    "{}  {}",
                    if s["paused"] == true { "Paused" } else { "REC" },
                    elapsed(s["elapsed_ms"].as_u64().unwrap_or(0))
                )
            } else {
                quality(s)
            };
            let size = if compact || a.width() < 239. {
                18.
            } else {
                22.
            };
            left(ui, pos2(a.left(), y), &label, size, INK, true);
            if button(
                ui,
                bx(a.right() - 30., y - 15., 30., 30.),
                "Capture quality",
                "sliders-horizontal",
                "",
                Paint::Plain,
                true,
            ) {
                self.eclipse.sheet = Some(Sheet::Quality)
            }
            let ay = a.top() + a.height() * 0.43;
            let on = s["game_audio_enabled"] == true;
            if button(
                ui,
                bx(a.left() - 3., ay - 14., 28., 28.),
                "Toggle game audio",
                if on { "volume-2" } else { "volume-x" },
                "",
                Paint::Plain,
                !running(s) && !self.bench.eclipse_pending(),
            ) {
                self.send_capture(json!({"action":"configure","game_audio":!on}));
            }
            bar(ui, bx(a.left() + 34., ay - 5., a.width() - 34., 10.), s);
            let th = if compact { 34. } else { 41. };
            self.transport(
                ui,
                bx(
                    a.left(),
                    a.top() + a.height() * 0.65 - th * 0.5,
                    a.width(),
                    th,
                ),
                s,
                true,
            );
        }
        let y = a.bottom() - 15.;
        ui.painter()
            .hline(a.x_range(), y - 20., Stroke::new(1_f32, BORDER));
        let open = hit(
            ui,
            bx(a.left(), y - 16., a.width(), 34.),
            "Open Capture Studio",
        );
        left(
            ui,
            pos2(a.left(), y),
            "Open Capture Studio",
            13.,
            if open.hovered() { INK } else { GOLD },
            true,
        );
        icon(
            ui.painter(),
            pos2(a.right() - 10., y),
            "arrow-up-right",
            17.,
            GOLD,
        );
        if open.clicked() {
            self.eclipse_to(Some(Panel::CaptureStudio))
        }
    }
    pub(super) fn capture_screen(&mut self, ui: &mut Ui, body: Rect, status: &Value) {
        let (stage, side) = sides(body);
        let s = &status["studio"];
        let compact = body.height() < 580.;
        let focus = self.eclipse.focus;
        let r = if focus { body } else { stage };
        glass(ui, r, 22);
        let transport_h = if focus {
            66.
        } else if compact {
            92.
        } else {
            111.
        };
        let v = Rect::from_min_max(r.min + vec2(1., 1.), r.max - vec2(1., transport_h));
        let p = ui.painter();
        p.rect_filled(v, 20, Color32::from_rgb(8, 8, 15));
        if let Some(t) = self
            .bench
            .eclipse_texture()
            .filter(|_| status["fresh"] == true)
        {
            let size = t.size_vec2();
            let screen = Rect::from_center_size(
                v.center(),
                size * (v.width() / size.x).min(v.height() / size.y),
            );
            Image::new(t).corner_radius(15).paint_at(ui, screen);
            let badge = bx(v.right() - 124., v.top() + 15., 107., 28.);
            p.rect_filled(badge, 9, Color32::from_black_alpha(184));
            p.circle_filled(badge.left_center() + vec2(14., 0.), 3.5, JADE);
            left(
                ui,
                badge.left_center() + vec2(25., 0.),
                if status["wifi_host"].is_string() {
                    "WI-FI LIVE"
                } else {
                    "USB LIVE"
                },
                12.,
                INK,
                true,
            );
        } else {
            let on = status["connected"] == true;
            let title = if on {
                "Waiting for fresh video"
            } else {
                "Connect a Switch 2"
            };
            icon(p, v.center() - vec2(0., 58.), "clapperboard", 36., GOLD);
            txt(
                p,
                v.center() - vec2(0., 12.),
                Align2::CENTER_CENTER,
                title,
                22.,
                INK,
                true,
            );
            if !on
                && button(
                    ui,
                    Rect::from_center_size(v.center() + vec2(0., 44.), vec2(218., 41.)),
                    "Studio connection",
                    "usb",
                    if status.is_null() {
                        "Start receiver"
                    } else {
                        "Connection help"
                    },
                    Paint::Gold,
                    true,
                )
            {
                self.start_receiver();
            }
            if on && !self.bench.eclipse_issue().is_empty() {
                txt(
                    p,
                    v.center() + vec2(0., 29.),
                    Align2::CENTER_CENTER,
                    fint(ui, self.bench.eclipse_issue(), v.width() - 42., 13.),
                    13.,
                    DIM,
                    false,
                );
            }
        }
        let toggle = bx(v.right() - 56., v.bottom() - 55., 39., 39.);
        p.rect_filled(toggle, 12, Color32::from_black_alpha(167));
        if button(
            ui,
            toggle,
            "Toggle focus mode",
            if focus { "minimize" } else { "maximize" },
            "",
            Paint::Plain,
            true,
        ) {
            self.eclipse.focus = !focus
        }
        let w = (r.width() - 196.).min(418.);
        let tr = bx(
            r.left() + 17.,
            r.bottom() - if compact || focus { 53. } else { 62. },
            w,
            40.,
        );
        if status["connected"] == true {
            self.transport(ui, tr, s, false);
        } else {
            left(ui, tr.left_center(), "Studio is offline", 14., DIM, true);
        }
        bar(
            ui,
            bx(
                tr.right() + 21.,
                tr.center().y - 6.,
                r.right() - tr.right() - 42.,
                12.,
            ),
            s,
        );
        if !focus {
            let y = v.bottom() + 19.;
            let line = if s["size"].is_array() {
                format!(
                    "{} × {}    ·    {:.0} fps    ·    {:.1} Mb/s",
                    s["size"][0],
                    s["size"][1],
                    s["fps"].as_f64().unwrap_or_default(),
                    s[if status["wifi_host"].is_string() {
                        "wifi_mbps"
                    } else {
                        "usb_mbps"
                    }]
                    .as_f64()
                    .unwrap_or_default()
                )
            } else {
                "Capture Studio".to_string()
            };
            left(ui, pos2(r.left() + 20., y), &line, 12., DIM, false);
            let state = if s["recording"] == true {
                format!("{} dropped", s["dropped"])
            } else if s["finishing"] == true {
                "Saving…".into()
            } else if s["replay_ready"] == true {
                "Replay ready".into()
            } else if s["game_audio"]["receiving"] == true {
                "Audio connected".into()
            } else {
                "Waiting for audio".into()
            };
            right(ui, pos2(r.right() - 21., y), &state, 12., DIM, false);
            self.inspector(ui, side, status)
        }
    }
    fn inspector(&mut self, ui: &mut Ui, r: Rect, status: &Value) {
        glass(ui, r, 22);
        let inner = r.shrink2(vec2(18., 19.));
        let h = inner.height();
        let s = &status["studio"];
        let compact = h < 540.;
        left(ui, inner.min + vec2(0., 14.), "Studio", 22., INK, true);
        if button(
            ui,
            bx(inner.right() - 30., inner.top(), 30., 30.),
            "Capture settings",
            "settings",
            "",
            Paint::Plain,
            true,
        ) {
            self.eclipse.sheet = Some(Sheet::Quality)
        }
        let y0 = inner.top() + if compact { 54. } else { 72. };
        let rh = (h * 0.09).clamp(38., 55.);
        let seconds = s["replay_seconds"].as_u64().unwrap_or(0);
        let name = if seconds == 0 {
            "Off".into()
        } else {
            format!("{seconds} sec")
        };
        let items = [
            ("monitor", "Quality", quality(s)),
            ("clock-3", "Replay", name),
            ("images", "Destination", "Library".into()),
        ];
        for (i, (sym, title, val)) in items.iter().enumerate() {
            if row(
                ui,
                bx(inner.left(), y0 + rh * i as f32, inner.width(), rh),
                &format!("Studio {title}"),
                sym,
                title,
                val,
            ) {
                match i {
                    0 => self.eclipse.sheet = Some(Sheet::Quality),
                    1 => self.eclipse.sheet = Some(Sheet::Replay),
                    _ => self.eclipse_to(Some(Panel::Library)),
                }
            }
        }
        let y = y0 + 3. * rh + 22.;
        let audio = s["game_audio_enabled"] == true;
        left(ui, pos2(inner.left(), y), "GAME AUDIO", 11.5, GOLD, true);
        let percent = s["level"].as_u64().unwrap_or(100).min(100) as u8;
        right(
            ui,
            pos2(inner.right(), y),
            if audio {
                if s["game_audio"]["receiving"] == true {
                    "Receiving"
                } else {
                    "No signal"
                }
            } else {
                "Muted"
            },
            12.,
            DIM,
            false,
        );
        let ready = status["connected"] == true
            && !self.bench.eclipse_pending()
            && s["owner"] != "agent"
            && s["busy"] != true;
        if button(
            ui,
            bx(inner.left(), y + 13., 32., 34.),
            "Toggle recording audio",
            if audio { "volume-2" } else { "volume-x" },
            "",
            Paint::Soft,
            ready && !running(s),
        ) {
            self.send_capture(json!({"action":"configure","game_audio":!audio}));
        }
        let mut value = self.eclipse.level.unwrap_or(percent);
        let mut tool = ui.new_child(
            UiBuilder::new()
                .id_salt("Audio settings")
                .max_rect(bx(inner.left() + 44., y + 14., inner.width() - 44., 32.))
                .layout(Layout::left_to_right(Align::Center)),
        );
        tool.spacing_mut().slider_width = inner.width() - 106.;
        let slide = tool.add_enabled(
            ready && audio && !running(s),
            Slider::new(&mut value, 0..=100).suffix("%"),
        );
        if slide.dragged() {
            self.eclipse.level = Some(value)
        } else {
            self.eclipse.level = None;
            if ready && audio && (slide.changed() || slide.drag_stopped()) {
                self.send_capture(json!({"action":"configure","level":value}));
            }
        }
        let label_y = y + if compact { 72. } else { 92. };
        left(
            ui,
            pos2(inner.left(), label_y),
            "Latest clips",
            16.,
            INK,
            true,
        );
        if button(
            ui,
            bx(inner.right() - 53., label_y - 15., 54., 30.),
            "All captures",
            "images",
            "All",
            Paint::Plain,
            true,
        ) {
            self.eclipse_to(Some(Panel::Library))
        }
        self.eclipse.media.latest(
            ui,
            Rect::from_min_max(pos2(inner.left(), label_y + 20.), inner.max),
        );
    }
    pub(super) fn eclipse_sheet(&mut self, ctx: &Context, which: Sheet, status: &Value) {
        let studio = &status["studio"];
        let ready = status["connected"] == true
            && studio["busy"] != true
            && !running(studio)
            && !self.bench.eclipse_pending();
        let mut close = false;
        let modal=Modal::new(Id::new("eclipse options")).frame(Frame::new().fill(Color32::from_rgb(34,32,55)).corner_radius(22).stroke(Stroke::new(1_f32,BORDER)).inner_margin(24)).show(ctx,|ui|{
        ui.set_width(420.);
        ui.horizontal(|ui|{
            ui.heading(match which{Sheet::Tools=>"Orbit  ·  Eclipse",Sheet::Access=>"Agent access",Sheet::Stop=>"Stop all agents?",Sheet::Quality=>"Capture quality",Sheet::Replay=>"Instant replay"});
            ui.with_layout(Layout::right_to_left(Align::Center),|ui|{close=image_button(ui,"x","Close dialog");});
        });
        ui.separator();
        match which{
        Sheet::Tools=>{
            Grid::new("more controls").num_columns(2).spacing([10.,8.]).show(ui,|ui|{
                let choices=[
                    Panel::Link, Panel::Storage, Panel::Model, Panel::Colors, Panel::Themes, Panel::Album, Panel::Backups,Panel::Bench,Panel::Scene,Panel::Support,Panel::Privacy,Panel::About,
                    #[cfg(target_os="macos")] Panel::Dns,
                    #[cfg(not(target_os="macos"))] Panel::Studio,
                ];
                for (n,panel) in choices.into_iter().enumerate(){
                    if ui.add_sized(vec2(202.,35.),Button::new(panel.name())).clicked(){
                        self.eclipse_to(Some(panel));close=true;
                    }
                    if n%2==1{ui.end_row()}
                }
            });
            ui.separator();
            ui.checkbox(&mut self.prefs.reduced_motion,"Reduce motion and increase contrast");
            ui.checkbox(&mut self.prefs.display,"Show wallpaper in Gallery");
            if self.prefs.model==Generation::Two{ui.checkbox(&mut self.prefs.lid,"Raise game-card cover");}
            let idle=!self.browser.busy && self.browser.waiting.is_none() && self.browser.verification.is_none() && !self.snapshot.exchange_busy() && !self.bench.transferring() && !self.orbit_scan_busy() && !self.bench.eclipse_pending() && self.bench.eclipse_status()["recording"]!=true && self.bench.eclipse_status()["finishing"]!=true;
            ui.horizontal(|ui|{
                if ui.add_enabled(idle,Button::new("Switch 2 setup")).clicked(){self.eclipse_to(Some(Panel::Live));self.eclipse.pairing.open=self.panel==Some(Panel::Live);close=true;}
                for (label,demo) in [("Setup guide",false),("Try demo",true)] {
                    if ui.add_enabled(idle,Button::new(label)).clicked(){
                        self.bench.eclipse_poll(ui.ctx(),0);
                        self.studio.clear_eclipse_live();
                        self.tour=Some(tour::Tour::new(false,demo));
                        close=true;
                    }
                }
            });
            if !idle {note(ui,"Finish ongoing tasks before opening setup or demo.");}
        }
        Sheet::Quality=>{
            for (key,title) in [("720p60","720p60  ·  Recommended for file transfers"),("720p30","720p30  ·  Lower recording load"),("1080p","1080p  ·  More detail")]{if ui.add_enabled(ready,Button::new(title)).clicked(){
                self.send_capture(json!({"action":"capture_profile","profile":key}));close=true;
            }}
            let mut high=studio["high_bitrate"]==true;
            if ui.add_enabled(ready,Checkbox::new(&mut high,"High bitrate")).changed(){self.send_capture(json!({"action":"configure","high_bitrate":high}));}
            note(ui,"1080p may stall file transfers. Change quality while idle. The picture rate is measured at the receiver.");
        }
        Sheet::Replay=>{
            note(ui,"Replay uses up to 256 MiB. Saving, changing duration, or switching audio clears the buffer.");
            for (sec,title) in [(0,"Off"),(30,"30 seconds"),(60,"60 seconds"),(120,"120 seconds")]{
                if ui.add_enabled(ready,Button::selectable(studio["replay_seconds"]==sec,title)).clicked(){
                    self.send_capture(json!({"action":"configure","replay_seconds":sec}));close=true;
                }
            }
        }
        Sheet::Stop=>{
            #[cfg(any(windows,target_os="linux"))]
            ui.label("This releases controller input, clears the queue and revokes session and saved permissions.");
            #[cfg(target_os="macos")]
            ui.label("This releases controller input, clears the queue and forgets saved access for all AI apps. You’ll need to approve them again.");
            ui.horizontal(|ui|{
                if ui.button("Cancel").clicked(){close=true}
                if ui.add(Button::new(RichText::new("Stop and forget access").color(ROSE))).clicked(){self.send_capture(json!({"action":"stop_agents"}));close=true;}
            });
        }
        Sheet::Access=>{
            #[cfg(any(windows,target_os="linux"))]
            ui.label("Connect the USB receiver and start an MCP client. Check the client ID in Agents before approving access. Eligible native apps can be remembered by executable fingerprint.");
            #[cfg(target_os="macos")]
            ui.label("Use the Orbit menu bar item to manage each verified app’s saved access. Full access includes screen, audio, recordings and extended microSD writes.");
            #[cfg(any(windows,target_os="linux"))]
            ui.label("Only one owner can send input. USB input must be enabled separately.");
            #[cfg(target_os="macos")]
            ui.label("Only one owner can send input. On a handoff the next owner must request control before automatic input starts.");
            if ui.button("Advanced control").clicked(){self.eclipse_to(Some(Panel::Bench));close=true;}
        }}
    });
        if close || modal.should_close() {
            self.eclipse.sheet = None;
        }
    }
}
