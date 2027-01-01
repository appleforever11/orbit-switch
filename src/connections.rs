//! The connection page, source chooser and disconnected states share the same
//! device list, model selection, and file-operation guards.
use super::*;
use crate::panels::{brief, companion_install, primary};
use rfd::FileDialog;

fn heading(ui: &mut Ui, symbol: &str, title: &str, accent: Color32) {
    ui.horizontal(|ui| {
        let (tile, _) = ui.allocate_exact_size(vec2(36., 36.), Sense::hover());
        ui.painter()
            .rect_filled(tile, 11, accent.gamma_multiply(0.15));
        icon(ui.painter(), tile.center(), symbol, 20., accent);
        ui.label(RichText::new(title).font(bold(17.)));
    });
}

fn section(ui: &mut Ui, add: impl FnOnce(&mut Ui)) {
    egui::Frame::new()
        .fill(Color32::from_white_alpha(8))
        .stroke(Stroke::new(1.0_f32, Color32::from_white_alpha(19)))
        .inner_margin(18)
        .corner_radius(15)
        .show(ui, |ui| {
            ui.set_min_width(ui.available_width());
            add(ui);
        });
}

impl App {
    pub(super) fn open_card(&mut self) {
        if let Some(path) = FileDialog::new().pick_folder() {
            self.prefs.folders.retain(|v| v != &path);
            self.prefs.folders.insert(0, path.clone());
            self.prefs.folders.truncate(5);
            self.connect(Source::Local(path));
        }
    }
    pub(super) fn recent_folders(&mut self, ui: &mut Ui) {
        if self.prefs.folders.is_empty() {
            return;
        }
        ui.menu_button("Recent folders", |ui| {
            for path in self.prefs.folders.clone() {
                if ui.button(path.display().to_string()).clicked() {
                    self.connect(Source::Local(path));
                    ui.close();
                }
            }
            ui.separator();
            if ui.button("Clear recent folders").clicked() {
                self.prefs.folders.clear();
                ui.close();
            }
        });
    }
    pub(super) fn sources(&mut self, ui: &mut Ui) {
        for source in self.browser.sources.clone() {
            let selected = self
                .browser
                .drives
                .get(self.browser.active)
                .is_some_and(|d| d.source == source);
            if ui
                .selectable_label(selected, brief(&source.label(), 31))
                .clicked()
                && !selected
            {
                self.connect(source);
            }
        }
    }
    pub(super) fn storage_sources(&mut self, ui: &mut Ui, panel: Panel) {
        ui.horizontal_wrapped(|ui| {
            self.sources(ui);
            if ui.button("Open folder…").clicked() {
                self.open_card();
            }
            self.recent_folders(ui);
            #[cfg(not(target_os = "macos"))]
            if panel == Panel::Transfer {
                ui.checkbox(&mut self.prefs.notifications, "Completion notifications");
            }
            if image_button(ui, "cable", "Connection help") {
                self.open(Panel::Link);
            }
        });
        self.volume_controls(ui);
        if panel == Panel::Apps && !self.browser.recent.is_empty() {
            ui.collapsing("History", |ui| {
                for entry in &self.browser.recent {
                    note(ui, entry);
                }
            });
        }
    }

    pub(super) fn empty_library(&mut self, ui: &mut Ui, panel: Panel) {
        let (symbol, title, description) = match panel {
            Panel::Album => (
                "images",
                "Browse your captures",
                "Open a Nintendo Album folder or start Copy to a Computer via USB in System Settings on your console.",
            ),
            Panel::Apps => (
                "layout-grid",
                "Manage your homebrew",
                "Select the microSD root or its switch folder to check installed apps, review updates and restore backups.",
            ),
            Panel::Storage => (
                "hard-drive",
                "Inspect a microSD card",
                "Launch Orbit on your console to read its storage map, or open the root of a local card to scan it here.",
            ),
            Panel::Backups => (
                "archive",
                "Save a copy on this computer",
                "Export saves with JKSV or Checkpoint on your console, then open the card or an export folder to copy them here.",
            ),
            _ => (
                "arrow-left-right",
                "Transfer files",
                "Start USB file transfer in the Homebrew Menu, or open a microSD card or folder on this computer.",
            ),
        };
        ui.add_space((ui.ctx().content_rect().height() * 0.10).clamp(22., 105.));
        ui.vertical_centered(|ui| {
            ui.set_max_width(490.);
            let (disc, _) = ui.allocate_exact_size(Vec2::splat(76.), Sense::hover());
            let p = ui.painter();
            p.circle_filled(
                disc.center(),
                38.,
                Color32::from_rgba_unmultiplied(68, 169, 228, 24),
            );
            p.circle_stroke(
                disc.center(),
                37.,
                Stroke::new(1.0_f32, SKY.gamma_multiply(0.27)),
            );
            icon(p, disc.center(), symbol, 32., SKY);
            ui.add_space(7.);
            ui.label(RichText::new(title).font(bold(22.)));
            ui.add(
                Label::new(RichText::new(description).color(MUTED).size(15.)).halign(Align::Center),
            );
            ui.add_space(7.);
            if primary(ui, "Open folder…") {
                self.open_card();
            }
            self.recent_folders(ui);
            if self.live.is_some() && panel != Panel::Storage {
                if ui.button("Exchange files with Orbit").clicked() {
                    self.open(Panel::Storage);
                }
            } else if ui.link("Connection options").clicked() {
                self.open(Panel::Link);
            }
        });
    }

    pub(super) fn connect_help(&mut self, ui: &mut Ui) {
        if self.bench.usb_connected() {
            section(ui, |ui| {
                heading(ui, "usb", "Switch 2 · Dockless USB-C", OK);
                note(
                    ui,
                    "Capture Studio shares the active USB connection. Manage agent permissions in the Orbit menu or Droppy.",
                );
                ui.horizontal_wrapped(|ui| {
                    if primary(ui, "Capture Studio") {
                        self.bench.select_usb();
                        self.open(Panel::Bench);
                    }
                    if self.bench.can_share_files() && ui.button("File transfers").clicked() {
                        self.open(Panel::Transfer);
                    }
                });
            });
        }
        section(ui, |ui| {
            heading(ui, "orbit", "Orbit on your console", SKY);
            if let Some(reading) = self.live {
                let battery = reading
                    .battery
                    .map_or_else(String::new, |pct| format!("  ·  {pct}% battery"));
                ui.colored_label(OK, format!("{} connected{battery}", reading.model.title()));
                note(
                    ui,
                    "Press X in Orbit on your console, then choose Storage → Tools → USB file exchange. Only files in /Orbit are shared.",
                );
                ui.horizontal_wrapped(|ui| {
                    if primary(ui, "Open Storage") {
                        self.open(Panel::Storage);
                    }
                    if ui.button("Joy-Con colors").clicked() {
                        self.open(Panel::Colors);
                    }
                });
                return;
            }
            note(
                ui,
                "One offline app for battery and Joy-Con readings, storage maps, theme previews and optional file exchange in /Orbit.",
            );
            let drive = self.browser.drives.get(self.browser.active).cloned();
            let device = drive.as_ref().and_then(|d| d.source.generation());
            ui.horizontal_wrapped(|ui| {
                if let Some(model) = device {
                    ui.colored_label(OK, model.title());
                } else {
                    ui.label("Console");
                    for model in [Generation::Two, Generation::Switch] {
                        ui.selectable_value(&mut self.prefs.model, model, model.title());
                    }
                }
            });
            let model = device.unwrap_or(self.prefs.model);
            let Some(path) = companion::bundled(model) else {
                note(
                    ui,
                    format!(
                        "This build doesn’t include {}. Use the offline Orbit download for {}.",
                        companion::filename(model),
                        model.title()
                    ),
                );
                return;
            };
            if let Some(d) = &drive {
                ui.label(format!("Destination  ·  {}", d.source.label()));
            } else {
                note(
                    ui,
                    "Connect in USB file transfer mode or select a local card that matches the console above.",
                );
            }
            ui.add_enabled_ui(!self.browser.busy && !self.browser.mounting, |ui| {
                ui.horizontal_wrapped(|ui| {
                    if let Some(d) = &drive
                        && let Some(review) = companion_install(ui, d, model)
                    {
                        // Review the exact drive without starting an unrelated store scan.
                        self.open_companion_review(review);
                    } else if drive
                        .as_ref()
                        .and_then(|d| companion::target(d, model))
                        .is_none()
                        && primary(ui, "Choose a card…")
                    {
                        self.open_card();
                    }
                    if ui
                        .button("Show NRO in folder")
                        .on_hover_text(companion::filename(model))
                        .clicked()
                    {
                        #[cfg(target_os = "macos")]
                        let _ = std::process::Command::new("/usr/bin/open")
                            .arg("-R")
                            .arg(&path)
                            .spawn();
                        #[cfg(windows)]
                        if let Some(parent)=path.parent(){let _=std::process::Command::new("explorer.exe").arg(parent).spawn();}
                        #[cfg(target_os = "linux")]
                        if let Some(parent) = path.parent() {
                            let _ = std::process::Command::new("xdg-open").arg(parent).spawn();
                        }
                    }
                });
            });
            if self.browser.busy {
                ui.spinner();
            }
            ui.collapsing("Manual installation", |ui|{
                note(ui, format!("Back up the existing app. Copy {} to {}. If you only have Orbit Link, reuse {} to keep one menu entry.",companion::filename(model),companion::DESTINATION,companion::LEGACY));
            });
            note(
                ui,
                "After installation, eject the card, quit USB file transfer and launch Orbit from the Homebrew Menu.",
            );
        });
        ui.add_space(4.);
        section(ui, |ui| {
            heading(ui, "hard-drive", "Full microSD access", OK);
            note(
                ui,
                "Close Orbit on the console and start USB file transfer (MTP) in the Homebrew Menu. For stock captures, use System Settings → Data Management → Manage Screenshots and Videos → Copy to a Computer via USB.",
            );
            if !self.browser.busy
                && let Some(source) = self.browser.failed_probe.clone()
            {
                ui.colored_label(CORAL, &self.browser.status);
                if ui.button("Retry connection").clicked() {
                    self.connect(source);
                }
            }
            ui.add_enabled_ui(!self.browser.busy && !self.browser.mounting, |ui| {
                ui.horizontal_wrapped(|ui| self.sources(ui));
                ui.horizontal_wrapped(|ui| {
                    if ui.button("Open File Transfer").clicked() {
                        self.open(Panel::Transfer);
                    }
                    if ui.button("Open folder…").clicked() {
                        self.open_card();
                    }
                    self.recent_folders(ui);
                });
                self.volume_controls(ui);
            });
            if self.browser.mount.is_some() {
                note(ui, mount::EXPLANATION);
            }
        });
    }

    fn open_companion_review(&mut self, review: (Task, String)) {
        if self.browser.busy || self.browser.mounting || self.snapshot.exchange_busy() {
            return;
        }
        self.panel = Some(Panel::Apps);
        self.store.manage = true;
        self.browser.waiting = Some(review);
        self.notice.clear();
        self.ui_ctx.request_repaint();
    }
}
