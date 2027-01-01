//! Render Orbit's launch cover with the same meshes, shader and fonts as the app.
//! cargo run --locked --release --example cover [output.png]
#[path = "../src/decals.rs"]
mod decals;
#[path = "../src/icons.rs"]
mod icons;
#[allow(dead_code)]
#[path = "../src"]
mod shared {
    pub mod model;
}
use shared::model;
#[allow(dead_code)]
#[path = "../src/render.rs"]
mod render;
#[allow(dead_code)]
#[path = "../src/ui.rs"]
mod ui;

use eframe::egui::*;
use render::{DEFAULT_COLORS, Studio, View};
use std::path::PathBuf;

struct Cover {
    renderer: Studio,
    logo: TextureHandle,
    output: PathBuf,
    frame: usize,
}

impl eframe::App for Cover {
    fn update(&mut self, ctx: &Context, _: &mut eframe::Frame) {
        let screen = ctx.content_rect();
        let s = (screen.width() / 1280.).min(screen.height() / 640.);
        let at = |x: f32, y: f32| screen.center() + vec2(x - 640., y - 320.) * s;
        let p = ctx.layer_painter(LayerId::background());
        p.rect_filled(screen, 0, ui::BG);
        let surface = Rect::from_min_max(at(388., 0.), at(1280., 640.));
        let view = View {
            model: model::Generation::Two,
            yaw: -0.415,
            tilt: -0.035,
            zoom: 1.075,
            gap: 0.,
            colors: DEFAULT_COLORS[1],
            buttons: None,
            lighting: 3,
            display: true,
            lid: false,
            expanded: true,
            inset: 0.,
            native: false,
            panes: [[0.; 4]; 6],
        };
        let id = self
            .renderer
            .draw(surface.size(), ctx.pixels_per_point(), &view);
        let uv = Rect::from_min_max(Pos2::ZERO, pos2(1., 1.));
        p.image(id, surface, uv, Color32::WHITE);
        p.image(
            self.logo.id(),
            Rect::from_center_size(at(123., 208.), Vec2::splat(126. * s)),
            uv,
            Color32::WHITE,
        );
        let label = |x, y, text: &str, size: f32, c, strong| {
            ui::txt(&p, at(x, y), Align2::LEFT_CENTER, text, size * s, c, strong)
        };
        label(196., 208., "Orbit", 76., ui::INK, true);
        label(69., 319., "Switch & Switch 2", 36., ui::INK, true);
        label(
            70.,
            369.,
            "3D gallery and USB transfers",
            24.,
            ui::MUTED,
            false,
        );
        p.line_segment([at(71., 423.), at(384., 423.)], Stroke::new(s, ui::LINE));
        p.circle_filled(at(77., 465.), 5.5 * s, ui::SKY);
        label(94., 465., "macOS", 21., ui::INK, true);
        p.circle_filled(at(208., 465.), 5.5 * s, ui::CORAL);
        label(225., 465., "Linux", 21., ui::INK, true);
        self.frame += 1;
        if self.frame == 7 {
            ctx.send_viewport_cmd(ViewportCommand::Screenshot(Default::default()));
        }
        let img = ctx.input(|i| {
            i.events.iter().find_map(|ev| match ev {
                Event::Screenshot { image, .. } => Some(image.clone()),
                _ => None,
            })
        });
        if let Some(img) = img {
            let rgba: Vec<_> = img.pixels.iter().flat_map(|c| c.to_array()).collect();
            image::save_buffer(
                &self.output,
                &rgba,
                img.width() as u32,
                img.height() as u32,
                image::ColorType::Rgba8,
            )
            .expect("save the cover");
            ctx.send_viewport_cmd(ViewportCommand::Close);
        }
        ctx.request_repaint();
    }
}

fn main() -> eframe::Result {
    let output = std::env::args_os()
        .nth(1)
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("Orbit-cover.png"));
    let options = eframe::NativeOptions {
        viewport: ViewportBuilder::default()
            .with_inner_size([1280., 640.])
            .with_resizable(false),
        centered: true,
        ..Default::default()
    };
    eframe::run_native(
        "Orbit cover",
        options,
        Box::new(|cc| {
            ui::set_style(&cc.egui_ctx);
            let mark = image::load_from_memory(include_bytes!("../assets/Orbit.png"))?.to_rgba8();
            let logo = cc.egui_ctx.load_texture(
                "mark",
                ColorImage::from_rgba_unmultiplied(
                    [mark.width() as usize, mark.height() as usize],
                    &mark,
                ),
                TextureOptions::LINEAR,
            );
            Ok(Box::new(Cover {
                renderer: Studio::new(cc.wgpu_render_state.clone().expect("GPU renderer")),
                logo,
                output,
                frame: 0,
            }))
        }),
    )
}
