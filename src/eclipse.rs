mod gamepad;
mod health;
mod recovery;
pub(crate) fn connection_check(u:&mut Ui,s:&Value){health::checks(u,s)}
// Eclipse is the shared desktop shell. The macOS receiver owns USB and the encoder.
// The shell never opens a second device, launches a game, or grants an agent access.
use super::*;
use serde_json::{Value, json};
mod capture;
mod library;
mod live;
mod stream;
pub(crate) mod tour;

const GOLD: Color32 = Color32::from_rgb(255, 210, 147);
const HONEY: Color32 = Color32::from_rgb(255, 199, 129);
const DIM: Color32 = Color32::from_rgb(196, 194, 215);
const JADE: Color32 = Color32::from_rgb(110, 229, 184);
const ROSE: Color32 = Color32::from_rgb(255, 167, 165);
const NIGHT: Color32 = Color32::from_rgb(17, 16, 29);
const BORDER: Color32 = Color32::from_rgba_premultiplied(39, 39, 39, 39);
const SOFT_EDGE: Color32 = Color32::from_rgba_premultiplied(23, 23, 23, 23);
const TABS: [(Option<Panel>, &str, &str); 7] = [
    (None, "gamepad-2", "Console"),
    (Some(Panel::CaptureStudio), "clapperboard", "Capture Studio"),
    (Some(Panel::Library), "images", "Library"),
    (Some(Panel::Apps), "layout-grid", "Homebrew"),
    (Some(Panel::Transfer), "folder", "Files"),
    (Some(Panel::Agents), "users", "Agents"),
    (Some(Panel::Live), "monitor", "Live Control"),
];
#[derive(PartialEq, Copy, Clone, Debug)]
enum Sheet {
    Tools,
    Quality,
    Replay,
    Stop,
    Access,
}
pub(crate) struct State {
    control: live::Control,
    pub(super) pairing: crate::pairing::Wizard,
    pub(crate) recovery:recovery::Manager,
    stream: stream::Controls,
    wifi_address: String,
    wifi_edit: bool,
    pub(crate) enabled: bool,
    pub(crate) focus: bool,
    pub(crate) preview: bool,
    pub(crate) advanced_files: bool,
    sheet: Option<Sheet>,
    backgrounds: [Option<TextureHandle>; 3],
    chat: TextureHandle,
    glm: TextureHandle,
    media: library::Library,
    view: Option<usize>,
    goal: Option<(f32, f32)>,
    last_notice: String,
    last_file: String,
    toast: Option<(String, Instant)>,
    last_issue: String,
    level: Option<u8>,
    pub(crate) presented: Option<u64>,
    preview_stats: Option<(Instant, u64, Instant)>,
}
fn decode(ctx: &Context, label: &str, bytes: &[u8]) -> TextureHandle {
    let im = image::load_from_memory(bytes)
        .expect("bundled Eclipse artwork")
        .to_rgba8();
    ctx.load_texture(
        label,
        ColorImage::from_rgba_unmultiplied([im.width() as usize, im.height() as usize], &im),
        TextureOptions::LINEAR,
    )
}
impl State {
    pub(crate) fn new(ctx: &Context) -> Self {
        Self {
            control: Default::default(),
            pairing: Default::default(),
            recovery:Default::default(),
            stream: Default::default(),
            wifi_address: String::new(),
            wifi_edit: false,
            enabled: std::env::var_os("ORBIT_CLASSIC_UI").is_none(),
            focus: false,
            preview: true,
            advanced_files: false,
            sheet: None,
            backgrounds: Default::default(),
            chat: decode(ctx, "ChatGPT", include_bytes!("../assets/eclipse/chat.png")),
            glm: decode(ctx, "ZCode", include_bytes!("../assets/eclipse/glm.png")),
            media: Default::default(),
            view: Some(0),
            goal: None,
            last_notice: String::new(),
            last_file: String::new(),
            toast: None,
            last_issue: String::new(),
            level: None,
            presented: None,
            preview_stats: (std::env::var_os("ORBIT_PREVIEW_STATS").is_some())
                .then(|| (Instant::now(), 0, Instant::now())),
        }
    }
    fn backdrop(&mut self, ui: &Ui, r: Rect, light: u8, console: bool, reduce: bool) {
        let i = usize::from(light.min(2));
        let t = self.backgrounds[i].get_or_insert_with(|| {
            decode(
                ui.ctx(),
                "Eclipse",
                [
                    &include_bytes!("../assets/eclipse/scene-0.jpg")[..],
                    &include_bytes!("../assets/eclipse/scene-1.jpg")[..],
                    &include_bytes!("../assets/eclipse/scene-2.jpg")[..],
                ][i],
            )
        });
        ui.painter().image(t.id(), r, uv(), Color32::WHITE);
        if !console || reduce {
            ui.painter().rect_filled(
                r,
                0,
                Color32::from_rgba_unmultiplied(
                    11,
                    10,
                    23,
                    if console {
                        95
                    } else if reduce {
                        239
                    } else {
                        186
                    },
                ),
            );
        }
    }
    pub(crate) fn say(&mut self, message: impl Into<String>) {
        self.toast = Some((message.into(), Instant::now()));
    }
    fn avatar(&self, ui: &Ui, r: Rect, name: &str) {
        let name = name.to_ascii_lowercase();
        if name == "claude" {
            let size = r.width().min(r.height());
            let painter = ui.painter();
            painter.rect_filled(r, (size * 0.23) as u8, Color32::from_rgb(188, 78, 42));
            for i in 0..12 {
                let ray = Vec2::angled(i as f32 * std::f32::consts::TAU / 12.0);
                painter.line_segment(
                    [r.center() + ray * size * 0.12, r.center() + ray * size * 0.36],
                    Stroke::new(size * 0.056, Color32::WHITE),
                );
            }
            return;
        }
        let t = if name.contains("chatgpt") || name.contains("codex") {
            &self.chat
        } else if name.contains("glm") || name.contains("zode") || name.contains("zcode") {
            &self.glm
        } else {
            icon(ui.painter(), r.center(), "bot", 19., DIM);
            return;
        };
        Image::new(t)
            .corner_radius((r.width() * 0.23) as u8)
            .paint_at(ui, r)
    }
}
fn uv() -> Rect {
    Rect::from_min_max(Pos2::ZERO, pos2(1., 1.))
}
fn bx(x: f32, y: f32, w: f32, h: f32) -> Rect {
    Rect::from_min_size(pos2(x, y), vec2(w.max(1.), h.max(1.)))
}
fn box_at(r: Rect, x: f32, y: f32, w: f32, h: f32) -> Rect {
    bx(r.left() + x, r.top() + y, w, h)
}
fn glass(ui: &Ui, r: Rect, rad: u8) {
    ui.painter().rect(
        r,
        rad,
        Color32::from_rgba_unmultiplied(25, 23, 43, 212),
        Stroke::new(1_f32, BORDER),
        StrokeKind::Inside,
    );
}
fn left(ui: &Ui, at: Pos2, s: &str, size: f32, color: Color32, strong: bool) {
    txt(
        ui.painter(),
        at,
        Align2::LEFT_CENTER,
        s,
        size,
        color,
        strong,
    );
}
fn right(ui: &Ui, at: Pos2, s: &str, size: f32, color: Color32, strong: bool) {
    txt(
        ui.painter(),
        at,
        Align2::RIGHT_CENTER,
        s,
        size,
        color,
        strong,
    );
}
fn fint(ui: &Ui, s: &str, w: f32, size: f32) -> String {
    let mut v = s.to_string();
    let mut clipped = false;
    while !v.is_empty()
        && ui
            .painter()
            .layout_no_wrap(v.clone(), bold(size), INK)
            .size()
            .x
            > w - 10.
    {
        v.pop();
        clipped = true;
    }
    if clipped {
        v.push('…')
    }
    v
}
#[derive(Clone, Copy)]
enum Paint {
    Plain,
    Soft,
    Gold,
    Red,
    Danger,
    Pick(bool),
}
fn button(ui: &Ui, r: Rect, id: &str, sym: &str, t: &str, kind: Paint, enabled: bool) -> bool {
    let resp = enabled.then(|| hit(ui, r, id));
    let hover = resp.as_ref().is_some_and(Response::hovered);
    let (mut fg, mut fill, round) = match kind {
        Paint::Plain => (INK, Color32::TRANSPARENT, 10),
        Paint::Soft => (INK, Color32::from_white_alpha(18), 11),
        Paint::Gold => (Color32::from_rgb(43, 28, 11), HONEY, 11),
        Paint::Red => (Color32::WHITE, Color32::from_rgb(213, 59, 65), 11),
        Paint::Danger => (ROSE, Color32::from_rgb(69, 34, 53), 16),
        Paint::Pick(true) => (Color32::WHITE, Color32::from_white_alpha(43), 17),
        Paint::Pick(false) => (DIM, Color32::TRANSPARENT, 17),
    };
    if !enabled {
        fg = fg.gamma_multiply(0.51);
        fill = fill.gamma_multiply(0.52)
    }
    let p = ui.painter();
    p.rect_filled(r, round, fill);
    if !matches!(kind, Paint::Plain | Paint::Pick(false)) {
        p.rect_stroke(r, round, Stroke::new(1_f32, SOFT_EDGE), StrokeKind::Inside);
    }
    if hover {
        p.rect_filled(r, round, Color32::from_white_alpha(20));
    }
    let size = if r.height() < 32. || r.width() < 83. {
        12.
    } else {
        13.
    };
    let offset = if sym.is_empty() {
        0.
    } else if t.is_empty() {
        16.
    } else {
        22.
    };
    let text = if t.is_empty() {
        String::new()
    } else {
        fint(ui, t, r.width() - offset + 3., size)
    };
    let width = p.layout_no_wrap(text.clone(), bold(size), fg).size().x;
    let x = r.center().x - (width + offset) * 0.5;
    if !sym.is_empty() {
        icon(
            p,
            pos2(x + 8., r.center().y),
            sym,
            if t.is_empty() { 18. } else { 15. },
            fg,
        )
    }
    if !text.is_empty() {
        left(ui, pos2(x + offset, r.center().y), &text, size, fg, true)
    }
    if let Some(resp) = resp {
        if t.is_empty() || text != t {
            resp.clone().on_hover_text(id);
        }
        resp.clicked()
    } else {
        false
    }
}
fn row(ui: &Ui, r: Rect, id: &str, sym: &str, title: &str, value: &str) -> bool {
    let response = hit(ui, r, id);
    let p = ui.painter();
    p.hline(r.x_range(), r.top(), Stroke::new(1_f32, SOFT_EDGE));
    if response.hovered() {
        p.rect_filled(r, 8, Color32::from_white_alpha(12));
    }
    icon(p, r.left_center() + vec2(10., 0.), sym, 17., DIM);
    left(ui, r.left_center() + vec2(29., 0.), title, 13., INK, false);
    let w = r.width()
        - ui.painter()
            .layout_no_wrap(title.into(), FontId::proportional(13.), INK)
            .size()
            .x
        - 54.;
    right(
        ui,
        r.right_center() - vec2(19., 0.),
        &fint(ui, value, w, 12.),
        12.,
        GOLD,
        true,
    );
    icon(
        p,
        r.right_center() - vec2(6., 0.),
        "chevron-right",
        14.,
        DIM,
    );
    response.on_hover_text(id).clicked()
}
fn elapsed(ms: u64) -> String {
    let t = ms / 1000;
    format!("{:02}:{:02}:{:02}", t / 3600, t / 60 % 60, t % 60)
}
fn badge_name(name: &str) -> &str {
    if name.starts_with("ZCode") || name.starts_with("Zode") {
        "ZCode"
    } else if name.starts_with("ChatGPT") || name.starts_with("codex-mcp-client") {
        "ChatGPT"
    } else {
        name.split(" #").next().unwrap_or(name)
    }
}
fn current_tab(panel: Option<Panel>) -> Option<Panel> {
    match panel {
        Some(Panel::Album) => Some(Panel::Library),
        Some(Panel::Bench) => Some(Panel::Agents),
        Some(Panel::Storage | Panel::Backups) => Some(Panel::Transfer),
        Some(Panel::Themes) => Some(Panel::Apps),
        Some(Panel::Link | Panel::Scene) => None,
        Some(p) if !p.is_workspace() => None,
        v => v,
    }
}
fn grid(r: Rect) -> (Rect, Rect, Rect) {
    let compact = r.width() < 1080. || r.height() < 720.;
    let pad = if compact { 20. } else { 34. };
    let y = if compact { 68. } else { 83. };
    let line = if compact { 54. } else { 63. };
    let dock = bx(
        r.left(),
        r.bottom() - line - if compact { 13. } else { 19. },
        r.width(),
        line,
    );
    (
        box_at(r, pad, 0., r.width() - pad * 2., y - 6.),
        Rect::from_min_max(
            r.min + vec2(pad, y),
            pos2(
                r.right() - pad,
                dock.top() - if compact { 13. } else { 22. },
            ),
        ),
        dock,
    )
}
fn sides(r: Rect) -> (Rect, Rect) {
    let gap = if r.width() < 1010. { 15. } else { 24. };
    let side = (r.width() * 0.266).clamp(255., 366.);
    let side = bx(r.right() - side, r.top(), side, r.height());
    (
        Rect::from_min_max(r.min, pos2(side.left() - gap, r.bottom())),
        side,
    )
}
impl App {
    pub(crate) fn eclipse_shortcuts(&mut self, ctx: &Context) -> bool {
        if self.eclipse.recovery.open || self.eclipse.stream.open
            || self.eclipse.pairing.open
            || self.eclipse.sheet.is_some()
            || Popup::is_any_open(ctx)
            || ctx.wants_keyboard_input()
        {
            return true;
        }
        if self.panel.is_some_and(|p| !p.is_workspace()) {
            return true;
        }
        for (i, key) in [
            Key::Num1,
            Key::Num2,
            Key::Num3,
            Key::Num4,
            Key::Num5,
            Key::Num6,
            Key::Num7,
        ]
        .iter()
        .enumerate()
        {
            if ctx.input_mut(|v| v.consume_key(Modifiers::NONE, *key)) {
                self.eclipse_to(TABS[i].0);
                return true;
            }
        }
        if matches!(self.panel, Some(Panel::CaptureStudio | Panel::Live)) {
            if ctx.input_mut(|v| v.consume_key(Modifiers::NONE, Key::F)) {
                if self.eclipse.focus && self.panel == Some(Panel::Live) {
                    self.eclipse.control.window_reset(ctx);
                }
                self.eclipse.focus = !self.eclipse.focus;
                return true;
            }
            if self.eclipse.control.active()
                && ctx.input_mut(|v| v.consume_key(Modifiers::NONE, Key::Escape))
            {
                self.eclipse.control.stop();
                return true;
            }
            if self.eclipse.focus && ctx.input_mut(|v| v.consume_key(Modifiers::NONE, Key::Escape))
            {
                self.eclipse.focus = false;
                self.eclipse.control.window_reset(ctx);
                return true;
            }
        }
        if self.eclipse.control.active() {
            if ctx.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Escape)) {
                self.eclipse.control.stop();
            }
            return true;
        }
        if self.panel.is_none()
            && ctx.input(|i| {
                [
                    Key::ArrowLeft,
                    Key::ArrowRight,
                    Key::ArrowDown,
                    Key::ArrowUp,
                    Key::R,
                ]
                .iter()
                .any(|k| i.key_pressed(*k))
            })
        {
            self.eclipse.goal = None;
            self.eclipse.view = ctx.input(|i| i.key_pressed(Key::R)).then_some(1);
        }
        false
    }
    pub(crate) fn poll_eclipse(&mut self, ctx: &Context) {
        let minimized = ctx.input(|i| i.viewport().minimized == Some(true));
        let mode = if minimized {
            0
        } else {
            match self.panel {
                None if self.eclipse.preview && self.prefs.model == Generation::Two => 1,
                Some(Panel::CaptureStudio | Panel::Live) => 2,
                Some(Panel::Bench) => 3,
                _ => 0,
            }
        };
        self.bench.eclipse_poll(ctx, mode);
        if mode != 1 {
            self.studio.clear_eclipse_live();
            self.eclipse.presented = None;
        }
        let s = self.bench.eclipse_status();
        let last = s["studio"]["last"]["file"].as_str().unwrap_or_default();
        if last != self.eclipse.last_file {
            self.eclipse.last_file = last.to_owned();
            self.eclipse.media.refresh();
        }
        let notice = self.bench.eclipse_notice();
        if notice != self.eclipse.last_notice {
            self.eclipse.last_notice = notice.to_string();
            if !notice.is_empty() {
                self.eclipse.say(notice);
                self.eclipse.media.refresh();
            }
        }
        let err = self.bench.eclipse_issue();
        if err != self.eclipse.last_issue {
            self.eclipse.last_issue = err.to_string();
            if !err.is_empty() {
                self.eclipse.say(err);
            }
        }
    }
    fn eclipse_to(&mut self, p: Option<Panel>) {
        self.eclipse.control.leave(&self.ui_ctx);
        if self.panel == p {
            return;
        }
        if self.bench.transferring() || self.browser.busy || self.snapshot.exchange_busy() {
            self.eclipse
                .say("Finish the file operation before switching tools.");
            return;
        }
        if self.browser.waiting.is_some() || self.browser.verification.is_some() {
            self.eclipse
                .say("Finish or cancel the current review first.");
            return;
        }
        self.eclipse.sheet = None;
        self.eclipse.advanced_files = false;
        self.eclipse.focus = false;
        self.full = false;
        if let Some(panel) = p {
            self.open(panel)
        } else {
            self.leave_panel()
        }
        self.ui_ctx.request_repaint();
    }
    pub(crate) fn eclipse_ui(&mut self, ui: &mut Ui, dt: f32) {
        let win = ui.max_rect();
        let (header, body, dock) = grid(win);
        let page = self.panel;
        let simple = page.is_none_or(|p| !p.is_workspace());
        // Background fills the window, including the native titlebar. Never
        // position any controls over the traffic lights.
        self.eclipse.backdrop(
            ui,
            win,
            self.prefs.eclipse_light,
            simple,
            self.prefs.reduced_motion,
        );
        let status = self.bench.eclipse_status().clone();
        if !matches!(page, None | Some(Panel::Live))
            || !ui.input(|i| i.focused)
            || self.eclipse.sheet.is_some()
            || self.eclipse.stream.open
            || self.eclipse.pairing.open
            || Popup::is_any_open(ui.ctx())
            || (status["fresh"] != true && !self.eclipse.control.practice)
            || self.tour.is_some()
        {
            self.eclipse.control.stop();
        }
        if page != Some(Panel::Live) {
            self.eclipse.control.window_reset(ui.ctx());
        }
        let focus = self.eclipse.focus && matches!(page, Some(Panel::CaptureStudio | Panel::Live));
        let solo = self.full && simple;
        let body = if focus || solo {
            Rect::from_min_max(body.min, win.max - vec2(17., 16.))
        } else {
            body
        };
        if let Some(p) = page.filter(|p| p.is_workspace()) {
            match p {
                Panel::Live => self.live_screen(ui, body, &status),
                Panel::CaptureStudio => self.capture_screen(ui, body, &status),
                Panel::Library => {
                    if self.eclipse.media.show(ui, body) {
                        self.eclipse_to(Some(Panel::CaptureStudio))
                    }
                }
                Panel::Agents => self.agents_screen(ui, body, &status),
                Panel::Transfer
                    if !self.eclipse.advanced_files
                        && !self.browser.busy
                        && self.browser.waiting.is_none()
                        && self.browser.verification.is_none()
                        && self.browser.retry.is_none()
                        && self.bench.homebrew_token().is_some() =>
                {
                    let area = Rect::from_min_max(body.min + vec2(0., 48.), body.max);
                    if self.bench.eclipse_files(ui, area) {
                        left(
                            ui,
                            body.min + vec2(3., 18.),
                            "File transfer",
                            23.,
                            INK,
                            true,
                        );
                        left(
                            ui,
                            body.min + vec2(168., 19.),
                            if status["wifi_full"]==true{"Paired Wi-Fi"}else{"Shared USB-C"},
                            13.,
                            JADE,
                            false,
                        );
                        let shift=if cfg!(any(windows,target_os="macos")){if self.browser.mount.is_some(){492.}else{448.}}else{273.};
                        if button(ui,bx(body.right()-shift,body.top(),119.,34.),"recovery","archive-restore","Recovery",Paint::Soft,!self.bench.transferring())
                            && let Some(token)=self.bench.homebrew_token(){self.eclipse.recovery.begin(ui.ctx(),token);}
                        #[cfg(any(windows,target_os="macos"))]
                        {
                            let ready=!self.browser.mounting && !self.bench.transferring() && !self.browser.busy;
                            let x=body.right()-140.;
                            if let Some(volume)=&self.browser.mount{
                                if button(ui,bx(x-220.,body.top(),122.,34.),"finder-open","folder-open",crate::mount::MANAGER,Paint::Soft,ready)
                                    && let Err(e)=volume.show(){self.eclipse.say(&e.to_string());}
                                if button(ui,bx(x-91.,body.top(),91.,34.),"finder-eject","arrow-up-from-line","Eject",Paint::Soft,ready){self.eject_mount();}
                            }else if button(ui,bx(x-175.,body.top(),175.,34.),"finder-mount","folder-open",
                                if self.browser.mounting{"Working…"}else if cfg!(windows){"Mount in Explorer"}else{"Mount in Finder"},Paint::Soft,ready){
                                self.mount_paired();
                            }
                        }
                        if button(
                            ui,
                            bx(body.right() - 129., body.top(), 129., 34.),
                            "files-advanced",
                            "sliders-horizontal",
                            "Advanced",
                            Paint::Soft,
                            !self.bench.transferring(),
                        ) {
                            self.eclipse.advanced_files = true;
                        }
                    } else {
                        glass(ui, body, 21);
                        self.workspace_content(ui, body.shrink2(vec2(21., 17.)), p);
                    }
                }
                _ => {
                    glass(ui, body, 21);
                    self.workspace_content(ui, body.shrink2(vec2(21., 17.)), p);
                }
            }
        } else {
            self.console_screen(ui, body, dt, &status, solo);
        }
        self.eclipse_header(ui, header, &status);
        if !focus && !solo {
            self.eclipse_dock(ui, dock, page)
        }
        if let Some((msg, at)) = &self.eclipse.toast {
            if at.elapsed() < Duration::from_secs(5) {
                let text = fint(ui, msg, body.width() - 40., 14.);
                let gal = ui.painter().layout_no_wrap(text, bold(14.), INK);
                let toast = Rect::from_center_size(
                    body.center_bottom() - vec2(0., 22.),
                    gal.size() + vec2(36., 22.),
                );
                let painter = ui
                    .ctx()
                    .layer_painter(LayerId::new(Order::Foreground, Id::new("Orbit result")));
                painter.rect(
                    toast,
                    17,
                    NIGHT,
                    Stroke::new(1_f32, BORDER),
                    StrokeKind::Inside,
                );
                painter.galley(toast.center() - gal.size() / 2., gal, INK);
                ui.ctx()
                    .request_repaint_after(Duration::from_secs(5).saturating_sub(at.elapsed()));
            } else {
                self.eclipse.toast = None;
            }
        }
        if self.eclipse.recovery.open{
            let rev=status["revision"].as_u64().unwrap_or_default();
            self.eclipse.recovery.show(ui.ctx(),self.bench.homebrew_token(),matches!(rev,6|0x108));
        }
        if self.eclipse.stream.open {
            self.eclipse.control.stop();
            self.stream_settings(ui.ctx(), &status);
        }
        if self.eclipse.pairing.open && self.panel == Some(Panel::Live) {
            self.eclipse.control.stop();
            let live = status["fresh"] == true;
            let busy = self.browser.busy
                || self.snapshot.exchange_busy()
                || self.bench.transferring()
                || self.orbit_scan_busy();
            if self.eclipse.pairing.show(ui.ctx(), live, busy,&status) {
                self.eclipse_to(Some(Panel::Live));
            }
        }
        if let Some(sheet) = self.eclipse.sheet {
            self.eclipse_sheet(ui.ctx(), sheet, &status);
        }
    }
    fn eclipse_dock(&mut self, ui: &Ui, dock: Rect, page: Option<Panel>) {
        let compact = dock.width() < 1120.;
        let widths = if compact {
            [107., 146., 99., 140., 79., 94., 132.]
        } else {
            [128., 170., 116., 155., 96., 112., 148.]
        };
        let sep = if compact { 3. } else { 6. };
        let w = widths.iter().sum::<f32>() + sep * 6. + 14.;
        let r = Rect::from_center_size(dock.center(), vec2(w, dock.height()));
        glass(ui, r, 33);
        let mut x = r.left() + 7.;
        let updates = self.update_count();
        for (i, (dest, sym, label)) in TABS.into_iter().enumerate() {
            let rc = bx(x, r.top() + 7., widths[i], r.height() - 14.);
            x += widths[i] + sep;
            let selected = dest == current_tab(page);
            let response = hit(ui, rc, label);
            response.widget_info(|| {
                WidgetInfo::selected(WidgetType::SelectableLabel, true, selected, label)
            });
            let p = ui.painter();
            if selected || response.hovered() {
                p.rect_filled(
                    rc,
                    25,
                    if selected {
                        HONEY
                    } else {
                        Color32::from_white_alpha(25)
                    },
                );
            }
            let color = if selected {
                Color32::from_rgb(39, 24, 11)
            } else {
                DIM
            };
            let size = if compact { 12.5 } else { 14. };
            let extra = if dest == Some(Panel::Apps) && updates > 0 {
                23.
            } else {
                0.
            };
            let textw = p.layout_no_wrap(label.into(), bold(size), color).size().x;
            let pos = rc.center() - vec2((textw + extra + 26.) * 0.5, 0.);
            icon(
                p,
                pos + vec2(9., 0.),
                sym,
                if compact { 17. } else { 19. },
                color,
            );
            left(ui, pos + vec2(26., 0.), label, size, color, true);
            if extra > 0. {
                let c = pos + vec2(textw + 41., 0.);
                p.circle_filled(c, 9., if selected { NIGHT } else { HONEY });
                txt(
                    p,
                    c,
                    Align2::CENTER_CENTER,
                    updates.min(99),
                    10.,
                    if selected { HONEY } else { NIGHT },
                    true,
                );
            }
            if response.clicked() {
                self.eclipse_to(dest)
            }
        }
    }
}

mod agents;
impl App {
    fn eclipse_header(&mut self, ui: &Ui, r: Rect, s: &Value) {
        let center = r.center().y;
        // Keep the brand and connection control aligned on both platforms.
        let x = r.left().max(93.);
        let p = ui.painter();
        let drag = ui.interact(
            bx(
                r.left().max(82.),
                r.top(),
                (r.width() - 535.).max(120.),
                r.height(),
            ),
            ui.id().with("Orbit title strip"),
            Sense::drag(),
        );
        if drag.drag_started() {
            ui.ctx().send_viewport_cmd(ViewportCommand::StartDrag);
        }
        Image::new(&self.logo).corner_radius(10).paint_at(
            ui,
            Rect::from_center_size(pos2(x + 18., center), Vec2::splat(37.)),
        );
        left(ui, pos2(x + 46., center), "Orbit", 22., INK, true);
        let led = if s["connected"] == true && s["fresh"] == true {
            JADE
        } else if s["connected"] == true {
            GOLD
        } else {
            DIM
        };
        let title = if s["wifi_host"].is_string() {
            if s["fresh"] == true {
                "Wi-Fi Live"
            } else {
                "Wi-Fi waiting"
            }
        } else if s["connected"] == true {
            if s["fresh"] == true {
                "Dockless USB-C"
            } else {
                "Waiting for video"
            }
        } else if self.live.is_some() {
            "Orbit Link"
        } else if self.browser.drives.is_empty() {
            "Connect"
        } else {
            "Storage online"
        };
        let source = bx(x + 118., center - 17., 157., 34.);
        let conn = hit(ui, source, "Connection details");
        if conn.hovered() {
            p.rect_filled(source, 17, Color32::from_white_alpha(18));
        }
        p.circle_filled(source.left_center() + vec2(11., 0.), 4., led);
        left(
            ui,
            source.left_center() + vec2(23., 0.),
            title,
            13.,
            INK,
            false,
        );
        icon(
            p,
            source.right_center() - vec2(12., 0.),
            "chevron-down",
            14.,
            DIM,
        );
        if conn.clicked() {
            self.eclipse_to(Some(if s["wifi_host"].is_string() {
                Panel::Live
            } else {
                Panel::Link
            }))
        }
        let dash = &s["dashboard"];
        let owner = dash["owner"].as_str();
        let agent_x = r.right() - if r.width() < 1080. { 313. } else { 362. };
        let ar = bx(agent_x, center - 18., r.right() - agent_x - 187., 36.);
        let button_agent = hit(ui, ar, "Agent control");
        glass(ui, ar, 18);
        if button_agent.hovered() {
            p.rect_filled(ar, 18, Color32::from_white_alpha(18));
        }
        if let Some(name) = owner {
            self.eclipse.avatar(ui, box_at(ar, 6., 5., 26., 26.), name)
        } else {
            icon(p, ar.left_center() + vec2(19., 0.), "users", 17., DIM)
        }
        let label = if let Some(name) = owner {
            if ar.width() >= 162. {
                format!("{} · Owner", badge_name(name))
            } else {
                badge_name(name).to_owned()
            }
        } else {
            "Agents".into()
        };
        left(
            ui,
            ar.left_center() + vec2(39., 0.),
            &fint(ui, &label, ar.width() - 45., 12.),
            12.,
            INK,
            true,
        );
        icon(
            p,
            ar.right_center() - vec2(13., 0.),
            "chevron-down",
            13.,
            DIM,
        );
        if button_agent
            .on_hover_text(owner.unwrap_or("No controller owner"))
            .clicked()
        {
            self.eclipse_to(Some(Panel::Agents))
        }
        if button(
            ui,
            bx(r.right() - 175., center - 17., 123., 34.),
            "Stop agents",
            "square",
            "Stop agents",
            Paint::Danger,
            s["connected"] == true,
        ) {
            self.eclipse.sheet = Some(Sheet::Stop)
        }
        if button(
            ui,
            bx(r.right() - 37., center - 18., 36., 36.),
            "Workspace settings",
            "settings-2",
            "",
            Paint::Soft,
            true,
        ) {
            self.eclipse.sheet = Some(Sheet::Tools)
        }
        let rec = &s["studio"];
        let mid = (source.right() + agent_x) * 0.5;
        if rec["recording"] == true || rec["finishing"] == true {
            let state = if rec["finishing"] == true {
                "Saving"
            } else if rec["paused"] == true {
                "Paused"
            } else {
                "REC"
            };
            let time = elapsed(rec["elapsed_ms"].as_u64().unwrap_or(0));
            let title = if agent_x - source.right() < 160. {
                format!("{state} {}", &time[3..])
            } else {
                format!("{state}  {time}")
            };
            let w = (agent_x - source.right() - 6.).clamp(75., 157.);
            if button(
                ui,
                bx(mid - w / 2., center - 16., w, 32.),
                "View recording",
                "",
                &title,
                Paint::Danger,
                true,
            ) {
                self.eclipse_to(Some(Panel::CaptureStudio))
            }
        } else if s["transfer"].is_object() {
            let t = &s["transfer"];
            let actor = t["actor"].as_str().unwrap_or("Orbit");
            let display = if let Some(n) = t["bytes"][1].as_f64().filter(|n| *n > 0.) {
                format!(
                    "{} · {:.0}%",
                    badge_name(actor),
                    100. * t["bytes"][0].as_f64().unwrap_or(0.) / n
                )
            } else {
                format!("{} · USB", badge_name(actor))
            };
            txt(
                p,
                pos2(mid, center),
                Align2::CENTER_CENTER,
                fint(ui, &display, (agent_x - source.right() - 10.).max(50.), 12.),
                12.,
                GOLD,
                true,
            );
        }
    }
    fn console_screen(&mut self, ui: &mut Ui, r: Rect, dt: f32, s: &Value, solo: bool) {
        let (left_pane, side) = sides(r);
        let compact = r.height() < 580. || r.width() < 1000.;
        let strip_h = (r.height() * 0.257).clamp(125., 195.);
        let strip = bx(
            left_pane.left(),
            left_pane.bottom() - strip_h,
            left_pane.width(),
            strip_h,
        );
        let region = if solo {
            r
        } else {
            Rect::from_min_max(left_pane.min, strip.right_top() - vec2(0., 15.))
        };
        let model = self.prefs.model;
        let combo = model == Generation::Two && s["connected"] == true;
        let live = combo && self.eclipse.preview && s["fresh"] == true;
        let surface = if solo {
            region.shrink2(vec2(1., 18.))
        } else {
            Rect::from_min_max(
                region.min + vec2(0., if compact { 39. } else { 38. }),
                region.max - vec2(0., if compact { 23. } else { 17. }),
            )
        };
        let pad = surface.shrink2(vec2(10., 23.));
        let touch = ui
            .interact(pad, ui.id().with("Eclipse model"), Sense::click_and_drag())
            .on_hover_cursor(CursorIcon::Grab);
        touch.widget_info(|| {
            WidgetInfo::labeled(
                WidgetType::Button,
                true,
                "Rotate console. Drag or use arrow keys. Double-click for Capture Studio.",
            )
        });
        if self.panel.is_none() && self.eclipse.sheet.is_none() {
            if touch.dragged()
                && !self.eclipse.control.occupied()
                && !ui.input(|i| i.pointer.primary_released())
            {
                let d = touch.drag_delta();
                self.angle += d.x * 0.009;
                self.tilt = (self.tilt + d.y * 0.008).clamp(-1.33, 1.33);
                self.eclipse.goal = None;
                self.eclipse.view = None;
                ui.ctx().set_cursor_icon(CursorIcon::Grabbing);
            }
            if touch.hovered() && !self.eclipse.control.active() {
                let dz = ui.input(|i| i.smooth_scroll_delta.y * 0.0015 + i.zoom_delta().ln());
                self.zoom = (self.zoom * dz.exp()).clamp(0.65, 1.45);
            }
            if touch.double_clicked() && !self.eclipse.control.active() {
                self.eclipse_to(Some(Panel::CaptureStudio));
            }
        }
        let rate = if self.prefs.reduced_motion {
            1.
        } else {
            1. - (-12. * dt.clamp(0.004, 0.07)).exp()
        };
        if let Some((angle, tilt)) = self.eclipse.goal {
            self.angle += (angle - self.angle) * rate;
            self.tilt += (tilt - self.tilt) * rate;
            if (angle - self.angle).abs() + (tilt - self.tilt).abs() < 0.001 {
                self.angle = angle;
                self.tilt = tilt;
                self.eclipse.goal = None;
            } else {
                ui.ctx().request_repaint();
            }
        }
        let gap = if self.apart { 26. } else { 0. };
        self.gap += (gap - self.gap) * rate;
        if (gap - self.gap).abs() < 0.03 {
            self.gap = gap
        } else {
            ui.ctx().request_repaint()
        }
        let view = View {
            model,
            yaw: self.angle,
            tilt: self.tilt,
            zoom: self.zoom,
            gap: self.gap,
            colors: self.active_colors(),
            buttons: self.active_live().and_then(|v| {
                if model == Generation::Two {
                    v.colors
                } else {
                    v.keys
                }
            }),
            lighting: match self.prefs.eclipse_light {
                1 => 1,
                2 => 2,
                _ => 3,
            },
            display: live || self.prefs.display,
            lid: self.prefs.lid,
            expanded: true,
            inset: 0.,
            native: false,
            panes: [[0.; 4]; 6],
        };
        let feed = if live {
            self.bench.eclipse_frame()
        } else {
            None
        };
        let id = self
            .studio
            .draw_eclipse(surface.size(), ui.ctx().pixels_per_point(), &view, feed);
        let serial = feed.map(|v| v.0);
        // Opt-in diagnostics count only newly mapped frames. No image,
        // account, session or controller data goes to the diagnostic log.
        if let Some((since, frames, start)) = &mut self.eclipse.preview_stats
            && start.elapsed() < Duration::from_secs(600)
            && serial.is_some()
            && serial != self.eclipse.presented
            && self.studio.eclipse_live()
        {
            *frames += 1;
            if since.elapsed() >= Duration::from_secs(3) {
                eprintln!(
                    "Orbit {} Console · {} fresh 3D display frames in {:.2}s",
                    env!("CARGO_PKG_VERSION"),
                    *frames,
                    since.elapsed().as_secs_f32()
                );
                *frames = 0;
                *since = Instant::now();
            }
        }
        self.eclipse.presented = serial;
        let p = ui.painter();
        for i in 0..15 {
            p.add(Shape::ellipse_filled(
                surface.center_bottom() - vec2(0., surface.height() * 0.105),
                vec2(
                    surface.width() * (0.41 - i as f32 * 0.019),
                    surface.height() * (0.063 - i as f32 * 0.003),
                ),
                Color32::from_black_alpha(8),
            ));
        }
        p.image(id, surface, uv(), Color32::WHITE);
        if self.eclipse.control.active() {
            if live && self.studio.eclipse_live() && self.panel.is_none() {
                self.eclipse
                    .control
                    .update(ui, s, live::Layout::model(surface, &view));
            } else {
                self.eclipse.control.stop();
            }
        }
        let title = if self.prefs.names[model.index()].is_empty() {
            if model == Generation::Two {
                "Switch 2"
            } else {
                "Switch"
            }
        } else {
            &self.prefs.names[model.index()]
        };
        let size = if compact { 31. } else { 42. };
        let name = fint(
            ui,
            title,
            region.width()
                - if combo && self.eclipse.preview {
                    326.
                } else {
                    226.
                },
            size,
        );
        let titlebox = txt(
            p,
            region.min + vec2(3., 1.),
            Align2::LEFT_TOP,
            name,
            size,
            INK,
            true,
        );
        if hit(ui, titlebox, "Choose console model").clicked() {
            self.eclipse_to(Some(Panel::Model))
        }
        let sub = if !self.eclipse.control.issue.is_empty() {
            fint(ui, &self.eclipse.control.issue, region.width() - 10., 12.)
        } else if self.eclipse.control.active() {
            if self.eclipse.control.native {
                "LIVE TOUCH   ·   Tap icons directly   /   Esc stops".into()
            } else {
                "D-PAD   ·   Tap A   /   Swipe to move   /   Esc stops".into()
            }
        } else if s["wifi_duplex"] == true && self.studio.eclipse_live() {
            "WI-FI LIVE    ·    Touch and controller available".into()
        } else if s["wifi_host"].is_string() && self.studio.eclipse_live() {
            format!(
                "WI-FI LIVE    ·    {}p    ·    Video only",
                s["studio"]["size"][1].as_u64().unwrap_or_default()
            )
        } else if self.studio.eclipse_live() {
            format!(
                "LIVE    ·    {}p    ·    {:.0} fps input",
                s["studio"]["size"][1].as_u64().unwrap_or_default(),
                s["studio"]["fps"].as_f64().unwrap_or_default()
            )
        } else if combo && self.eclipse.preview {
            "Waiting for fresh video…".into()
        } else if let Some(battery) = self.active_live().and_then(|l| l.battery) {
            format!("Orbit Link    ·    {battery}% battery")
        } else if s["wifi_host"].is_string() && combo{
            if s["wifi_full"]==true{"OrbitDrive    ·    Wi-Fi    ·    Full card".into()}else{"OrbitDrive    ·    Wi-Fi".into()}
        } else if combo {
            if s["legacy"] == true {
                "Orbit Combo 1    ·    USB-C".into()
            } else {
                "Orbit Combo 2    ·    USB-C".into()
            }
        } else {
            self.connection_label().0
        };
        left(
            ui,
            titlebox.left_bottom() + vec2(1., 14.),
            &sub,
            12.5,
            if self.studio.eclipse_live() {
                JADE
            } else {
                DIM
            },
            true,
        );
        if combo
            && self.eclipse.preview
            && (!s["wifi_host"].is_string() || s["wifi_duplex"] == true)
        {
            let ctl = bx(region.right() - 316., region.top() + 5., 106., 35.);
            if self
                .eclipse
                .control
                .toggle(ui, ctl, s, live && self.studio.eclipse_live())
            {
                self.pose(1);
            }
        }
        let toggle = bx(region.right() - 204., region.top() + 4., 201., 38.);
        glass(ui, toggle, 19);
        let selected = combo && self.eclipse.preview;
        for (i, (sym, text)) in [("orbit", "Gallery"), ("play", "Preview")]
            .iter()
            .enumerate()
        {
            let active = (i == 1) == selected;
            if button(
                ui,
                box_at(toggle, 4. + 96.5 * i as f32, 4., 96., 30.),
                text,
                sym,
                text,
                Paint::Pick(active),
                true,
            ) {
                if i == 1 && model != Generation::Two {
                    self.eclipse
                        .say("Choose Switch 2 to preview the Dockless stream.");
                } else {
                    self.eclipse.preview = i == 1;
                    if i == 0 {
                        self.eclipse.control.stop();
                    }
                    if self.eclipse.preview {
                        self.prefs.display = true;
                        self.pose(1);
                        if !combo {
                            self.eclipse
                                .say("Connect via USB-C or Wi-Fi in Live Control.");
                        }
                    } else {
                        self.studio.clear_eclipse_live();
                        self.eclipse.presented = None;
                    }
                }
            }
        }
        let controls = bx(
            region.left() + 2.,
            region.bottom() - 39.,
            if compact { 345. } else { 387. },
            38.,
        );
        glass(ui, controls, 19);
        let cell = (controls.width() - 8.) / 4.;
        for (i, title) in ["Perspective", "Front", "Rear", "Detached"]
            .iter()
            .enumerate()
        {
            if button(
                ui,
                box_at(controls, 4. + cell * i as f32, 4., cell, 30.),
                title,
                "",
                title,
                Paint::Pick(self.eclipse.view == Some(i)),
                true,
            ) {
                self.pose(i);
            }
        }
        for (i, (n, col)) in [
            ("Twilight", Color32::from_rgb(176, 133, 252)),
            ("Lagoon", Color32::from_rgb(46, 198, 202)),
            ("Sunset", Color32::from_rgb(255, 143, 92)),
        ]
        .into_iter()
        .enumerate()
        {
            let c = region.right_bottom() - vec2(92. - i as f32 * 37., 20.);
            let btn = hit(ui, Rect::from_center_size(c, Vec2::splat(31.)), n).on_hover_text(n);
            p.circle_filled(c, 10., col);
            if self.prefs.eclipse_light as usize == i || btn.hovered() {
                p.circle_stroke(c, 14., Stroke::new(1.5_f32, INK));
            }
            if btn.clicked() {
                self.prefs.eclipse_light = i as u8;
                ui.ctx().request_repaint()
            }
        }
        if solo {
            if button(
                ui,
                bx(region.center().x - 20., region.bottom() - 39., 40., 36.),
                "Exit focus",
                "minimize",
                "",
                Paint::Soft,
                true,
            ) {
                self.full = false;
            }
            return;
        }
        if self.eclipse.media.strip(ui, strip) {
            self.eclipse_to(Some(Panel::Library));
        }
        self.side_cards(ui, side, s)
    }
    fn pose(&mut self, n: usize) {
        use std::f32::consts::{PI, TAU};
        let (angle, tilt) = [(-0.41, -0.045), (0., 0.145), (PI, -0.075), (0., 0.115)][n];
        let near = angle + ((self.angle - angle) / TAU).round() * TAU;
        self.eclipse.goal = Some((near, tilt));
        self.eclipse.view = Some(n);
        self.apart = n == 3;
        self.zoom = 1.;
        self.ui_ctx.request_repaint()
    }
    fn side_cards(&mut self, ui: &mut Ui, r: Rect, s: &Value) {
        let gap = if r.height() < 570. { 12. } else { 16. };
        let h = (r.height() * 0.43).min(292.);
        let a = box_at(r, 0., 0., r.width(), h);
        let people_h = (r.height() * 0.135).clamp(68., 88.);
        let people = bx(r.left(), r.bottom() - people_h, r.width(), people_h);
        let storage = Rect::from_min_max(
            a.left_bottom() + vec2(0., gap),
            people.right_top() - vec2(0., gap),
        );
        glass(ui, a, 21);
        glass(ui, storage, 21);
        glass(ui, people, 21);
        self.quick_capture(ui, a, s);
        let p = ui.painter();
        let content = storage.shrink2(vec2(18., 11.));
        let hd = content.left_top() + vec2(1., 15.);
        icon(p, hd + vec2(8., 0.), "memory-stick", 18., GOLD);
        left(ui, hd + vec2(26., 0.), "microSD", 15., INK, true);
        let d = self
            .browser
            .drives
            .get(self.browser.active)
            .filter(|d| d.capacity != 0);
        let stat = if let Some(d) = d {
            format!("{} free", crate::library::units(d.free))
        } else if s["wifi_files"]==true{
            "Wi-Fi".into()
        } else if s["combo"] == true {
            "USB-C".into()
        } else {
            "No card".into()
        };
        right(
            ui,
            content.right_top() + vec2(0., 15.),
            &stat,
            12.,
            DIM,
            false,
        );
        let bar = box_at(content, 0., 36., content.width(), 5.);
        if let Some(d) = d {
            p.rect_filled(bar, 3, SOFT_EDGE);
            p.rect_filled(
                bar.with_max_x(
                    bar.left()
                        + bar.width() * (1. - d.free.min(d.capacity) as f32 / d.capacity as f32),
                ),
                3,
                GOLD,
            );
        } else {
            p.hline(bar.x_range(), bar.center().y, Stroke::new(1_f32, SOFT_EDGE));
        }
        let step = (content.height() - 50.) / 3.;
        let count = self.update_count();
        let apps = if count > 0 && self.live().is_some() {
            format!("{count} ready")
        } else if self.installed().is_empty() {
            "Check".into()
        } else {
            format!("{} apps", self.installed().len())
        };
        let rows = [
            (Panel::Transfer, "folder", "File transfer", "Browse"),
            (Panel::Apps, "layout-grid", "Homebrew", apps.as_str()),
            (Panel::Backups, "shield-check", "Backups", "Open"),
        ];
        for (idx, (tab, ic, title, value)) in rows.into_iter().enumerate() {
            if row(
                ui,
                box_at(content, 0., 50. + idx as f32 * step, content.width(), step),
                &format!("Open {title}"),
                ic,
                title,
                value,
            ) {
                self.eclipse_to(Some(tab));
            }
        }
        let agents = s["dashboard"]["agents"]
            .as_array()
            .map(|x| x.as_slice())
            .unwrap_or_default();
        let text = match agents.len() {
            0 => "Agent control".to_string(),
            1 => "1 agent connected".to_string(),
            n => format!("{n} agents connected"),
        };
        let link = hit(ui, people, "View agent sessions");
        if link.hovered() {
            p.rect_filled(people, 21, Color32::from_white_alpha(12));
        }
        let cy = people.center().y;
        if agents.is_empty() {
            icon(p, pos2(people.left() + 33., cy), "users", 22., GOLD)
        } else {
            for (i, a) in agents.iter().take(2).enumerate() {
                self.eclipse.avatar(
                    ui,
                    bx(people.left() + 15. + i as f32 * 22., cy - 15., 30., 30.),
                    a["name"].as_str().unwrap_or("Agent"),
                );
            }
        }
        let x = people.left() + if agents.len() < 2 { 59. } else { 77. };
        left(ui, pos2(x, cy - 10.), &text, 13., INK, true);
        let line = s["dashboard"]["owner"]
            .as_str()
            .map_or("No controller owner".into(), |v| {
                format!("{} owns control", badge_name(v))
            });
        left(
            ui,
            pos2(x, cy + 10.),
            &fint(ui, &line, people.right() - x - 19., 12.),
            12.,
            DIM,
            false,
        );
        icon(p, pos2(people.right() - 17., cy), "chevron-right", 16., DIM);
        if link.clicked() {
            self.eclipse_to(Some(Panel::Agents))
        }
    }
}

#[cfg(test)]
mod acceptance;
