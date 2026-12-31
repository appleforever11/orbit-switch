// This file is compiled as part of tests only. It creates an egui UI context
// with a headless render device and no native window or control commands.
use super::*;
use anyhow::{Context as _, ensure};
use egui_wgpu::RenderState;
use std::path::Path;

fn surface(
    app: &mut App,
    gpu: &RenderState,
    size: [u32; 2],
    events: Vec<egui::Event>,
) -> anyhow::Result<image::RgbaImage> {
    let ctx = app.ui_ctx.clone();
    let [w, h] = size;
    let rect = Rect::from_min_size(Pos2::ZERO, vec2(w as f32, h as f32));
    let output = ctx.run(
        RawInput {
            screen_rect: Some(rect),
            events,
            ..Default::default()
        },
        |ctx| {
            app.shortcuts(ctx);
            CentralPanel::default()
                .frame(egui::Frame::NONE)
                .show(ctx, |ui| {
                    if let Some(t) = &mut app.tour {
                        let _ = t.show(ui, &mut app.studio, &mut app.eclipse);
                    } else {
                        app.eclipse_ui(ui, 1. / 60.)
                    }
                });
        },
    );
    let mut rr = gpu.renderer.write();
    for (id, delta) in &output.textures_delta.set {
        rr.update_texture(&gpu.device, &gpu.queue, *id, delta);
    }
    let last = ctx.tessellate(output.shapes, output.pixels_per_point);
    let device = &gpu.device;
    let mut cmd = device.create_command_encoder(&Default::default());
    let desc = egui_wgpu::ScreenDescriptor {
        size_in_pixels: size,
        pixels_per_point: 1.,
    };
    let extent = wgpu::Extent3d {
        width: w,
        height: h,
        depth_or_array_layers: 1,
    };
    let tex = device.create_texture(&wgpu::TextureDescriptor {
        label: None,
        size: extent,
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format: gpu.target_format,
        usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
        view_formats: &[],
    });
    let view = tex.create_view(&Default::default());
    let mut cmds = rr.update_buffers(device, &gpu.queue, &mut cmd, &last, &desc);
    {
        let mut pass = cmd
            .begin_render_pass(&wgpu::RenderPassDescriptor {
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: &view,
                    depth_slice: None,
                    resolve_target: None,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Clear(wgpu::Color::BLACK),
                        store: wgpu::StoreOp::Store,
                    },
                })],
                ..Default::default()
            })
            .forget_lifetime();
        rr.render(&mut pass, &last, &desc);
    }
    let stride = (w * 4).next_multiple_of(256);
    let buf = device.create_buffer(&wgpu::BufferDescriptor {
        label: None,
        size: stride as u64 * h as u64,
        usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
        mapped_at_creation: false,
    });
    cmd.copy_texture_to_buffer(
        tex.as_image_copy(),
        wgpu::TexelCopyBufferInfo {
            buffer: &buf,
            layout: wgpu::TexelCopyBufferLayout {
                bytes_per_row: Some(stride),
                ..Default::default()
            },
        },
        extent,
    );
    cmds.push(cmd.finish());
    gpu.queue.submit(cmds);
    for id in &output.textures_delta.free {
        rr.free_texture(id);
    }
    drop(rr);
    buf.slice(..).map_async(wgpu::MapMode::Read, |v| v.unwrap());
    device.poll(wgpu::PollType::wait_indefinitely())?;
    let bytes = buf.slice(..).get_mapped_range();
    let mut data = Vec::with_capacity((w * h * 4) as usize);
    for row in bytes.chunks_exact(stride as usize) {
        data.extend_from_slice(&row[..w as usize * 4]);
    }
    if matches!(
        gpu.target_format,
        wgpu::TextureFormat::Bgra8Unorm | wgpu::TextureFormat::Bgra8UnormSrgb
    ) {
        for b in data.chunks_exact_mut(4) {
            b.swap(0, 2);
        }
    }
    image::RgbaImage::from_raw(w, h, data).context("Offscreen dimensions")
}
fn image_file(im: &image::RgbaImage, root: &Path, name: &str) -> anyhow::Result<()> {
    im.save(root.join(format!("{name}.png")))?;
    let rgb = image::DynamicImage::ImageRgba8(im.clone())
        .thumbnail(1120, 1000)
        .to_rgb8();
    image::codecs::jpeg::JpegEncoder::new_with_quality(
        fs::File::create(root.join(format!("{name}.jpg")))?,
        62,
    )
    .encode_image(&rgb)?;
    Ok(())
}
fn init() -> anyhow::Result<(App, RenderState)> {
    ensure!(
        std::env::var("ORBIT_CAPTURE").as_deref() == Ok("headless"),
        "Headless checks only"
    );
    for key in [
        "ORBIT_VIEW",
        "ORBIT_LIVE_CAPTURE",
        "ORBIT_CLASSIC_UI",
        "ORBIT_STORE_ART",
        "ORBIT_STORAGE_FIXTURE",
    ] {
        ensure!(std::env::var_os(key).is_none(), "Unexpected environment");
    }
    let mut cc = eframe::CreationContext::_new_kittest(egui::Context::default());
    let rt = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()?;
    let instance = wgpu::Instance::new(&Default::default());
    let gpu = rt.block_on(RenderState::create(
        &Default::default(),
        &instance,
        None,
        Default::default(),
    ))?;
    cc.wgpu_render_state = Some(gpu.clone());
    let mut app = App::new(&cc);
    app.prefs.auto_mount = false;
    app.prefs.notifications = false;
    app.prefs.daily = false;
    app.prefs.reduced_motion = true;
    ensure!(
        app.eclipse.enabled && app.panel.is_none() && current_tab(app.panel) == TABS[0].0,
        "Console must open first"
    );
    Ok((app, gpu))
}
fn key(k: Key) -> Vec<egui::Event> {
    [true, false]
        .into_iter()
        .map(|pressed| egui::Event::Key {
            key: k,
            physical_key: Some(k),
            pressed,
            repeat: false,
            modifiers: Modifiers::NONE,
        })
        .collect()
}
#[test]
fn console_first_and_layout_bounds() {
    assert_eq!(TABS[0].1, "gamepad-2");
    assert_eq!(TABS[1].0, Some(Panel::CaptureStudio));
    for (w, h) in [(916., 650.), (1080., 720.), (1280., 816.), (1750., 860.)] {
        let r = bx(0., 0., w, h);
        let (header, body, dock) = grid(r);
        let (viewer, inspector) = sides(body);
        assert!(r.contains_rect(header) && r.contains_rect(body) && r.contains_rect(dock));
        assert!(!body.intersects(header) && !body.intersects(dock));
        assert!(
            body.contains_rect(viewer) && body.contains_rect(inspector) && viewer.width() > 580.
        );
    }
}
#[test]
#[ignore = "Requires an offscreen GPU and ORBIT_CAPTURE=headless"]
fn eclipse_offscreen_routes() -> anyhow::Result<()> {
    let (mut app, gpu) = init()?;
    let dir = tempfile::tempdir()?;
    let dest = std::env::var_os("ORBIT_ECLIPSE_TEST_OUTPUT")
        .map(PathBuf::from)
        .unwrap_or_else(|| dir.path().to_owned());
    fs::create_dir_all(&dest)?;
    for size in [[1280, 816], [916, 650]] {
        let name = if size[0] == 1280 { "full" } else { "small" };
        for (which, k) in [
            Key::Num1,
            Key::Num2,
            Key::Num3,
            Key::Num4,
            Key::Num5,
            Key::Num6,
            Key::Num7,
            Key::Num1,
        ]
        .into_iter()
        .enumerate()
        {
            app.process();
            let n = which % 7;
            let _ = surface(&mut app, &gpu, size, key(k))?;
            let im = surface(&mut app, &gpu, size, vec![])?;
            ensure!(app.panel == TABS[n].0, "Wrong tab for key {k:?}");
            image_file(&im, &dest, &format!("{name}-{n}"))?;
        }
    }
    app.eclipse_to(Some(Panel::Live));
    for label in ["stream", "pairing"] {
        if label == "stream" {
            app.eclipse.stream.init(&serde_json::Value::Null);
        } else {
            app.eclipse.stream.open = false;
        }
        app.eclipse.pairing.open = label == "pairing";
        let _ = surface(&mut app, &gpu, [1280, 816], vec![])?;
        image_file(&surface(&mut app, &gpu, [1280, 816], vec![])?, &dest, label)?;
        app.eclipse.stream.open = false;
        app.eclipse.pairing.open = false;
    }
    let prior = app.bench.eclipse_status().clone();
    let sample = json!({"token":"offline","wifi_host":"192.168.1.5","wifi_full":true,"wifi_files":true,"wifi_duplex":true,"native_touch":true,"revision":5,"connected":true,"fresh":true,"local_capable":true,
        "network":{"history":[[15,0],[22,2],[31,0],[24,1],[17,0]],"v3":true,"rtt":17,"signal":-51,"decode":4,"frames":180,"skips":3,"preset":1,"effective":1},
        "studio":{"size":[1280,720],"fps":60,"wifi_mbps":9.2,"game_audio":{"receiving":true,"peak":19521}}});
    for (label, size) in [
        ("wireless-files", [1280, 816]),
        ("wireless-queue", [916, 650]),
        ("wireless-health", [1280, 816]),
        ("wireless-health-compact", [916, 650]),
    ] {
        let health = label.contains("health");
        app.prefs.reduced_motion = size[0] == 916;
        app.panel = Some(if health { Panel::Live } else { Panel::Transfer });
        app.bench
            .set_fixture(sample.clone(), label == "wireless-queue");
        if health {
            app.eclipse.stream.init(&sample);
        }
        let _ = surface(&mut app, &gpu, size, vec![])?;
        image_file(&surface(&mut app, &gpu, size, vec![])?, &dest, label)?;
        app.eclipse.stream.open = false;
    }
    app.bench.set_fixture(prior, false);
    app.eclipse.control.practice = true;
    app.eclipse.control.ready = true;
    app.eclipse.control.overlay = true;
    let _ = surface(&mut app, &gpu, [1280, 816], vec![])?;
    image_file(
        &surface(&mut app, &gpu, [1280, 816], vec![])?,
        &dest,
        "control-test",
    )?;
    app.eclipse_to(None);
    app.prefs.reduced_motion = false;
    let im = surface(&mut app, &gpu, [1280, 816], vec![])?;
    image_file(&im, &dest, "gallery")?;
    app.prefs.reduced_motion = true;
    app.full = true;
    for (yaw, tilt, name) in [
        (0., 0.145, "front"),
        (-0.47, -0.16, "perspective"),
        (2.62, -0.65, "shoulder-angle"),
    ] {
        app.angle = yaw;
        app.tilt = tilt;
        app.eclipse.goal = None;
        image_file(&surface(&mut app, &gpu, [2000, 1170], vec![])?, &dest, name)?;
    }
    app.pose(2);
    image_file(
        &surface(&mut app, &gpu, [1792, 1050], vec![])?,
        &dest,
        "rear",
    )?;
    app.angle = 2.72;
    app.tilt = 0.20;
    image_file(
        &surface(&mut app, &gpu, [1792, 1050], vec![])?,
        &dest,
        "rear-angle",
    )?;
    // Large rear views make the shoulder silhouette and release clearance inspectable.
    for (angle, tilt, label) in [
        (std::f32::consts::PI, -0.17, "shoulders"),
        (2.49, -0.40, "shoulder-profile"),
    ] {
        app.angle = angle;
        app.tilt = tilt;
        app.eclipse.goal = None;
        image_file(
            &surface(&mut app, &gpu, [3200, 1800], vec![])?,
            &dest,
            label,
        )?;
    }
    app.angle = std::f32::consts::PI;
    app.tilt = -0.145;
    app.eclipse.goal = None;
    app.zoom = 5.7;
    app.studio.detail_center = Some([-116., 39.]);
    let release = surface(&mut app, &gpu, [1500, 1100], vec![])?;
    image_file(
        &image::imageops::crop_imm(&release, 130, 154, 1240, 800).to_image(),
        &dest,
        "joy-release",
    )?;
    app.studio.detail_center = None;
    app.zoom = 1.;
    app.angle = 2.93;
    app.tilt = 0.72;
    image_file(
        &surface(&mut app, &gpu, [3000, 1660], vec![])?,
        &dest,
        "joy-bottom",
    )?;
    app.angle = 2.89;
    app.tilt = -0.52;
    image_file(
        &surface(&mut app, &gpu, [3200, 1800], vec![])?,
        &dest,
        "top-roll",
    )?;
    app.angle = std::f32::consts::PI;
    app.tilt = -0.94;
    image_file(
        &surface(&mut app, &gpu, [2400, 1350], vec![])?,
        &dest,
        "top-deck",
    )?;
    app.angle = 0.;
    app.tilt = 1.56;
    image_file(
        &surface(&mut app, &gpu, [4096, 1820], vec![])?,
        &dest,
        "keys",
    )?;
    // Center the test camera on the projected position of each detail.
    for (name, center, tilt, mag) in [
        ("rocker", -73.0, 1.75_f32, 8.4),
        ("connector", 38.5, 1.96, 9.9),
        ("connector-top", 38.5, 1.74, 9.9),
    ] {
        app.tilt = tilt;
        app.zoom = mag;
        let pitch = tilt - 0.145;
        let w = 1. - 58. * pitch.sin() / 875.;
        app.studio.detail_center = Some([center / w, 58. * pitch.cos() / w]);
        let detail = surface(&mut app, &gpu, [1780, 820], vec![])?;
        let area = image::imageops::crop_imm(&detail, 116, 166, 1548, 515).to_image();
        image_file(&area, &dest, name)?;
    }
    app.studio.detail_center = None;
    app.pose(3);
    image_file(
        &surface(&mut app, &gpu, [1280, 816], vec![])?,
        &dest,
        "detached",
    )?;
    for (side, label) in [(-1., "left"), (1., "right")] {
        for (spread, view) in [(true, "rail"), (false, "face")] {
            app.apart = spread;
            app.angle = 0.;
            app.tilt = 0.145;
            app.eclipse.goal = None;
            app.zoom = if spread { 3.41 } else { 2.88 };
            app.studio.detail_center = Some([side * if spread { 144. } else { 116. }, 0.]);
            let shot = surface(&mut app, &gpu, [1400, 1900], vec![])?;
            let area = image::imageops::crop_imm(&shot, 318, 135, 764, 1670).to_image();
            image_file(&area, &dest, &format!("joy-{label}-{view}"))?;
        }
        app.tilt = std::f32::consts::FRAC_PI_2 + 0.145;
        app.studio.detail_center = Some([side * 124.8, 6.]);
        app.zoom = 5.8;
        let shot = surface(&mut app, &gpu, [1440, 900], vec![])?;
        let area = image::imageops::crop_imm(&shot, 60, 158, 1320, 636).to_image();
        image_file(&area, &dest, &format!("joy-{label}-top"))?;
        app.tilt = 0.145 - 1.06;
        app.zoom = 2.45;
        app.studio.detail_center = Some([side * 117., 6.]);
        let shot = surface(&mut app, &gpu, [1440, 1120], vec![])?;
        let area = image::imageops::crop_imm(&shot, 327, 165, 786, 860).to_image();
        image_file(&area, &dest, &format!("joy-{label}-low"))?;
    }
    app.studio.detail_center = None;
    app.pose(1);
    app.full = false;
    for sheet in [
        Sheet::Tools,
        Sheet::Access,
        Sheet::Quality,
        Sheet::Replay,
        Sheet::Stop,
    ] {
        app.eclipse.sheet = Some(sheet);
        for _ in 0..3 {
            let _ = surface(&mut app, &gpu, [916, 650], vec![])?;
            thread::sleep(Duration::from_millis(65));
        }
        image_file(
            &surface(&mut app, &gpu, [916, 650], vec![])?,
            &dest,
            &format!("modal-{sheet:?}"),
        )?;
        app.eclipse.sheet = None;
    }
    for (demo, count) in [(false, 5), (true, 7)] {
        for i in 0..count {
            let mut t = tour::Tour::new(true, demo);
            if demo {
                t.tab = i;
            } else {
                t.step = i;
            }
            app.tour = Some(t);
            let label = if demo { "demo" } else { "intro" };
            for size in [[916, 650], [1280, 816]] {
                let _ = surface(&mut app, &gpu, size, vec![])?;
                let im = surface(&mut app, &gpu, size, vec![])?;
                image_file(&im, &dest, &format!("{label}-{i}-{}", size[0]))?;
            }
        }
    }
    app.tour = None;
    app.full = true;
    app.apart = false;
    app.eclipse.goal = None;
    app.studio.isolate_right();
    app.angle = std::f32::consts::FRAC_PI_2;
    app.tilt = 0.;
    app.zoom = 7.2;
    app.studio.detail_center = Some([-1.4, 18.0]);
    let side = surface(&mut app, &gpu, [1740, 1630], vec![])?;
    image_file(
        &image::imageops::crop_imm(&side, 230, 175, 1280, 1370).to_image(),
        &dest,
        "joy-side",
    )?;
    Ok(())
}
