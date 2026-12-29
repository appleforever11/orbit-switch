//! Exercise the real Homebrew workspace and click its egui controls without
//! opening a native window, probing USB or using any personal settings.
use super::workflow_tests::Fixture;
use super::*;
use crate::library::manage;

fn frame(app: &mut App, width: f32, events: Vec<EventInput>) -> Vec<(String, Rect)> {
    let ctx = app.ui_ctx.clone();
    let rect = Rect::from_min_size(Pos2::ZERO, vec2(width, 720.));
    let out = ctx.run(
        RawInput {
            screen_rect: Some(rect),
            events,
            ..Default::default()
        },
        |ctx| {
            CentralPanel::default().show(ctx, |ui| {
                app.workspace(ui, glass::Layout::new(rect, false, true), Panel::Apps);
            });
        },
    );
    out.shapes
        .into_iter()
        .filter_map(|clipped| {
            let Shape::Text(t) = clipped.shape else {
                return None;
            };
            let bounds = t.visual_bounding_rect();
            clipped
                .clip_rect
                .intersects(bounds)
                .then(|| (t.galley.text().to_string(), bounds))
        })
        .collect()
}
use eframe::egui::Event as EventInput;
fn click(app: &mut App, label: &str) {
    frame(app, 1024., vec![]);
    let labels = frame(app, 1024., vec![]);
    let pos = labels
        .iter()
        .find(|(t, _)| t == label)
        .unwrap_or_else(|| panic!("Missing {label} in {labels:?}"))
        .1
        .center();
    for pressed in [true, false] {
        frame(
            app,
            1024.,
            vec![
                EventInput::PointerMoved(pos),
                EventInput::PointerButton {
                    pos,
                    button: PointerButton::Primary,
                    pressed,
                    modifiers: Modifiers::NONE,
                },
            ],
        );
    }
}
fn finish(app: &mut App) {
    let start = Instant::now();
    while app.browser.busy {
        assert!(
            start.elapsed() < Duration::from_secs(8),
            "{}",
            app.browser.status
        );
        thread::sleep(Duration::from_millis(5));
        app.process();
    }
}
// The primary action must fit in the compact window. Click it once and run
// the actual worker through verification and the automatic inventory rescan.
fn single_update(app: &mut App) {
    assert_eq!(app.update_count(), 1);
    for width in [800., 1024., 1200.] {
        frame(app, width, vec![]);
        let labels = frame(app, width, vec![]);
        let buttons: Vec<_> = labels.iter().filter(|(s, _)| s == "Update").collect();
        assert_eq!(buttons.len(), 1, "{width} px: {labels:?}");
        let bounds = buttons[0].1;
        assert!(
            bounds.left() >= 0.
                && bounds.top() >= 0.
                && bounds.right() <= width
                && bounds.bottom() <= 720.,
            "{width} px: {bounds:?}"
        );
        assert!(
            !labels.iter().any(|(s, _)| matches!(
                s.as_str(),
                "Update all (1)" | "Queue for install" | "Keep backups" | "Check for updates"
            )),
            "{labels:?}"
        );
    }
    click(app, "Update");
    assert!(app.homebrew_busy() && app.browser.waiting.is_none());
    finish(app);
    assert!(
        app.browser.waiting.is_none() && app.browser.verification.is_none(),
        "{}",
        app.browser.status
    );
    assert!(app.quick_ready(), "{}", app.browser.status);
    assert_eq!(app.update_count(), 0);
    assert!(app.store.receipt.is_some(), "{}", app.store.message);
    assert!(!frame(app, 1024., vec![]).iter().any(|(s, _)| s == "Update"));
}

fn assert_backup(path: &str, original: &[u8]) -> anyhow::Result<()> {
    let saved = manage::history(&manage::vault())?
        .into_iter()
        .any(|b| b.path == path && fs::read(b.file).is_ok_and(|data| data == original));
    assert!(saved, "Missing original backup for {path}");
    Ok(())
}

// Optional offline replay. The fixture directory is read-only. The synthetic
// catalog package already has offline_only set, even if the ZIP disappears.
fn sphaira_replay(
    app: &mut App,
    fixture: &std::path::Path,
    mut pkg: Package,
) -> anyhow::Result<()> {
    let before = fixture.join("before/sphaira.nro");
    let archive = fixture.join("sphaira.zip");
    let readback = fixture.join("readback.nro");
    assert_eq!(
        manage::digest(&before)?,
        "7270bc52e760089c49d5cf430c035a0283c4e281dd44edcd26806809e42916f2"
    );
    assert_eq!(
        manage::digest(&readback)?,
        "6ef9e0e50d00a1fd333b953d957479c47e14297b72b6d9031aaaa35afd412319"
    );
    pkg.asset.sha256 = manage::digest(&archive)?;
    assert_eq!(
        pkg.asset.sha256,
        "3e734d4fee9e2af944005b5334a04bf3594c8e080993a155ef7d2f6820a5232f"
    );
    pkg.asset.size = archive.metadata()?.len();
    pkg.version = "1.1.7".into();
    pkg.asset.release_tag = pkg.version.clone();
    pkg.executable_sha256 = None;
    fs::copy(archive, homebrew::cache().join(&pkg.asset.sha256))?;
    let card = tempfile::tempdir()?;
    let nro = card.path().join("switch/sphaira/sphaira.nro");
    let plugin = card.path().join("config/sphaira/plugins/video.plugin");
    fs::create_dir_all(nro.parent().unwrap())?;
    fs::create_dir_all(plugin.parent().unwrap())?;
    fs::copy(&before, &nro)?;
    fs::write(&plugin, b"keep this plugin")?;
    app.browser.catalog = Some(Ok(vec![pkg.clone()]));
    app.connect(Source::Local(card.path().to_owned()));
    finish(app);
    assert_eq!(app.installed()[0].version, "1.1.6");
    app.store.detail = Some(pkg.id().into());
    single_update(app);
    assert_eq!(fs::read(&nro)?, fs::read(&readback)?);
    assert_eq!(fs::read(&plugin)?, b"keep this plugin");
    assert_backup("/switch/sphaira/sphaira.nro", &fs::read(&before)?)?;
    assert_eq!(app.installed()[0].version, "1.1.7");
    assert!(
        frame(app, 1024., vec![])
            .iter()
            .any(|(s, _)| s == "Up to date")
    );
    println!(
        "Offline Sphaira 1.1.6 → 1.1.7: one click in app details, exact NRO and original backup, plugin unchanged."
    );
    Ok(())
}
#[test]
#[ignore = "requires a graphics adapter and ORBIT_CAPTURE=headless"]
fn headless_install_update_and_retry() -> anyhow::Result<()> {
    assert_eq!(std::env::var("ORBIT_CAPTURE").as_deref(), Ok("headless"));
    for k in [
        "ORBIT_LIVE_CAPTURE",
        "ORBIT_VIEW",
        "ORBIT_STORAGE_FIXTURE",
        "ORBIT_STORE_ART",
    ] {
        assert!(std::env::var_os(k).is_none());
    }
    let mut cc = eframe::CreationContext::_new_kittest(Context::default());
    let rt = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()?;
    let instance = wgpu::Instance::new(&Default::default());
    cc.wgpu_render_state = Some(rt.block_on(egui_wgpu::RenderState::create(
        &Default::default(),
        &instance,
        None,
        Default::default(),
    ))?);
    let mut app = App::new(&cc);
    let mut f = Fixture::new("2.8.1")?;
    app.prefs.model = Generation::Two;
    app.prefs.notifications = false;
    app.prefs.auto_mount = false;
    app.store.saved_error = false;
    app.browser.catalog = Some(Ok(f.packages.clone()));
    app.open(Panel::Apps);
    app.store.detail = Some("akira".into());
    let offline = frame(&mut app, 1024., vec![]);
    assert!(offline.iter().any(|(s, _)| s == "Open microSD…"));
    assert!(
        !offline
            .iter()
            .any(|(s, _)| s == "Install…" || s.contains("Queue for install"))
    );
    app.connect(Source::Local(f.card.path().to_owned()));
    finish(&mut app);
    assert!(app.quick_ready(), "{}", app.browser.status);
    click(&mut app, "Install…");
    assert!(app.browser.waiting.is_some());
    click(&mut app, "Cancel");
    assert_eq!(app.store.detail.as_deref(), Some("akira"));
    assert!(!app.store.manage && f.scan()?.1.is_empty());
    click(&mut app, "Install…");
    click(&mut app, "Install");
    assert!(app.homebrew_busy());
    let progress = frame(&mut app, 1024., vec![]);
    assert!(
        progress.iter().any(|(s, _)| s.contains("Installing Akira")),
        "{progress:?}"
    );
    finish(&mut app);
    assert_eq!(f.scan()?.1.len(), 1);
    assert!(
        app.store
            .receipt
            .as_ref()
            .is_some_and(|r| r.contains("Verified"))
    );
    assert!(app.browser.verification.is_none());
    assert!(app.store.data.queue.is_empty());
    f.release("2.8.2")?;
    app.browser.catalog = Some(Ok(f.packages.clone()));
    app.run(Task::Inventory(vec![]));
    finish(&mut app);
    assert_eq!(app.update_count(), 1);
    click(&mut app, "Updates  1");
    assert_eq!(app.store.page, Page::Updates);
    let old_akira = f.scan()?.1.remove(0);
    let original = fs::read(f.card.path().join(old_akira.path.trim_start_matches('/')))?;
    single_update(&mut app);
    assert_eq!(f.scan()?.1[0].version, "2.8.2");
    assert_backup(&old_akira.path, &original)?;
    assert_eq!(app.store.page, Page::Updates);
    f.old_apps()?;
    app.run(Task::Inventory(vec![]));
    finish(&mut app);
    // Two installed copies of Akira are ambiguous. Keep just the original install.
    std::fs::remove_file(f.card.path().join("switch/akira.nro"))?;
    app.run(Task::Inventory(vec![]));
    finish(&mut app);
    f.release("2.8.3")?;
    app.browser.catalog = Some(Ok(f.packages.clone()));
    app.run(Task::Inventory(vec![]));
    finish(&mut app);
    assert_eq!(app.update_count(), 2);
    click(&mut app, "Update all (2)");
    assert!(app.homebrew_busy());
    finish(&mut app);
    assert_eq!(app.update_count(), 0);
    assert!(
        app.store
            .receipt
            .as_ref()
            .is_some_and(|s| s.contains("2 apps updated and verified"))
    );
    assert!(f.scan()?.1.iter().all(|a| a.version == "2.8.3"));
    f.add_archive()?;
    app.browser.catalog = Some(Ok(f.packages.clone()));
    app.run(Task::Inventory(vec![]));
    finish(&mut app);
    assert_eq!(app.update_count(), 1);
    let zip = f.packages.iter().find(|p| p.id() == "sphaira").unwrap();
    app.store
        .data
        .queue
        .insert(zip.id().into(), zip.asset.sha256.clone());
    app.check_saved_archives();
    let start = Instant::now();
    while app.store.checking_downloads {
        assert!(start.elapsed() < Duration::from_secs(8));
        thread::sleep(Duration::from_millis(5));
        app.process();
    }
    assert!(
        app.browser
            .catalog
            .as_ref()
            .unwrap()
            .as_ref()
            .unwrap()
            .iter()
            .any(|p| p.id() == "sphaira" && p.executable_sha256.is_some())
    );
    assert_eq!(app.update_count(), 1);
    let original = fs::read(f.card.path().join("switch/sphaira/sphaira.nro"))?;
    single_update(&mut app);
    assert_backup("/switch/sphaira/sphaira.nro", &original)?;
    assert!(!f.card.path().join("config/sphaira/example.txt").exists());
    assert!(
        f.scan()?
            .1
            .iter()
            .any(|a| a.title == "Sphaira" && a.version == "2.8.4")
    );
    assert!(app.store.data.queue.is_empty());
    // The original row still has the metadata from before ZIP verification.
    assert_eq!(app.offer(zip), actions::Offer::Current);
    app.store.detail = Some(zip.id().into());
    let updated = frame(&mut app, 1024., vec![]);
    assert!(
        updated.iter().any(|(t, _)| t == "Up to date"),
        "{updated:?}"
    );
    app.store.detail = None;
    // Simulate a feed failure and require another successful card scan.
    app.tx
        .send(Message::Catalog(Err("Fixture offline".into())))
        .unwrap();
    app.process();
    assert!(app.browser.busy && !app.quick_ready());
    finish(&mut app);
    assert!(app.quick_ready());
    assert_eq!(app.store.status, "Offline catalog");
    click(&mut app, "Downloads");
    // A card lost after a successful write must never enable another write.
    let root = f.card.path();
    std::fs::remove_dir_all(root)?;
    click(&mut app, "Rescan");
    finish(&mut app);
    assert!(!app.quick_ready() && app.live().is_none());
    let labels = frame(&mut app, 1024., vec![]);
    assert!(labels.iter().any(|(t, _)| t == "Retry scan"), "{labels:?}");
    if let Some(fixture) = std::env::var_os("ORBIT_SPHAIRA_FIXTURE") {
        sphaira_replay(&mut app, std::path::Path::new(&fixture), zip.clone())?;
    }
    Ok(())
}
