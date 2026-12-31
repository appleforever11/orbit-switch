//! Navigation and gallery controls. Workspaces use the same source list at
//! every size. At compact widths only the icons remain, with labels on hover.
use super::*;

impl Panel {
    pub(super) fn is_workspace(self) -> bool {
        match self {
            Self::Bench
            | Self::Link
            | Self::Themes
            | Self::Scene
            | Self::CaptureStudio
            | Self::Library
            | Self::Live
            | Self::Agents => true,
            #[cfg(target_os = "macos")]
            Self::Dns => true,
            _ => self.uses_files(),
        }
    }
}

struct Route {
    panel: Option<Panel>,
    icon: &'static str,
    title: &'static str,
}
const ROUTES: &[Route] = &[
    Route {
        panel: None,
        icon: "gamepad-2",
        title: "Gallery",
    },
    Route {
        panel: Some(Panel::Link),
        icon: "cable",
        title: "Connect",
    },
    Route {
        panel: Some(Panel::Storage),
        icon: "hard-drive",
        title: "Storage",
    },
    Route {
        panel: Some(Panel::Transfer),
        icon: "arrow-left-right",
        title: "File transfer",
    },
    Route {
        panel: Some(Panel::Apps),
        icon: "layout-grid",
        title: "Homebrew",
    },
    Route {
        panel: Some(Panel::Themes),
        icon: "swatch-book",
        title: "Themes",
    },
    Route {
        panel: Some(Panel::Album),
        icon: "images",
        title: "Captures",
    },
    Route {
        panel: Some(Panel::Backups),
        icon: "archive",
        title: "Save backups",
    },
    Route {
        panel: Some(Panel::Bench),
        icon: "monitor",
        title: "Agent control",
    },
    #[cfg(target_os = "macos")]
    Route {
        panel: Some(Panel::Dns),
        icon: "radio",
        title: "Nintendo DNS",
    },
    Route {
        panel: Some(Panel::Scene),
        icon: "file-text",
        title: "Release notes",
    },
];
const HELP: Route = Route {
    panel: Some(Panel::Support),
    icon: "info",
    title: "Help & feedback",
};

fn nav_row(ui: &Ui, rect: Rect, route: &Route, active: bool) -> bool {
    let compact = rect.width() < 100.;
    let p = ui.painter();
    let mut r = hit(ui, rect, route.title);
    r.widget_info(|| WidgetInfo::selected(WidgetType::SelectableLabel, true, active, route.title));
    if compact {
        r = r.on_hover_text(route.title);
    }
    if active || r.hovered() {
        p.rect_filled(
            rect,
            10,
            if active {
                Color32::from_rgba_unmultiplied(88, 176, 248, 56)
            } else {
                Color32::from_white_alpha(16)
            },
        );
    }
    let glyph = if compact {
        rect.center()
    } else {
        rect.left_center() + vec2(22., 0.)
    };
    icon(p, glyph, route.icon, 18., if active { SKY } else { MUTED });
    if !compact {
        txt(
            p,
            glyph + vec2(22., 0.),
            Align2::LEFT_CENTER,
            route.title,
            14.5,
            INK,
            active,
        );
    }
    r.clicked() && !active
}

impl App {
    pub(crate) fn connection_label(&self) -> (String, Color32) {
        if self.bench.usb_connected() {
            return ("Dockless USB-C".into(), OK);
        }
        if let Some(reading) = self.live {
            return (
                reading.battery.map_or_else(
                    || "Orbit connected".into(),
                    |pct| format!("Orbit  ·  {pct}% battery"),
                ),
                OK,
            );
        }
        let usb = self
            .browser
            .sources
            .iter()
            .any(|s| matches!(s, Source::Usb { .. }));
        if self.browser.mounting {
            ("Mounting microSD…".into(), SKY)
        } else if self.browser.mount.is_some() {
            (format!("microSD in {}", mount::MANAGER), OK)
        } else if let Some(d) = self.browser.drives.get(self.browser.active) {
            if d.capacity > 0 {
                (format!("{} free", library::units(d.free)), OK)
            } else if matches!(d.source, Source::Local(_)) {
                ("Local folder".into(), OK)
            } else {
                ("USB connected".into(), OK)
            }
        } else if usb && self.browser.status.contains("USB is busy") {
            ("USB busy · Retry".into(), CORAL)
        } else if usb {
            ("USB detected".into(), SKY)
        } else if !self.browser.sources.is_empty() {
            ("Card available".into(), SKY)
        } else {
            ("No device connected".into(), MUTED)
        }
    }

    pub(super) fn sidebar(&mut self, ui: &mut Ui, side: Rect) {
        let p = ui.painter();
        let compact = side.width() < 100.;
        let pad = if compact { 9. } else { 12. };
        let row = |y, h| {
            Rect::from_min_size(pos2(side.left() + pad, y), vec2(side.width() - pad * 2., h))
        };
        let brand = row(side.top() + 9., 45.);
        let about = hit(ui, brand, "About Orbit").on_hover_text("About Orbit");
        let mark = if compact {
            brand.center()
        } else {
            brand.left_center() + vec2(19., 0.)
        };
        p.image(
            self.logo.id(),
            Rect::from_center_size(mark, Vec2::splat(46.)),
            Rect::from_min_max(Pos2::ZERO, pos2(1., 1.)),
            Color32::WHITE,
        );
        if !compact {
            txt(
                p,
                mark + vec2(28., 0.),
                Align2::LEFT_CENTER,
                "Orbit",
                23.,
                INK,
                true,
            );
        }
        let mut selected = about.clicked().then_some(Some(Panel::About));
        let (status, tint) = self.connection_label();
        let foot = row(side.bottom() - 53., 40.);
        let card = row(foot.top() - 65., 58.);
        let routes = ROUTES.iter().filter(|r| {
            #[cfg(target_os = "macos")]
            if r.panel == Some(Panel::Dns) {
                return self.dns.configured;
            }
            let _ = r;
            true
        });
        let n = routes.clone().count() as f32;
        let group = if compact { 13. } else { 25. };
        let mut y = brand.bottom() + 5.;
        let step = ((card.top() - y - 3. * group - 5.) / n).clamp(29., 47.);
        for route in routes {
            let section = match route.panel {
                None => Some("Console"),
                Some(Panel::Apps) => Some("Library"),
                Some(Panel::Bench) => Some("Tools"),
                _ => None,
            };
            if let Some(label) = section {
                if compact {
                    p.hline(
                        row(y, group).shrink(6.).x_range(),
                        y + group * 0.5,
                        Stroke::new(1.0_f32, Color32::from_white_alpha(34)),
                    );
                } else {
                    txt(
                        p,
                        pos2(brand.left() + 11., y + group * 0.49),
                        Align2::LEFT_CENTER,
                        label,
                        12.,
                        MUTED,
                        true,
                    );
                }
                y += group;
            }
            let active = self.panel == route.panel;
            if nav_row(ui, row(y, step - 2.), route, active) {
                selected = Some(route.panel);
            }
            y += step;
        }
        let info = hit(ui, card, "Connection details").on_hover_text(&status);
        p.rect_filled(
            card,
            12,
            Color32::from_white_alpha(if info.hovered() { 24 } else { 11 }),
        );
        if compact {
            icon(p, card.center(), "usb", 19., tint);
        } else {
            let point = card.left_center() + vec2(15., -10.);
            p.circle_filled(point, 4., tint);
            let label = if self.bench.usb_connected() {
                "Switch 2"
            } else if let Some(reading) = self.live {
                reading.model.title()
            } else if let Some(model) = self
                .browser
                .drives
                .get(self.browser.active)
                .and_then(|d| d.source.generation())
            {
                model.title()
            } else if self
                .browser
                .drives
                .get(self.browser.active)
                .is_some_and(|d| matches!(d.source, Source::Local(_)))
            {
                "Local storage"
            } else if self.browser.sources.is_empty() {
                "Offline"
            } else {
                "Storage"
            };
            txt(
                p,
                point + vec2(12., 0.),
                Align2::LEFT_CENTER,
                label,
                13.,
                INK,
                true,
            );
            txt(
                p,
                point + vec2(-3., 21.),
                Align2::LEFT_CENTER,
                &status,
                12.5,
                MUTED,
                false,
            );
            icon(
                p,
                pos2(card.right() - 17., point.y),
                "chevron-right",
                14.,
                MUTED,
            );
        }
        if info.clicked() {
            if self.browser.status.contains("USB is busy")
                && let Some(source) = self.browser.failed_probe.clone()
                && self.browser.sources.contains(&source)
            {
                self.connect(source);
            } else {
                selected = Some(Some(Panel::Link));
            }
        }
        if nav_row(ui, foot, &HELP, false) {
            selected = Some(HELP.panel);
        }
        if let Some(destination) = selected {
            if let Some(panel) = destination {
                if self.panel != Some(panel) {
                    self.open(panel);
                }
            } else {
                self.leave_panel();
            }
        }
    }

    pub(super) fn gallery_controls(&mut self, ui: &Ui, layout: glass::Layout, colors: [Rgb; 2]) {
        let p = ui.painter();
        let [_, zoom, bar, power, ..] = layout.panes;
        let origin = layout.stage.min + vec2(28., 65.);
        let model = self.prefs.model;
        let name = self.prefs.names[model.index()].trim();
        let title = if name.is_empty() { model.title() } else { name };
        let mut size = 29.;
        while size > 14.
            && p.layout_no_wrap(title.to_owned(), bold(size), INK).size().x
                > zoom.left() - origin.x - 45.
        {
            size -= 1.;
        }
        let bounds = txt(p, origin, Align2::LEFT_CENTER, title, size, INK, true);
        let select = hit(
            ui,
            Rect::from_min_max(bounds.min - vec2(5., 4.), bounds.max + vec2(35., 4.)),
            "Choose console",
        );
        icon(
            p,
            bounds.right_center() + vec2(20., 1.),
            "chevron-down",
            19.,
            if select.hovered() { SKY } else { MUTED },
        );
        let pair = Rect::from_min_size(origin + vec2(-2., 20.), vec2(197., 31.));
        let pair_button = hit(ui, pair, "Joy-Con colors");
        for (i, color) in colors.into_iter().enumerate() {
            p.circle(
                pair.left_center() + vec2(10. + i as f32 * 16., 0.),
                6.,
                rgb(color),
                Stroke::new(1.0_f32, Color32::from_white_alpha(90)),
            );
        }
        let label = match (
            model,
            self.active_live().is_some_and(|l| l.colors.is_some()),
        ) {
            (_, true) => "Live Joy-Con colors",
            (Generation::Two, false) => "Joy-Con 2 colors",
            _ => "Joy-Con colors",
        };
        txt(
            p,
            pair.left_center() + vec2(42., 0.),
            Align2::LEFT_CENTER,
            label,
            13.5,
            if pair_button.hovered() { INK } else { MUTED },
            false,
        );
        let mut pick = select.clicked().then_some(Panel::Model);
        if pair_button.clicked() {
            pick = Some(Panel::Colors);
        }
        for (offset, symbol, title) in [
            (22., "minus", "Zoom out"),
            (101., "plus", "Zoom in"),
            (150., "maximize", "Expand gallery"),
        ] {
            let at = zoom.left_center() + vec2(offset, 0.);
            let r =
                hit(ui, Rect::from_center_size(at, Vec2::splat(36.)), title).on_hover_text(title);
            if r.hovered() {
                p.circle_filled(at, 16., Color32::from_white_alpha(24));
            }
            icon(p, at, symbol, 17., INK);
            if r.clicked() {
                match symbol {
                    "minus" => self.zoom = (self.zoom - 0.1).max(0.62),
                    "plus" => self.zoom = (self.zoom + 0.1).min(1.55),
                    _ => self.full = true,
                }
            }
        }
        txt(
            p,
            zoom.left_center() + vec2(61., 0.),
            Align2::CENTER_CENTER,
            format!("{:.0}%", self.zoom * 100.),
            13.,
            INK,
            true,
        );
        p.vline(
            zoom.left() + 124.,
            zoom.shrink(11.).y_range(),
            Stroke::new(1.0_f32, Color32::from_white_alpha(42)),
        );
        let display =
            hit(ui, power, "Toggle console display").on_hover_text("Toggle gallery screen");
        if display.hovered() {
            p.circle_filled(power.center(), 19., Color32::from_white_alpha(22));
        }
        icon(
            p,
            power.center(),
            "power",
            19.,
            if self.prefs.display { SKY } else { MUTED },
        );
        if display.clicked() {
            self.prefs.display = !self.prefs.display;
        }
        let step = (bar.width() - 16.) / 5.;
        for (i, (name, symbol)) in [
            ("Turn 90°", "rotate-cw"),
            ("Flip", "flip-horizontal-2"),
            if self.apart {
                ("Attach", "chevrons-right-left")
            } else {
                ("Detach", "chevrons-left-right")
            },
            ("Colors", "palette"),
            ("Reset", "rotate-ccw"),
        ]
        .into_iter()
        .enumerate()
        {
            let at = bar.center() + vec2((i as f32 - 2.) * step, 0.);
            if plain(ui, at, name, symbol) {
                match i {
                    0 => self.turn_quarter(),
                    1 => {
                        self.tilt = 0.04;
                        self.angle = if self.angle.cos() > 0. {
                            std::f32::consts::PI
                        } else {
                            0.
                        };
                    }
                    2 => self.apart = !self.apart,
                    3 => pick = Some(Panel::Colors),
                    _ => self.reset(),
                }
            }
        }
        #[cfg(not(target_os = "macos"))]
        if outline(
            ui,
            Rect::from_center_size(bar.center_bottom() + vec2(0., 28.), vec2(165., 36.)),
            "Studio controls",
            "sliders-horizontal",
        ) {
            pick = Some(Panel::Studio);
        }
        #[cfg(target_os = "macos")]
        txt(
            p,
            bar.center_bottom() + vec2(0., 27.),
            Align2::CENTER_CENTER,
            "Drag to rotate    ·    Scroll to zoom    ·    Double-click to center",
            12.5,
            MUTED,
            false,
        );
        if let Some(panel) = pick {
            self.open(panel);
        }
    }
}
