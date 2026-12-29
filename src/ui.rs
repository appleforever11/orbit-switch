use crate::icons::glyph;
use eframe::egui::*;
pub const BG: Color32 = Color32::from_rgb(17, 22, 31);
pub const CARD: Color32 = Color32::from_rgb(39, 48, 62);
pub const SOFT: Color32 = Color32::from_rgb(31, 39, 52);
pub const INK: Color32 = Color32::from_rgb(244, 245, 247);
pub const MUTED: Color32 = Color32::from_rgb(178, 191, 211);
pub const LINE: Color32 = Color32::from_rgb(63, 76, 94);
pub const OK: Color32 = Color32::from_rgb(102, 222, 169);
pub const SKY: Color32 = Color32::from_rgb(108, 209, 255);
pub const CORAL: Color32 = Color32::from_rgb(255, 134, 103);
pub fn set_style(ctx: &Context) {
    let mut fonts = FontDefinitions::default();
    for (name, data) in [
        (
            "Inter",
            include_bytes!("../assets/Inter-Regular.ttf").as_slice(),
        ),
        (
            "Bold",
            include_bytes!("../assets/Inter-SemiBold.ttf").as_slice(),
        ),
        ("Symbol", include_bytes!("../assets/lucide.ttf").as_slice()),
    ] {
        fonts
            .font_data
            .insert(name.into(), FontData::from_static(data).into());
        if name == "Inter" {
            fonts
                .families
                .get_mut(&FontFamily::Proportional)
                .unwrap()
                .insert(0, name.into());
        } else {
            fonts.families.insert(
                FontFamily::Name(name.into()),
                vec![name.into(), "Inter".into()],
            );
        }
    }
    ctx.set_fonts(fonts);
    ctx.set_visuals(Visuals::dark());
    ctx.style_mut(|s| {
        s.text_styles
            .insert(TextStyle::Body, FontId::proportional(14.));
        s.text_styles.insert(TextStyle::Heading, bold(22.));
        s.text_styles.insert(TextStyle::Button, bold(14.));
        s.spacing.item_spacing = vec2(9., 10.);
        s.spacing.button_padding = vec2(11., 7.);
        s.spacing.interact_size.y = 26.;
        s.visuals.widgets.hovered.weak_bg_fill = Color32::from_rgb(56, 75, 98);
        s.visuals.widgets.active.weak_bg_fill = Color32::from_rgb(54, 86, 115);
        s.visuals.extreme_bg_color = BG;
        s.visuals.faint_bg_color = Color32::from_white_alpha(6);
        s.visuals.window_fill = Color32::from_rgb(31, 33, 36);
        s.visuals.override_text_color = Some(INK);
        s.visuals.widgets.inactive.weak_bg_fill = Color32::from_rgb(47, 58, 75);
        s.visuals.widgets.inactive.bg_stroke = Stroke::new(1.0_f32, LINE);
        s.visuals.widgets.inactive.corner_radius = 9.into();
        s.visuals.widgets.hovered.corner_radius = 9.into();
        s.visuals.widgets.active.corner_radius = 9.into();
        s.visuals.selection.bg_fill = Color32::from_rgb(40, 94, 135);
        s.visuals.window_corner_radius = 18.into();
        s.visuals.hyperlink_color = SKY;
    });
}
pub fn bold(size: f32) -> FontId {
    FontId::new(size, FontFamily::Name("Bold".into()))
}
pub fn txt(
    p: &Painter,
    at: Pos2,
    align: Align2,
    t: impl ToString,
    size: f32,
    color: Color32,
    strong: bool,
) -> Rect {
    p.text(
        at,
        align,
        t,
        if strong {
            bold(size)
        } else {
            FontId::proportional(size)
        },
        color,
    )
}
pub fn icon(p: &Painter, at: Pos2, s: &str, size: f32, color: Color32) {
    p.text(
        at,
        Align2::CENTER_CENTER,
        glyph(s),
        FontId::new(size, FontFamily::Name("Symbol".into())),
        color,
    );
}
pub fn hit(ui: &Ui, rect: Rect, name: &str) -> Response {
    let r = ui
        .interact(rect, ui.make_persistent_id(name), Sense::click())
        .on_hover_cursor(CursorIcon::PointingHand);
    r.widget_info(|| WidgetInfo::labeled(WidgetType::Button, true, name));
    if r.clicked() {
        // The scene is drawn before its controls and otherwise sleeps at rest.
        ui.ctx().request_repaint();
    }
    if r.has_focus() {
        ui.painter().rect_stroke(
            rect.expand(2.),
            11,
            Stroke::new(1.5_f32, SKY),
            StrokeKind::Outside,
        );
    }
    r
}
pub fn command(ui: &Ui, rect: Rect, sym: &str, title: &str, info: &str) -> bool {
    let p = ui.painter();
    let r = hit(ui, rect, title);
    if r.hovered() || r.is_pointer_button_down_on() {
        p.rect_filled(
            rect,
            18,
            Color32::from_white_alpha(if r.is_pointer_button_down_on() {
                40
            } else {
                23
            }),
        );
    }
    let tint = match sym {
        "arrow-left-right" => SKY,
        "images" => Color32::from_rgb(175, 169, 255),
        "layout-grid" => CORAL,
        "archive" => OK,
        _ => Color32::from_rgb(194, 206, 226),
    };
    let compact = rect.height() < 46.;
    let center = pos2(rect.left() + 34., rect.center().y);
    p.circle_filled(
        center,
        if compact { 15. } else { 19. },
        tint.gamma_multiply(if r.hovered() { 0.25 } else { 0.14 }),
    );
    icon(p, center, sym, 21., tint);
    txt(
        p,
        pos2(
            rect.left() + 67.,
            rect.center().y - if compact { 0. } else { 11. },
        ),
        Align2::LEFT_CENTER,
        title,
        17.,
        INK,
        true,
    );
    if !compact {
        txt(
            p,
            pos2(rect.left() + 67., rect.center().y + 12.),
            Align2::LEFT_CENTER,
            info,
            13.,
            MUTED,
            false,
        );
    }
    icon(
        p,
        pos2(rect.right() - 22., rect.center().y),
        "chevron-right",
        17.,
        Color32::from_white_alpha(148),
    );
    r.clicked()
}
pub fn plain(ui: &Ui, at: Pos2, label: &str, sym: &str) -> bool {
    let r = hit(ui, Rect::from_center_size(at, vec2(98., 64.)), label);
    if r.hovered() {
        ui.painter()
            .rect_filled(r.rect, 27, Color32::from_white_alpha(22));
    }
    let col = if r.hovered() {
        INK
    } else {
        Color32::from_gray(236)
    };
    icon(ui.painter(), at - vec2(0., 11.), sym, 24., col);
    txt(
        ui.painter(),
        at + vec2(0., 17.),
        Align2::CENTER_CENTER,
        label,
        13.,
        col,
        true,
    );
    r.clicked()
}
pub fn outline(ui: &Ui, rect: Rect, title: &str, sym: &str) -> bool {
    let r = hit(ui, rect, title);
    let p = ui.painter();
    if r.hovered() {
        p.rect_filled(rect, 19, Color32::from_white_alpha(27));
    }
    if title == "Exit gallery" {
        p.rect_filled(rect, 19, SOFT);
    }
    let c = rect.center();
    icon(p, pos2(rect.left() + 20., c.y), sym, 16., MUTED);
    txt(
        p,
        c + vec2(10., 0.),
        Align2::CENTER_CENTER,
        title,
        13.,
        if r.hovered() { INK } else { MUTED },
        true,
    );
    r.clicked()
}
pub fn note(ui: &mut Ui, t: impl Into<String>) {
    ui.label(RichText::new(t).color(MUTED).size(14.));
}
#[cfg(not(target_os = "macos"))]
pub fn switch_row(ui: &mut Ui, label: &str, value: &mut bool) {
    let (_, rect) = ui.allocate_space(vec2(ui.available_width(), 32.));
    let mut response = hit(ui, rect, label);
    if response.clicked() {
        *value = !*value;
        response.mark_changed();
    }
    response.widget_info(|| WidgetInfo::selected(WidgetType::Checkbox, true, *value, label));
    let p = ui.painter();
    txt(
        p,
        rect.left_center(),
        Align2::LEFT_CENTER,
        label,
        15.,
        INK,
        false,
    );
    let center = rect.right_center() - vec2(23., 0.);
    let track = Rect::from_center_size(center, vec2(44., 25.));
    let fraction = ui.ctx().animate_bool(response.id, *value);
    let fill = Color32::from_gray(if response.hovered() { 106 } else { 81 })
        .lerp_to_gamma(Color32::from_rgb(43, 176, 109), fraction);
    p.rect_filled(track, 13, fill);
    p.circle_filled(
        center + vec2(19. * (fraction - 0.5), 0.),
        10.,
        Color32::WHITE,
    );
}
pub fn image_button(ui: &mut Ui, sym: &str, title: &str) -> bool {
    let r = ui
        .button(RichText::new(glyph(sym)).font(FontId::new(16., FontFamily::Name("Symbol".into()))))
        .on_hover_text(title);
    r.widget_info(|| WidgetInfo::labeled(WidgetType::Button, true, title));
    r.clicked()
}
pub fn rgb(col: [u8; 3]) -> Color32 {
    Color32::from_rgb(col[0], col[1], col[2])
}
pub fn hex(c: [u8; 3]) -> String {
    format!("#{:02X}{:02X}{:02X}", c[0], c[1], c[2])
}
