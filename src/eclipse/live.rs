// Local desktop controller. Screen gestures are navigation commands, not digitizer injection.
use super::*;
use crate::render::View;
use std::{
    collections::BTreeMap,
    sync::mpsc::{self, Receiver, SyncSender},
};

#[repr(C)]
#[derive(Default, Copy, Clone)]
struct Point {
    id: u64,
    x: f64,
    y: f64,
    phase: i32,
}
#[cfg(target_os = "macos")]
unsafe extern "C" {
    fn orbit_contacts(dst: *mut Point, enabled: bool) -> i32;
}
fn contacts(enabled: bool) -> Vec<Point> {
    #[cfg(target_os = "macos")]
    if !cfg!(test) {
        let mut points = [Point::default(); 128];
        let n = unsafe { orbit_contacts(points.as_mut_ptr(), enabled) };
        return points[..n as usize].to_vec();
    }
    let _ = enabled;
    vec![]
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Target {
    Screen,
    Key(&'static str),
    Stick(bool),
}
#[derive(Clone, Copy)]
struct Contact {
    start: Pos2,
    at: Pos2,
    target: Target,
    since: Instant,
    dragged: bool,
}
pub(super) struct Layout {
    bounds: Rect,
    screen: [Pos2; 4],
    keys: Vec<(Pos2, f32, Target)>,
    overlay: bool,
}
impl Layout {
    fn flat(r: Rect, overlay: bool) -> Self {
        let mut l = Self {
            bounds: r,
            screen: [
                r.left_top(),
                r.right_top(),
                r.right_bottom(),
                r.left_bottom(),
            ],
            keys: vec![],
            overlay,
        };
        if overlay {
            let k = (r.height() / 360.).clamp(0.67, 1.3);
            for right in [false, true] {
                let sign = if right { 1. } else { -1. };
                let x = r.center().x + sign * (r.width() / 2. - 86. * k);
                let y = r.bottom() - 96. * k;
                let names = if right {
                    ["A", "B", "Y", "X"]
                } else {
                    ["RIGHT", "DOWN", "LEFT", "UP"]
                };
                for (i, key) in names.into_iter().enumerate() {
                    let (s, c) = (i as f32 * std::f32::consts::FRAC_PI_2).sin_cos();
                    l.keys.push((
                        pos2(x + c * 46. * k, y + s * 46. * k),
                        22. * k,
                        Target::Key(key),
                    ));
                }
                l.keys.push((
                    pos2(x - sign * 124. * k, y + 12. * k),
                    40. * k,
                    Target::Stick(right),
                ));
                for (i, name) in if right {
                    ["R", "ZR", "PLUS", "HOME"]
                } else {
                    ["L", "ZL", "MINUS", "CAPTURE"]
                }
                .into_iter()
                .enumerate()
                {
                    let x = if right {
                        r.right() - 30. * k
                    } else {
                        r.left() + 30. * k
                    };
                    l.keys.push((
                        pos2(x - sign * i as f32 * 51. * k, r.top() + 31. * k),
                        23. * k,
                        Target::Key(name),
                    ));
                }
            }
        }
        l
    }
    pub(super) fn model(r: Rect, v: &View) -> Self {
        // Same rotation, rail pivot, camera and perspective as studio.wgsl.
        use glam::{Quat, vec3};
        let px = (r.width() * 0.87 / (272. + v.gap * 1.92)).min(r.height() * 0.713 / 116.) * v.zoom;
        let rot = Quat::from_rotation_z(-0.055 * v.yaw.sin())
            * Quat::from_rotation_x(-0.145)
            * Quat::from_rotation_y(v.yaw)
            * Quat::from_rotation_x(v.tilt);
        let project = |x: f32, y: f32, z: f32, side: f32| {
            let pivot = vec3(side * 118., 0., 0.);
            let t = ((v.gap - 5.) / 21.).clamp(0., 1.);
            let p = rot
                * (Quat::from_rotation_y(side * 0.64 * t * t * (3. - 2. * t))
                    * (vec3(x, y, z) - pivot)
                    + pivot
                    + vec3(side * v.gap, 0., 0.));
            r.center() + vec2(p.x, -p.y) * px / (1. - p.z / 875.)
        };
        let mut l = Self::flat(Rect::NOTHING, false);
        l.bounds = r.shrink2(vec2(1., 24.));
        if (rot * glam::Vec3::Z).z > 0.26 {
            l.screen = [(-1., 1.), (1., 1.), (1., -1.), (-1., -1.)]
                .map(|(x, y)| project(x * 87.45, y * 49.2, 7.06, 0.));
        }
        for side in [-1., 1.] {
            let right = side > 0.;
            let mut add = |x: f32, y, z, radius: f32, target| {
                l.keys
                    .push((project(x, y, z, side), (radius * px).max(6.), target))
            };
            if (rot
                * Quat::from_rotation_y(side * 0.64 * (v.gap / 26.).clamp(0., 1.))
                * glam::Vec3::Z)
                .z
                > 0.28
            {
                let x = 117.62 * side;
                add(
                    x,
                    if right { -0.72 } else { 29.35 },
                    14.,
                    8.,
                    Target::Stick(right),
                );
                for (i, key) in if right {
                    ["A", "X", "Y", "B"]
                } else {
                    ["RIGHT", "UP", "LEFT", "DOWN"]
                }
                .into_iter()
                .enumerate()
                {
                    let (s, c) = (i as f32 * std::f32::consts::FRAC_PI_2).sin_cos();
                    add(
                        x + c * 8.42,
                        (if right { 28.65 } else { -0.72 }) + s * 8.42,
                        8.5,
                        4.6,
                        Target::Key(key),
                    );
                }
                add(
                    side * 107.,
                    45.05,
                    8.,
                    4.,
                    Target::Key(if right { "PLUS" } else { "MINUS" }),
                );
                add(
                    side * 110.35,
                    -21.5,
                    7.8,
                    4.,
                    Target::Key(if right { "HOME" } else { "CAPTURE" }),
                );
            }
            if (rot * glam::Vec3::Y).z > 0.58 {
                add(
                    side * 116.,
                    57.,
                    -1.5,
                    4.,
                    Target::Key(if right { "R" } else { "L" }),
                );
                add(
                    side * 116.,
                    56.,
                    -11.,
                    5.,
                    Target::Key(if right { "ZR" } else { "ZL" }),
                );
            }
        }
        l
    }
    // Invert the screen quadrilateral, including perspective distortion.
    fn pixel(&self, p: Pos2) -> Option<[u16; 2]> {
        let [a, b, c, d] = self.screen;
        let x = b - c;
        let y = d - c;
        let z = (a - b) + (c - d);
        let det = x.x * y.y - x.y * y.x;
        if !det.is_finite() || det.abs() < 0.01 {
            return None;
        }
        let g = (z.x * y.y - z.y * y.x) / det;
        let h = (x.x * z.y - x.y * z.x) / det;
        let u = (b - a) + (b - p) * g;
        let v = (d - a) + (d - p) * h;
        let q = p - a;
        let k = u.x * v.y - u.y * v.x;
        if !k.is_finite() || k.abs() < 0.01 {
            return None;
        }
        let sx = (q.x * v.y - q.y * v.x) / k;
        let sy = (u.x * q.y - u.y * q.x) / k;
        if !(-0.0001..=1.0001).contains(&sx) || !(-0.0001..=1.0001).contains(&sy) {
            return None;
        }
        Some([
            ((sx * 1280.) as u16).min(1279),
            ((sy * 720.) as u16).min(719),
        ])
    }
    fn pick(&self, p: Pos2) -> Option<Target> {
        if !self.bounds.contains(p) {
            return None;
        }
        if let Some((_, _, t)) = self
            .keys
            .iter()
            .filter(|(c, r, _)| c.distance(p) <= *r)
            .min_by(|a, b| a.0.distance(p).total_cmp(&b.0.distance(p)))
        {
            return Some(*t);
        }
        (0..4)
            .all(|i| {
                let a = self.screen[i];
                let b = self.screen[(i + 1) % 4];
                a.is_finite() && (b - a).rot90().dot(p - a) <= 0.
            })
            .then_some(Target::Screen)
    }
}
fn direction(d: Vec2) -> &'static str {
    if d.x.abs() > d.y.abs() {
        if d.x > 0. { "RIGHT" } else { "LEFT" }
    } else if d.y > 0. {
        "DOWN"
    } else {
        "UP"
    }
}
struct Link {
    tx: SyncSender<(Instant, Value)>,
    rx: Receiver<Result<u64, String>>,
    token: String,
}
impl Link {
    fn start(status: &Value, ctx: &Context) -> Self {
        let token = status["token"].as_str().unwrap_or_default().to_owned();
        let (tx, commands) = mpsc::sync_channel::<(Instant, Value)>(3);
        let (events, rx) = mpsc::channel();
        let usb = token.clone();
        let ctx = ctx.clone();
        let start = json!({"action":"start","generation":status["dashboard"]["generation"],"take":!status["dashboard"]["owner"].is_null()});
        std::thread::spawn(move || {
            let lease = std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap_or_default()
                .as_nanos() as u64;
            let send = |mut cmd: Value| {
                cmd["lease"] = json!(lease);
                crate::dockless::local_pad(&usb, cmd)
            };
            let run = || -> anyhow::Result<()> {
                send(start)?;
                events.send(Ok(0))?;
                ctx.request_repaint();
                while let Ok((at, cmd)) = commands.recv_timeout(Duration::from_millis(600)) {
                    if at.elapsed() > Duration::from_millis(145) {
                        break;
                    }
                    send(cmd)?;
                    if events.send(Ok(at.elapsed().as_millis() as u64)).is_err() {
                        break;
                    }
                    ctx.request_repaint();
                }
                Ok(())
            };
            let result = run();
            let _ = send(json!({"action":"stop"}));
            if let Err(e) = result {
                let _ = events.send(Err(e.to_string()));
            }
            ctx.request_repaint();
        });
        Self { tx, rx, token }
    }
}
#[derive(Clone, Copy)]
struct Finger {
    source: u64,
    xy: [u16; 2],
    began: Instant,
    lifted: bool,
}
#[derive(Default)]
pub(super) struct Control {
    pub(super) physical: bool,
    pad_connected: bool,
    link: Option<Link>,
    pub(super) native: bool,
    fingers: [Option<Finger>; 2],
    previous_touch: Option<(Instant, Vec<[u16; 3]>)>,
    pub(super) ready: bool,
    held: BTreeMap<u64, Contact>,
    last: Option<(Instant, Value)>,
    direct: Option<Instant>,
    wheel: Option<Instant>,
    flash: Option<(Instant, Pos2)>,
    latency: u64,
    pub(super) issue: String,
    pub(super) practice: bool,
    feedback: String,
    pub(super) overlay: bool,
    pin: bool,
    restore_size: Option<Vec2>,
    fullscreen: bool,
    touch_count: u64,
    nav: bool,
}
impl Control {
    pub(super) fn active(&self) -> bool {
        self.link.is_some() || self.practice
    }
    pub(super) fn occupied(&self) -> bool {
        !self.held.is_empty() || self.fingers.iter().any(Option::is_some)
    }
    pub(super) fn stop(&mut self) {
        self.link = None;
        self.native = false;
        self.fingers = [None; 2];
        self.previous_touch = None;
        self.ready = false;
        self.practice = false;
        self.held.clear();
        self.last = None;
        self.flash = None;
        contacts(false);
    }
    fn restore_window(&mut self, ctx: &Context) {
        if let Some(previous) = self.restore_size.take() {
            ctx.send_viewport_cmd(ViewportCommand::MinInnerSize(vec2(916., 650.)));
            ctx.send_viewport_cmd(ViewportCommand::InnerSize(previous));
        }
    }
    pub(super) fn window_reset(&mut self, ctx: &Context) {
        self.restore_window(ctx);
        if std::mem::take(&mut self.pin) {
            ctx.send_viewport_cmd(ViewportCommand::WindowLevel(WindowLevel::Normal));
        }
        if std::mem::take(&mut self.fullscreen) {
            ctx.send_viewport_cmd(ViewportCommand::Fullscreen(false));
        }
    }
    pub(super) fn leave(&mut self, ctx: &Context) {
        self.stop();
        self.window_reset(ctx);
    }
    pub(super) fn toggle(&mut self, ui: &Ui, r: Rect, status: &Value, valid: bool) -> bool {
        let active = self.active();
        let take = status["dashboard"]["owner"].is_string();
        let label = if self.practice {
            if r.width() < 80. { "Live" } else { "Live view" }
        } else if self.ready {
            "Stop"
        } else if active {
            "Cancel"
        } else if take {
            if r.width() < 80. { "Take" } else { "Take over" }
        } else {
            if status["native_touch"] == true {
                "Touch"
            } else {
                "D-pad"
            }
        };
        if button(
            ui,
            r,
            "live-control-toggle",
            "",
            label,
            if active { Paint::Danger } else { Paint::Gold },
            active || valid && status["local_capable"] == true,
        ) {
            if active {
                self.stop();
            } else {
                self.issue.clear();
                self.touch_count = 0;
                self.native = status["native_touch"] == true;
                if self.native {
                    self.nav = false;
                    self.overlay = false;
                }
                self.link = Some(Link::start(status, ui.ctx()));
                return true;
            }
        }
        false
    }
}
impl Control {
    fn point(&mut self, l: &Layout, id: u64, p: Pos2, phase: i32, taps: &mut Vec<&'static str>) {
        if self.native {
            if phase == 3 {
                self.fingers = [None; 2];
            }
            if phase == 0 && l.pick(p) == Some(Target::Screen) {
                if let (Some(xy), Some(slot)) =
                    (l.pixel(p), self.fingers.iter_mut().find(|v| v.is_none()))
                {
                    *slot = Some(Finger {
                        source: id,
                        xy,
                        began: Instant::now(),
                        lifted: false,
                    });
                    self.flash = Some((Instant::now(), p));
                }
                return;
            }
            if let Some(slot) = self
                .fingers
                .iter_mut()
                .find(|f| f.is_some_and(|v| v.source == id && !v.lifted))
            {
                if let (Some(f), Some(xy)) = (slot.as_mut(), l.pixel(p)) {
                    f.xy = xy;
                    f.lifted = phase == 2;
                    self.flash = Some((Instant::now(), p));
                } else {
                    *slot = None;
                }
                return;
            }
        }
        match phase {
            0 => {
                if let Some(target) = l.pick(p) {
                    self.held.insert(
                        id,
                        Contact {
                            target,
                            start: p,
                            at: p,
                            since: Instant::now(),
                            dragged: false,
                        },
                    );
                    self.flash = Some((Instant::now(), p));
                }
            }
            1 | 2 => {
                if let Some(c) = self.held.get_mut(&id) {
                    c.at = p;
                    c.dragged |= p.distance(c.start) > 13.;
                }
                if phase == 2
                    && let Some(c) = self.held.remove(&id)
                    && l.bounds.contains(p)
                {
                    match c.target {
                        Target::Screen if c.dragged && c.since.elapsed().as_millis() < 240 => {
                            taps.push(direction(p - c.start))
                        }
                        Target::Screen if !c.dragged && c.since.elapsed().as_millis() < 320 => {
                            taps.push("A")
                        }
                        Target::Key(k) if c.since.elapsed().as_millis() < 35 => taps.push(k),
                        _ => {}
                    }
                }
            }
            _ => self.held.clear(),
        }
    }
    fn cancel_pointer(&mut self) {
        self.held.remove(&0);
        for f in &mut self.fingers {
            if f.is_some_and(|f| f.source == 0 && !f.lifted) {
                *f = None;
            }
        }
    }
    fn touch_update(&mut self, now: Instant) -> Option<Value> {
        let mut points = Vec::new();
        for (i, slot) in self.fingers.iter_mut().enumerate() {
            if let Some(f) = slot {
                if f.lifted && now.saturating_duration_since(f.began) >= Duration::from_millis(52) {
                    *slot = None;
                } else {
                    points.push([i as u16, f.xy[0], f.xy[1]]);
                }
            }
        }
        if let Some((at, prev)) = &self.previous_touch {
            let elapsed = now.saturating_duration_since(*at);
            if *prev == points && (points.is_empty() || elapsed < Duration::from_millis(75)) {
                return None;
            }
            if points.len() == prev.len() && elapsed < Duration::from_millis(16) {
                return None;
            }
        } else if points.is_empty() {
            return None;
        }
        self.previous_touch = Some((now, points.clone()));
        Some(json!({"action":"touch","points":points}))
    }
    pub(super) fn update(&mut self, ui: &Ui, s: &Value, l: Layout) {
        let ctx = ui.ctx();
        let now = Instant::now();
        let mut error = None;
        if let Some(link) = &self.link {
            if s["token"] != link.token || !ctx.input(|i| i.focused) || s["fresh"] != true {
                self.stop();
                return;
            }
            loop {
                match link.rx.try_recv() {
                    Ok(Ok(ms)) => {
                        self.ready = true;
                        self.latency = ms;
                    }
                    Ok(Err(msg)) => {
                        error = Some(msg);
                        break;
                    }
                    Err(mpsc::TryRecvError::Empty) => break,
                    Err(_) => {
                        error = Some("Receiver session ended".to_string());
                        break;
                    }
                }
            }
        }
        if let Some(e) = error {
            self.stop();
            self.issue = e;
            return;
        }
        if !self.ready {
            return;
        }
        ctx.request_repaint_after(Duration::from_millis(16));
        let mut keys = vec![];
        let mut axes = [0f32; 4];
        let mut points = contacts(true);
        let scale = ctx.input(|i| i.viewport().native_pixels_per_point.unwrap_or(1.))
            / ctx.pixels_per_point();
        let events = ctx.input(|i| i.events.clone());
        for e in &events {
            if let Event::Touch { id, phase, pos, .. } = e {
                points.push(Point {
                    id: id.0,
                    x: (pos.x / scale) as f64,
                    y: (pos.y / scale) as f64,
                    phase: match phase {
                        TouchPhase::Start => 0,
                        TouchPhase::Move => 1,
                        TouchPhase::End => 2,
                        TouchPhase::Cancel => 3,
                    },
                });
            }
        }
        for t in points {
            let p = pos2(t.x as f32 * scale, t.y as f32 * scale);
            if t.phase == 0 {
                self.held.remove(&0);
                for f in &mut self.fingers {
                    if f.is_some_and(|f| f.source == 0) {
                        *f = None;
                    }
                }
                if l.pick(p).is_some() {
                    self.touch_count += 1;
                }
            }
            self.direct = Some(now);
            if t.phase == 1 && !l.bounds.contains(p) && !self.native {
                self.held.remove(&t.id.wrapping_add(1));
            } else {
                self.point(&l, t.id.wrapping_add(1), p, t.phase, &mut keys);
            }
        }
        if self.direct.is_none_or(|a| a.elapsed().as_millis() > 360)
            && self.held.keys().all(|k| *k == 0)
        {
            for e in events {
                match e {
                    Event::PointerButton {
                        pos,
                        button: PointerButton::Primary,
                        pressed,
                        ..
                    } => self.point(&l, 0, pos, if pressed { 0 } else { 2 }, &mut keys),
                    Event::PointerButton {
                        pos,
                        button: PointerButton::Secondary,
                        pressed: true,
                        ..
                    } if l.pick(pos).is_some() => keys.push("B"),
                    Event::PointerMoved(p) if l.bounds.contains(p) => {
                        self.point(&l, 0, p, 1, &mut keys)
                    }
                    Event::PointerMoved(_) => {
                        self.cancel_pointer();
                    }
                    Event::PointerGone => {
                        self.cancel_pointer();
                    }
                    _ => {}
                }
            }
            let delta = ctx.input(|i| i.raw_scroll_delta);
            if delta.length() > 2.
                && ctx.pointer_hover_pos().and_then(|p| l.pick(p)) == Some(Target::Screen)
                && self.wheel.is_none_or(|t| t.elapsed().as_millis() > 170)
            {
                keys.push(direction(-delta));
                self.wheel = Some(now);
            }
        }
        let mut stick = false;
        for c in self.held.values() {
            let d = c.at - c.start;
            match c.target {
                Target::Key(k) => keys.push(k),
                Target::Screen if c.dragged && self.nav => {
                    axes[0] = (d.x / 54.).clamp(-1., 1.);
                    axes[1] = (-d.y / 54.).clamp(-1., 1.);
                    stick = true;
                }
                Target::Screen if c.dragged => keys.push(direction(d)),
                Target::Screen if c.since.elapsed().as_millis() >= 320 => keys.push("A"),
                Target::Stick(right) => {
                    let i = if right { 2 } else { 0 };
                    axes[i] = (d.x / 40.).clamp(-1., 1.);
                    axes[i + 1] = (-d.y / 40.).clamp(-1., 1.);
                    stick = true;
                }
                _ => {}
            }
        }
        if !ctx.wants_keyboard_input() && ctx.input(|i| i.modifiers.is_none()) {
            for (k, name) in [
                (Key::ArrowLeft, "LEFT"),
                (Key::ArrowRight, "RIGHT"),
                (Key::ArrowUp, "UP"),
                (Key::ArrowDown, "DOWN"),
                (Key::Enter, "A"),
                (Key::Space, "A"),
                (Key::Backspace, "B"),
                (Key::A, "A"),
                (Key::B, "B"),
                (Key::X, "X"),
                (Key::Y, "Y"),
                (Key::Q, "L"),
                (Key::E, "R"),
                (Key::Z, "ZL"),
                (Key::C, "ZR"),
                (Key::H, "HOME"),
            ] {
                if ctx.input(|i| i.key_down(k) || i.key_pressed(k)) {
                    keys.push(name);
                }
            }
        }
        if self.physical {
            self.pad_connected = super::gamepad::merge(&mut keys, &mut axes);
        }
        let paint = ui.painter().with_clip_rect(l.bounds);
        for &(center, r, target) in &l.keys {
            let (label, down) = match target {
                Target::Key(k) => (
                    match k {
                        "LEFT" => "◀",
                        "RIGHT" => "▶",
                        "UP" => "▲",
                        "DOWN" => "▼",
                        "PLUS" => "+",
                        "MINUS" => "−",
                        "CAPTURE" => "CAP",
                        a => a,
                    },
                    keys.contains(&k),
                ),
                Target::Stick(right) => (if right { "RS" } else { "LS" }, stick),
                _ => continue,
            };
            let hover = ctx
                .pointer_hover_pos()
                .is_some_and(|p| p.distance(center) <= r);
            if l.overlay || down || hover {
                paint.circle_filled(
                    center,
                    r * if down { 0.89 } else { 1. },
                    if down {
                        HONEY
                    } else if hover {
                        Color32::from_white_alpha(68)
                    } else {
                        Color32::from_black_alpha(138)
                    },
                );
                paint.circle_stroke(
                    center,
                    r,
                    Stroke::new(
                        1_f32,
                        if hover {
                            HONEY
                        } else {
                            Color32::from_white_alpha(110)
                        },
                    ),
                );
                if l.overlay {
                    paint.text(
                        center,
                        Align2::CENTER_CENTER,
                        label,
                        bold(if label.len() > 2 { 10. } else { 15. }),
                        if down { NIGHT } else { INK },
                    );
                }
            }
        }
        for c in self.held.values() {
            paint.line_segment([c.start, c.at], Stroke::new(2_f32, JADE));
            paint.circle_stroke(c.at, 14., Stroke::new(2_f32, JADE));
        }
        if let Some((at, p)) = self.flash
            && at.elapsed().as_millis() < 240
        {
            paint.circle_stroke(
                p,
                10. + at.elapsed().as_secs_f32() * 54.,
                Stroke::new(1.5_f32, HONEY),
            );
        }
        if self.practice {
            if !keys.is_empty() {
                self.feedback = keys.join(" + ");
            }
            if stick {
                self.feedback = format!(
                    "L  {:.1}, {:.1}     R  {:.1}, {:.1}",
                    axes[0], axes[1], axes[2], axes[3]
                );
            }
            return;
        }
        if self.native
            && let Some(cmd) = self.touch_update(now)
            && let Some(link) = &self.link
            && link.tx.try_send((now, cmd)).is_err()
        {
            self.stop();
            self.issue = "Touch paused. Receiver busy.".into();
            return;
        }
        let idle = keys.is_empty() && axes.iter().all(|v| v.abs() < 0.001);
        let input = if idle {
            Value::Null
        } else {
            json!({"action":"pad","buttons":keys,"lx":axes[0],"ly":axes[1],"rx":axes[2],"ry":axes[3],"hold_ms":135})
        };
        let changed = self.last.as_ref().is_none_or(|(_, v)| *v != input);
        let elapsed = self
            .last
            .as_ref()
            .map_or(999, |(t, _)| t.elapsed().as_millis());
        if !changed && elapsed < if idle { 250 } else { 65 } {
            return;
        }
        // Let a brief click register for at least one game frame.
        if changed && idle && elapsed < 58 {
            return;
        }
        let cmd = if idle && changed && self.last.is_some() {
            json!({"action":"pad","neutral":true})
        } else if idle {
            json!({"action":"keep"})
        } else {
            input.clone()
        };
        if let Some(link) = &self.link {
            if link.tx.try_send((now, cmd)).is_err() {
                self.stop();
                self.issue = "Receiver busy. Control stopped.".into();
            } else {
                self.last = Some((now, input));
            }
        }
    }
}

impl App {
    pub(super) fn live_screen(&mut self, ui: &mut Ui, body: Rect, s: &Value) {
        let wireless = s["wifi_host"].as_str();
        let focus = self.eclipse.focus;
        let body = if !focus {
            self.source_picker(ui, box_at(body, 0., 0., body.width(), 42.), s);
            Rect::from_min_max(body.min + vec2(0., 50.), body.max)
        } else {
            body
        };
        let r = if focus {
            body
        } else {
            Rect::from_min_max(body.min, body.max - vec2(0., 32.))
        };
        let ctx = ui.ctx();
        let bar = bx(r.left(), r.bottom() - 54., r.width(), 54.);
        let area = Rect::from_min_max(r.min, bar.right_top() - vec2(0., 9.));
        let t = self.bench.eclipse_texture().filter(|_| s["fresh"] == true);
        let available = t.is_some();
        let p = ui.painter();
        p.rect_filled(area, 16, Color32::from_rgb(7, 8, 14));
        let ctl = &mut self.eclipse.control;
        if ctl.practice {
            let size = vec2(16., 9.);
            let screen = Rect::from_center_size(
                area.center(),
                size * (area.width() / 16.).min(area.height() / 9.),
            );
            p.rect_filled(screen, 12, Color32::from_rgb(24, 27, 47));
            for x in 1..16 {
                for y in 1..9 {
                    p.circle_filled(
                        screen.min
                            + vec2(
                                screen.width() * x as f32 / 16.,
                                screen.height() * y as f32 / 9.,
                            ),
                        1.8,
                        Color32::from_white_alpha(35),
                    );
                }
            }
            p.text(
                screen.center() - vec2(0., 49.),
                Align2::CENTER_CENTER,
                "TOUCH TEST   /   OFFLINE",
                bold(12.),
                JADE,
            );
            p.text(
                screen.center(),
                Align2::CENTER_CENTER,
                if ctl.feedback.is_empty() {
                    "Tap or swipe here"
                } else {
                    &ctl.feedback
                },
                bold(26.),
                INK,
            );
            p.text(
                screen.center() + vec2(0., 37.),
                Align2::CENTER_CENTER,
                format!("{} direct contacts   ·   No USB input", ctl.touch_count),
                FontId::proportional(14.),
                DIM,
            );
            ctl.update(ui, s, Layout::flat(screen, ctl.overlay));
        } else if let Some(t) = t {
            let size = t.size_vec2();
            let screen = Rect::from_center_size(
                area.center(),
                size * (area.width() / size.x).min(area.height() / size.y),
            );
            Image::new(t).paint_at(ui, screen);
            if ctl.active() {
                ctl.update(ui, s, Layout::flat(screen, ctl.overlay));
            }
        } else {
            ctl.stop();
            p.text(
                area.center() - vec2(0., 16.),
                Align2::CENTER_CENTER,
                if wireless.is_some() {
                    "Waiting for Wi-Fi video"
                } else {
                    "Waiting for live video"
                },
                bold(24.),
                INK,
            );
            p.text(
                area.center() + vec2(0., 17.),
                Align2::CENTER_CENTER,
                if wireless.is_some() {
                    "Keep the console awake on the same Wi-Fi network. Orbit retries automatically."
                } else {
                    "Choose Wi-Fi above or connect a USB-C cable."
                },
                FontId::proportional(15.),
                DIM,
            );
        }
        glass(ui, bar, 22);
        let slot = (bar.width() - 16.) / 9.;
        let compact = slot < 94.;
        let cell = |i: usize| box_at(bar, 8. + slot * i as f32, 7., slot - 3., 40.);
        if wireless.is_some() && s["wifi_duplex"] != true && !ctl.practice {
            button(
                ui,
                cell(0),
                "wifi-only",
                "",
                if compact { "Wi-Fi" } else { "View only" },
                Paint::Plain,
                false,
            );
        } else {
            ctl.toggle(ui, cell(0), s, available);
        }
        let audio = s["studio"]["game_audio_enabled"] == true;
        let mut action = None;
        let test_label = if ctl.practice {
            "Live view"
        } else {
            "Test touch"
        };
        for (i, (name, on)) in [
            ("Gamepad", ctl.overlay),
            ("Stick drag", ctl.nav),
            ("Audio", audio),
            ("Capture", false),
            ("Pin", ctl.pin),
            ("Focus", focus),
            ("Fullscreen", ctl.fullscreen),
            (test_label, ctl.practice),
        ]
        .into_iter()
        .enumerate()
        {
            if button(
                ui,
                cell(i + 1),
                name,
                "",
                if compact {
                    [
                        "Pad",
                        "Stick",
                        "Audio",
                        "Snap",
                        "Pin",
                        "Focus",
                        "Full",
                        if ctl.practice { "Live" } else { "Test" },
                    ][i]
                } else {
                    name
                },
                Paint::Pick(on),
                ((available && !ctl.practice) || (i < 2 && ctl.practice) || i >= 4)
                    && !(wireless.is_some() && s["wifi_duplex"] != true && !ctl.practice && i < 3)
                    && !(i == 1 && s["native_touch"] == true && !ctl.practice),
            ) {
                match i {
                    0 => ctl.overlay = !ctl.overlay,
                    1 => ctl.nav = !ctl.nav,
                    2 => action = Some(json!({"action":"configure","game_audio":!audio})),
                    3 => action = Some(json!({"action":"save_screenshot"})),
                    4 => {
                        ctl.pin = !ctl.pin;
                        if ctl.pin
                            && !ctl.fullscreen
                            && !ctx.input(|i| {
                                i.viewport().fullscreen.unwrap_or(false)
                                    || i.viewport().maximized.unwrap_or(false)
                            })
                        {
                            ctl.restore_size = Some(ctx.content_rect().size());
                            ctx.send_viewport_cmd(ViewportCommand::MinInnerSize(vec2(710., 455.)));
                            ctx.send_viewport_cmd(ViewportCommand::InnerSize(vec2(800., 560.)));
                            self.eclipse.focus = true;
                        } else if !ctl.pin {
                            ctl.restore_window(ctx);
                        }
                        ctx.send_viewport_cmd(ViewportCommand::WindowLevel(if ctl.pin {
                            WindowLevel::AlwaysOnTop
                        } else {
                            WindowLevel::Normal
                        }));
                    }
                    5 => {
                        if focus {
                            ctl.restore_window(ctx);
                        }
                        self.eclipse.focus = !focus;
                    }
                    7 => {
                        let start = !ctl.practice;
                        ctl.stop();
                        ctl.feedback.clear();
                        ctl.issue.clear();
                        ctl.touch_count = 0;
                        ctl.practice = start;
                        ctl.ready = start;
                    }
                    _ => {
                        ctl.fullscreen = !ctl.fullscreen;
                        self.eclipse.focus = ctl.fullscreen;
                        ctx.send_viewport_cmd(ViewportCommand::Fullscreen(ctl.fullscreen));
                    }
                }
            }
        }
        if !focus {
            let owner = s["dashboard"]["owner"].as_str();
            let note = if ctl.practice {
                "Test only   ·   A finger tap should add one direct contact. A mouse click should leave the count unchanged.".to_owned()
            } else if s["wifi_duplex"] == true && available && ctl.issue.is_empty() {
                let sound = if !audio {
                    "Muted"
                } else if s["studio"]["game_audio"]["receiving"] == true {
                    "Stereo audio"
                } else {
                    "Waiting for audio"
                };
                let mode = if ctl.ready {
                    "Tap the screen or use Gamepad   /   Esc stops input"
                } else {
                    "Select Touch to enable taps and Gamepad"
                };
                format!("Wi-Fi   ·   {sound}   ·   {mode}")
            } else if wireless.is_some() && ctl.issue.is_empty() {
                if available {
                    "Wi-Fi video   ·   Use the Switch controls to play. Connect USB-C for touch, sound and recording.".into()
                } else {
                    format!(
                        "Wi-Fi   ·   {}",
                        s["status"].as_str().unwrap_or("Connecting…")
                    )
                }
            } else if !ctl.issue.is_empty() {
                ctl.issue.clone()
            } else if ctl.ready && ctl.native {
                format!(
                    "LIVE TOUCH   ·   Click or tap an icon directly   /   Drag to swipe   /   Esc stops    ·    {} ms local ACK",
                    ctl.latency
                )
            } else if ctl.ready {
                format!(
                    "Controller mode   ·   Tap A   /   Right-click B   /   Swipe directions   /   Esc stops     ·     {} ms local ACK   ·   {} touches",
                    ctl.latency, ctl.touch_count
                )
            } else if let Some(name) = owner {
                format!("{name} has control. Take over to pause agent input.")
            } else {
                if !available {
                    "Live view   ·   Waiting for USB video. Test touch is an offline practice area."
                        .into()
                } else if s["native_touch"] == true {
                    "Live view   ·   Choose Touch to tap icons with your finger or cursor. Gamepad adds physical controls.".into()
                } else {
                    "Live view   ·   Controller only. D-pad mode confirms with A. Restart with the new Orbit Combo 2 plugin to enable Touch.".into()
                }
            };
            left(
                ui,
                body.left_bottom() + vec2(10., -12.),
                &fint(ui, &note, body.width() - 20., 13.),
                13.,
                if ctl.issue.is_empty() { DIM } else { ROSE },
                false,
            );
        }
        if let Some(cmd) = action {
            self.bench.eclipse_send(ctx, cmd);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn rect() -> Rect {
        bx(10., 20., 800., 450.)
    }
    #[test]
    fn direct_tap_and_synthesized_pointer_become_one_contact() {
        let ctx = Context::default();
        let mut state = Control {
            practice: true,
            ready: true,
            ..Control::default()
        };
        let p = rect().center();
        let mut raw = RawInput {
            screen_rect: Some(rect()),
            ..Default::default()
        };
        for (phase, pressed) in [(TouchPhase::Start, true), (TouchPhase::End, false)] {
            raw.events.push(Event::Touch {
                device_id: TouchDeviceId(1),
                id: TouchId(75),
                phase,
                pos: p,
                force: None,
            });
            raw.events.push(Event::PointerButton {
                pos: p,
                button: PointerButton::Primary,
                pressed,
                modifiers: Modifiers::NONE,
            });
        }
        let _ = ctx.run(raw, |ctx| {
            CentralPanel::default().show(ctx, |ui| {
                state.update(ui, &Value::Null, Layout::flat(rect(), false))
            });
        });
        assert_eq!(state.touch_count, 1);
        assert_eq!(state.feedback, "A");
        assert!(state.link.is_none() && !state.occupied());
    }
    #[test]
    fn native_tap_never_confirms_and_releases() {
        let mut c = Control {
            native: true,
            ..Default::default()
        };
        let l = Layout::flat(rect(), false);
        assert_eq!(l.pixel(rect().left_top()), Some([0, 0]));
        assert_eq!(l.pixel(rect().right_bottom()), Some([1279, 719]));
        assert!(l.pixel(pos2(2., 3.)).is_none());
        let mut k = vec![];
        for phase in [0, 2] {
            c.point(&l, 0, rect().center(), phase, &mut k);
        }
        let t = Instant::now();
        assert_eq!(c.touch_update(t).unwrap()["points"], json!([[0, 640, 360]]));
        assert_eq!(
            c.touch_update(t + Duration::from_millis(70)).unwrap()["points"],
            json!([])
        );
        assert!(c.held.is_empty() && k.is_empty());
    }
    #[test]
    fn tap_swipe_cancel_and_multitouch() {
        let l = Layout::flat(rect(), true);
        let mut c = Control::default();
        let mut k = vec![];
        let a = rect().center();
        c.point(&l, 1, a, 0, &mut k);
        c.point(&l, 1, a, 2, &mut k);
        assert_eq!(k, ["A"]);
        c.point(&l, 1, a, 0, &mut k);
        c.point(&l, 1, a - vec2(38., 2.), 2, &mut k);
        assert_eq!(k, ["A", "LEFT"]);
        c.point(&l, 2, l.keys[0].0, 0, &mut k);
        c.point(&l, 3, l.keys[9].0, 0, &mut k);
        assert_eq!(c.held.len(), 2);
        c.point(&l, 2, a, 3, &mut k);
        assert!(!c.occupied());
        assert_eq!(k.len(), 2);
        assert_eq!(l.pick(pos2(3., 30.)), None);
    }
    #[test]
    fn model_projection_ignores_back_and_maps_keys() {
        let mut v = View {
            model: Generation::Two,
            yaw: 0.,
            tilt: 0.145,
            zoom: 1.,
            gap: 0.,
            colors: [[0; 3]; 2],
            buttons: None,
            lighting: 0,
            display: true,
            lid: false,
            expanded: true,
            inset: 0.,
            native: false,
            panes: [[0.; 4]; 6],
        };
        for angle in [0., 0.5, -0.4] {
            v.yaw = angle;
            let l = Layout::model(rect(), &v);
            assert_eq!(l.pick(rect().center()), Some(Target::Screen));
            for (p, _, t) in l
                .keys
                .iter()
                .filter(|(_, _, t)| *t == Target::Key("A") || *t == Target::Stick(false))
            {
                assert_eq!(l.pick(*p), Some(*t));
            }
        }
        v.yaw = std::f32::consts::PI;
        assert_eq!(Layout::model(rect(), &v).pick(rect().center()), None);
    }
}

impl App {
    fn source_picker(&mut self, ui: &mut Ui, r: Rect, s: &Value) {
        let host = s["wifi_host"].as_str();
        if let Some(rx) = &self.eclipse.stream.search
            && let Ok(result) = rx.try_recv()
        {
            self.eclipse.stream.search = None;
            match result {
                Ok(ip) => {
                    self.eclipse.wifi_address = ip;
                    self.eclipse.wifi_edit = true;
                    self.eclipse
                        .say("Found your paired Switch. Choose Connect.");
                }
                Err(e) => self.eclipse.say(e.to_string()),
            }
        }
        let busy = self.bench.eclipse_pending() || s["switching"] == true;
        let enabled = !busy
            && !self.eclipse.control.active()
            && s["studio"]["recording"] != true
            && s["studio"]["finishing"] != true;
        if self.eclipse.wifi_address.is_empty() && !self.eclipse.wifi_edit {
            self.eclipse.wifi_address = host
                .or(s["network"]["saved"].as_str())
                .unwrap_or_default()
                .into();
        }
        glass(ui, r, 20);
        let entry = box_at(r, 213., 5., 163., 32.);
        if button(
            ui,
            box_at(r, 5., 4., 88., 34.),
            "use-cable",
            "usb",
            "USB-C",
            Paint::Pick(host.is_none() && !self.eclipse.wifi_edit),
            enabled,
        ) {
            self.eclipse.wifi_edit = false;
            if host.is_some() {
                self.bench
                    .eclipse_send(ui.ctx(), json!({"action":"video_source","address":""}));
            } else if s.is_null() {
                self.start_receiver();
            }
        }
        if button(
            ui,
            box_at(r, 96., 4., 98., 34.),
            "use-wireless",
            "",
            "Wi-Fi",
            Paint::Pick(host.is_some() || self.eclipse.wifi_edit),
            enabled,
        ) {
            self.eclipse.wifi_edit = true;
        }
        if self.eclipse.wifi_edit {
            if button(
                ui,
                box_at(r, 581., 4., 125., 34.),
                "find-paired",
                "",
                if self.eclipse.stream.search.is_some() {
                    "Finding…"
                } else {
                    "Find Switch"
                },
                Paint::Soft,
                enabled,
            ) {
                self.eclipse.stream.find(ui.ctx());
            }
            let input = ui.put(
                entry,
                TextEdit::singleline(&mut self.eclipse.wifi_address)
                    .hint_text("Switch IPv4 address")
                    .char_limit(15),
            );
            if button(
                ui,
                box_at(r, 386., 4., 105., 34.),
                "connect-wifi",
                "",
                "Connect",
                Paint::Gold,
                enabled,
            ) || (enabled && input.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter)))
            {
                let addr = self.eclipse.wifi_address.trim().to_string();
                if addr
                    .parse::<std::net::Ipv4Addr>()
                    .is_ok_and(|ip| ip.is_private())
                {
                    if s.is_null() {
                        self.start_receiver();
                        self.eclipse
                            .say("Receiver starting. Choose Connect again when ready.");
                    } else {
                        self.bench.eclipse_send(
                            ui.ctx(),
                            json!({"action":"video_source","address":addr}),
                        );
                        self.eclipse.wifi_edit = false;
                    }
                } else {
                    self.eclipse
                        .say("Enter the Switch’s private Wi-Fi IPv4 address.");
                }
            }
            if button(
                ui,
                box_at(r, 497., 4., 80., 34.),
                "cancel-wifi",
                "",
                "Cancel",
                Paint::Soft,
                true,
            ) {
                self.eclipse.wifi_edit = false;
                self.eclipse.wifi_address = host
                    .or(s["network"]["saved"].as_str())
                    .unwrap_or_default()
                    .into();
            }
        } else {
            let x = r.left() + 205.;
            let st = &s["studio"];
            let movie = st["recording"] == true;
            let ready = st["fresh"] == true && !busy && st["finishing"] != true;
            if button(
                ui,
                bx(x, r.top() + 4., 103., 34.),
                "video-setup",
                "",
                "Setup",
                Paint::Soft,
                enabled,
            ) {
                self.eclipse.pairing.open = true;
            }
            if button(
                ui,
                bx(x + 107., r.top() + 4., 103., 34.),
                "stream-options",
                "sliders-horizontal",
                "Stream",
                Paint::Soft,
                !busy,
            ) {
                self.eclipse.stream.init(s);
            }
            if button(
                ui,
                bx(x + 214., r.top() + 4., 92., 34.),
                "record-now",
                "",
                if movie { "Stop REC" } else { "Record" },
                if movie { Paint::Red } else { Paint::Soft },
                (ready || movie)
                    && !busy
                    && st["owner"] != "agent"
                    && !self.eclipse.control.practice,
            ) {
                if movie {
                    self.bench
                        .eclipse_send(ui.ctx(), json!({"action":"stop_recording"}));
                } else {
                    self.bench.eclipse_send(ui.ctx(),json!({"action":"start_recording","audio":st["game_audio_enabled"]==true&&st["game_audio"]["receiving"]==true}));
                }
            }
            if button(
                ui,
                bx(x + 310., r.top() + 4., 100., 34.),
                "replay-options",
                "",
                if st["replay_ready"] == true {
                    "Save clip"
                } else {
                    "Replay"
                },
                Paint::Soft,
                ready && !movie && !self.eclipse.control.practice,
            ) {
                if st["replay_ready"] == true {
                    self.bench
                        .eclipse_send(ui.ctx(), json!({"action":"save_replay"}));
                } else {
                    self.eclipse.sheet = Some(Sheet::Replay);
                }
            }
            if r.width() > 790. {
                let info = if self.eclipse.control.physical && self.eclipse.control.ready {
                    if self.eclipse.control.pad_connected {
                        "Controller active".to_string()
                    } else {
                        "No controller".to_string()
                    }
                } else if busy {
                    "Connecting…".to_string()
                } else if movie {
                    format!(
                        "REC   {}",
                        elapsed(st["elapsed_ms"].as_u64().unwrap_or_default())
                    )
                } else if s["fresh"] == true {
                    format!(
                        "{}{}p  ·  {} fps",
                        if s["network"]["auto"] == true {
                            "Auto  ·  "
                        } else {
                            ""
                        },
                        st["size"][1].as_u64().unwrap_or(0),
                        st["fps"].as_u64().unwrap_or(0)
                    )
                } else {
                    "Waiting for video".into()
                };
                right(
                    ui,
                    r.right_center() - vec2(18., 0.),
                    &info,
                    13.,
                    if movie { ROSE } else { JADE },
                    true,
                );
            }
        }
    }
}
