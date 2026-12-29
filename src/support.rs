//! Only this bounded, typed trace is eligible to leave the session. Never
//! append raw messages, filesystem strings, USB descriptors or user input.
use super::*;
use service::{Kind, Metric, PLATFORM, Report, VERSION};
use std::{collections::VecDeque, fmt::Write as _};

#[derive(Clone, Copy)]
pub(super) enum Event {
    Launch,
    Tool(Panel),
    Discovery(bool),
    Mount(bool),
    Begin(&'static str),
    Complete(bool),
    Link(bool),
}
impl Event {
    fn label(self) -> &'static str {
        match self {
            Self::Launch => "Application opened",
            Self::Tool(p) => p.name(),
            Self::Discovery(true) => "Storage discovery completed",
            Self::Discovery(false) => "Storage discovery failed",
            Self::Mount(true) => "Volume connected",
            Self::Mount(false) => "Volume connection failed",
            Self::Begin(operation) => operation,
            Self::Complete(true) => "Operation completed",
            Self::Complete(false) => "Operation failed or canceled",
            Self::Link(true) => "Orbit companion connected",
            Self::Link(false) => "Orbit companion disconnected",
        }
    }
}

pub(super) struct Support {
    start: Instant,
    events: VecDeque<(u64, Event)>,
    pub consent: Option<bool>,
    day: u64,
    kind: Kind,
    title: String,
    message: String,
    diagnostics: String,
    attach: bool,
    reviewed: Option<Report>,
    pending: bool,
    status: String,
}
impl Support {
    pub fn new(capture: bool) -> Self {
        let mut this = Self {
            start: Instant::now(),
            events: VecDeque::new(),
            consent: if capture { None } else { service::consent() },
            day: service::today(),
            kind: Kind::Bug,
            title: String::new(),
            message: String::new(),
            diagnostics: String::new(),
            attach: false,
            reviewed: None,
            pending: false,
            status: String::new(),
        };
        this.event(Event::Launch);
        this.record(Metric::Active);
        this
    }
    pub fn event(&mut self, event: Event) {
        if self.events.len() == 80 {
            self.events.pop_front();
        }
        self.events
            .push_back((self.start.elapsed().as_secs(), event));
    }
    fn record(&self, metric: Metric) {
        if self.consent == Some(true) {
            service::record(metric);
        }
    }
    pub fn active(&mut self) {
        let day = service::today();
        if self.day != day {
            self.day = day;
            self.record(Metric::Active);
        }
    }
    pub fn opening(&mut self, p: Panel) {
        let metric = match p {
            Panel::Transfer => Metric::Files,
            Panel::Album => Metric::Captures,
            Panel::Apps => Metric::Homebrew,
            Panel::Backups => Metric::Backups,
            #[cfg(not(target_os = "macos"))]
            Panel::Studio => Metric::Studio,
            Panel::Colors => Metric::Colors,
            Panel::Link => Metric::Link,
            Panel::Scene => Metric::Releases,
            _ => return,
        };
        self.event(Event::Tool(p));
        self.record(metric);
    }
    fn snapshot(&self) -> String {
        let mut log = format!(
            "Orbit {VERSION} · {PLATFORM} · {}\nSession events (seconds since launch)",
            std::env::consts::ARCH
        );
        for (seconds, event) in &self.events {
            let _ = write!(log, "\n+{seconds}s   {}", event.label());
        }
        log
    }
    fn report(&self) -> Report {
        Report {
            kind: self.kind,
            title: self.title.trim().into(),
            message: self.message.trim().into(),
            log: if self.attach {
                self.diagnostics.clone()
            } else {
                String::new()
            },
            platform: PLATFORM,
            version: VERSION,
        }
    }
    pub fn finished(&mut self, accepted: bool) {
        self.pending = false;
        if accepted {
            self.title.clear();
            self.message.clear();
            self.diagnostics.clear();
            self.attach = false;
            self.reviewed = None;
            self.status = "Sent privately to the Orbit developer. Thank you.".into();
        } else {
            self.status = "Delivery couldn’t be confirmed. Your draft is still here. Check your connection before trying again.".into();
        }
    }
}

fn preview(ui: &mut Ui, id: &str, body: &str, height: f32) {
    Frame::new()
        .fill(BG)
        .corner_radius(12)
        .inner_margin(12)
        .show(ui, |ui| {
            ui.set_min_width(ui.available_width());
            ScrollArea::vertical()
                .id_salt(id)
                .max_height(height)
                .show(ui, |ui| {
                    ui.add(
                        Label::new(RichText::new(body).monospace().size(13.))
                            .wrap()
                            .selectable(true),
                    );
                });
        });
}

fn decline_gradient(response: &Response) -> Shape {
    let r = response.rect;
    let radius = (r.height() * 0.5).min(r.width() * 0.5);
    let mut mesh = Mesh::default();
    let lift = if response.is_pointer_button_down_on() {
        0
    } else if response.hovered() {
        16
    } else {
        6
    };
    for i in 0..=64u32 {
        let t = i as f32 / 64.;
        let x = r.left() + r.width() * t;
        let dx = (radius - (x - r.left()).min(r.right() - x)).max(0.);
        let inset = radius - (radius * radius - dx * dx).max(0.).sqrt();
        let color = Color32::from_rgb(
            (13. + 171. * t) as u8 + lift,
            (89. - 53. * t) as u8 + lift,
            (203. - 137. * t) as u8 + lift,
        );
        mesh.colored_vertex(pos2(x, r.top() + inset), color);
        mesh.colored_vertex(pos2(x, r.bottom() - inset), color);
        if i > 0 {
            let k = 2 * i;
            mesh.add_triangle(k - 2, k - 1, k);
            mesh.add_triangle(k, k - 1, k + 1);
        }
    }
    Shape::mesh(mesh)
}

fn consent_buttons(ui: &mut Ui) -> [Response; 2] {
    ui.horizontal(|ui| {
        let width = (ui.available_width() - ui.spacing().item_spacing.x) * 0.5;
        let size = vec2(width, 48.);
        let radius = size.y * 0.5;
        // Keep egui's keyboard and accessibility handling. Paint both backgrounds
        // inside their hit areas so hovering never changes the visible size.
        let mut choice = |label: &str, gradient: bool| {
            let background = ui.painter().add(Shape::Noop);
            let text = RichText::new(label).font(bold(17.)).color(Color32::WHITE);
            let response = ui.add_sized(size, Button::new(text).frame(false));
            let fill = if gradient {
                decline_gradient(&response)
            } else {
                let color = ui.style().interact(&response).weak_bg_fill;
                Shape::rect_filled(response.rect, radius, color)
            };
            ui.painter().set(background, fill);
            let stroke = if response.has_focus() {
                Stroke::new(2.0_f32, Color32::WHITE)
            } else {
                Stroke::new(1.0_f32, Color32::from_white_alpha(63))
            };
            ui.painter()
                .rect_stroke(response.rect, radius, stroke, StrokeKind::Inside);
            response
        };
        [choice("Don’t Share", true), choice("Share", false)]
    })
    .inner
}

impl App {
    pub(super) fn privacy(&mut self, ui: &mut Ui) {
        ui.horizontal(|ui| {
            ui.image((self.logo.id(), Vec2::splat(55.)));
            ui.vertical(|ui| {
                ui.label(RichText::new("Help improve Orbit").font(bold(19.)));
                note(ui, "Sharing is optional. All tools work either way.");
            });
        });
        ui.label("Share anonymous counts of active installations and which tools people open? Orbit uses these totals only to improve the app.");
        ui.label("Each count contains just the platform and a tool name or activity marker. No personal identifiers, console details, file names, paths, or logs are included.");
        note(
            ui,
            "Google processes your IP address to deliver counts. Orbit keeps private daily totals for 90 days. Reports and updates are separate.",
        );
        note(
            ui,
            "Change your choice anytime in Help & feedback → Privacy.",
        );
        ui.separator();
        if let Some(on) = self.support.consent {
            ui.label(if on {
                "Currently sharing anonymous counts"
            } else {
                "Sharing is off"
            });
        }
        let [declined, shared] = consent_buttons(ui).map(|button| button.clicked());
        if (declined || shared) && self.shot.is_none() {
            let value = shared && !declined;
            if service::set_consent(value).is_ok() {
                self.support.consent = Some(value);
                self.support.record(Metric::Active);
                self.finish_privacy();
            } else {
                self.support.consent = Some(false);
                self.notice = "Couldn’t save the change. Sharing is paused for this session. Check your settings folder permissions and try again.".into();
            }
        }
    }

    pub(super) fn help(&mut self, ui: &mut Ui) {
        if let Some(report) = self.support.reviewed.as_ref() {
            let body = report.text();
            ui.label(RichText::new("Review before sending").font(bold(17.)));
            note(
                ui,
                "Check your text for personal information. Only the content below goes to the developer through Google. There’s no automatic reply address.",
            );
            preview(ui, "review", &body, 175.);
            let sending = self.support.pending;
            let report = report.clone();
            ui.horizontal(|ui| {
                if ui.add_enabled(!sending, Button::new("Edit")).clicked() {
                    self.support.reviewed = None;
                    self.support.status.clear();
                }
                if ui
                    .add_enabled(
                        !sending && self.shot.is_none(),
                        Button::new(RichText::new("Send privately").color(BG)).fill(SKY),
                    )
                    .clicked()
                {
                    self.support.pending = true;
                    self.support.status.clear();
                    let draft = report.clone();
                    self.background(move || Message::Report(draft.send().is_ok()));
                }
                if sending {
                    ui.spinner();
                    ui.label("Sending…");
                }
            });
            ui.separator();
            ui.label(RichText::new("Public GitHub issue").font(bold(16.)));
            note(
                ui,
                "Copy this report, sign in on GitHub, enter the title and paste over the template. Review it there before you submit. Anyone can read posted issues.",
            );
            if ui
                .add_enabled(!sending, Button::new("Copy report and open GitHub"))
                .clicked()
            {
                ui.ctx().copy_text(body);
                ui.ctx().open_url(OpenUrl::new_tab(report.kind.github()));
                self.support.status = "Report copied. Finish on GitHub to publish it.".into();
            }
        } else {
            ui.horizontal(|ui| {
                for kind in [Kind::Bug, Kind::Feature, Kind::Feedback] {
                    if ui
                        .selectable_value(&mut self.support.kind, kind, kind.label())
                        .changed()
                    {
                        self.support.status.clear();
                    }
                }
            });
            let s = &mut self.support;
            let hint = match s.kind {
                Kind::Bug => "What did you do? What happened, and what did you expect?",
                Kind::Feature => "What would you like Orbit to do? How would that help?",
                Kind::Feedback => "What works well? What could we improve?",
            };
            let title = ui.add(
                TextEdit::singleline(&mut s.title)
                    .hint_text("Short title")
                    .char_limit(100)
                    .desired_width(f32::INFINITY)
                    .margin(9),
            );
            let msg = ui.add(
                TextEdit::multiline(&mut s.message)
                    .hint_text(hint)
                    .desired_rows(4)
                    .char_limit(3000)
                    .desired_width(f32::INFINITY)
                    .margin(9),
            );
            if title.changed() || msg.changed() {
                s.status.clear();
            }
            ui.horizontal(|ui| {
                if ui
                    .button(if s.diagnostics.is_empty() {
                        "Generate local log"
                    } else {
                        "Refresh log"
                    })
                    .clicked()
                {
                    s.diagnostics = s.snapshot();
                    s.attach = false;
                    s.status.clear();
                }
                if !s.diagnostics.is_empty() {
                    if ui.button("Save log…").clicked()
                        && let Some(file) = rfd::FileDialog::new()
                            .set_file_name("Orbit-diagnostics.txt")
                            .add_filter("Text", &["txt"])
                            .save_file()
                    {
                        s.status = if fs::write(file, &s.diagnostics).is_ok() {
                            "Log saved locally."
                        } else {
                            "Couldn’t save the log. Try another folder."
                        }
                        .into();
                    }
                    if ui.button("Copy log").clicked() {
                        ui.ctx().copy_text(s.diagnostics.clone());
                        s.status = "Log copied to your clipboard.".into();
                    }
                    if ui.button("Clear").clicked() {
                        s.events.clear();
                        s.diagnostics.clear();
                        s.attach = false;
                        s.status.clear();
                    }
                }
            });
            if !s.diagnostics.is_empty() {
                preview(ui, "log", &s.diagnostics, 110.);
                ui.checkbox(&mut s.attach, "Include this log in my report");
            } else {
                note(
                    ui,
                    "A log shows the last 80 actions and outcomes in this session. It stays on this computer unless you choose to include it.",
                );
            }
            let ready = !s.title.trim().is_empty() && !s.message.trim().is_empty();
            if ui
                .add_enabled(
                    ready,
                    Button::new(RichText::new("Review report").color(BG)).fill(SKY),
                )
                .clicked()
            {
                s.reviewed = Some(s.report());
                s.status.clear();
            }
            ui.separator();
            ui.horizontal_wrapped(|ui| {
                if ui.button("Getting started").clicked() {
                    self.open(Panel::Welcome);
                }
                if ui.button("Privacy").clicked() {
                    self.open(Panel::Privacy);
                }
                if ui.button("About & updates").clicked() {
                    self.open(Panel::About);
                }
                ui.hyperlink_to(
                    "Find a GitHub issue",
                    concat!(env!("CARGO_PKG_REPOSITORY"), "/issues"),
                );
            });
        }
        if !self.support.status.is_empty() {
            ui.label(RichText::new(&self.support.status).color(SKY));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn consent_choices_split_the_row_with_equal_hit_areas() {
        let ctx = Context::default();
        ui::set_style(&ctx);
        for width in [360., 510., 511.] {
            let input = RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(width, 100.))),
                ..Default::default()
            };
            let _ = ctx.run(input, |ctx| {
                CentralPanel::default().frame(Frame::NONE).show(ctx, |ui| {
                    let gap = ui.spacing().item_spacing.x;
                    let [decline, share] = consent_buttons(ui);
                    assert_eq!(decline.rect.size(), vec2((width - gap) * 0.5, 48.));
                    assert_eq!(decline.rect.size(), share.rect.size());
                    assert_eq!(decline.interact_rect.size(), share.interact_rect.size());
                    assert_eq!(decline.rect.top(), share.rect.top());
                    assert_eq!(share.rect.left() - decline.rect.right(), gap);
                });
            });
        }
    }

    #[test]
    fn logs_are_bounded_and_attachments_are_explicit() {
        let mut s = Support::new(true);
        s.title = "test title".into();
        s.message = "/private/folder/secret".into();
        for _ in 0..95 {
            s.event(Event::Complete(false));
        }
        s.diagnostics = s.snapshot();
        assert_eq!(s.diagnostics.lines().count(), 82);
        assert!(!s.diagnostics.contains(&s.message));
        assert!(s.report().log.is_empty());
        s.attach = true;
        let report = s.report();
        s.event(Event::Launch);
        assert_eq!(report.log, s.diagnostics);
        assert_eq!(serde_json::to_value(&report).unwrap()["type"], "report");
        assert!(!report.kind.github().contains("secret"));
        s.finished(false);
        assert!(!s.message.is_empty());
        s.finished(true);
        assert!(s.message.is_empty() && !s.attach);
    }
}
