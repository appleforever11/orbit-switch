mod map;
pub(crate) mod snapshot;
use super::*;
use library::storage::{Report, Request};
use library::units;
use rfd::FileDialog;
#[derive(Default)]
pub(super) struct View {
    report: Option<Report>,
    pub selected: std::collections::HashSet<String>,
    pub message: String,
    section: usize,
    map: map::Map,
}
impl View {
    pub fn set(&mut self, report: Report) {
        self.report = Some(report);
        self.selected.clear();
        self.message.clear();
        self.section = 0;
        self.map = map::Map::default();
    }
}
impl App {
    pub(super) fn storage_panel(&mut self, ui: &mut Ui, d: &Drive) {
        if matches!(d.source, Source::Usb { .. }) && !d.is_sd() {
            note(
                ui,
                "Choose the microSD volume. Virtual save and action views are excluded.",
            );
            return;
        }
        ui.spacing_mut().item_spacing.y = 5.;
        let mut install = None;
        let mut package = None;
        let mut run = None;
        let mut confirm = None;
        let v = &mut self.browser.storage;
        ui.horizontal_wrapped(|ui|{
            if panels::primary(ui,if v.report.is_some(){"Rescan"}else{"Scan storage"}){run=Some(Request::Scan(false))}
            if v.report.is_some(){
                for (n,label) in ["Map","Findings","Settings","Mac metadata","File types"].iter().enumerate(){
                    ui.selectable_value(&mut v.section,n,*label);
                }
            }
            ui.menu_button("Tools",|ui|{
            if d.writable {package=package_ui::utilities(ui);}
            if let Some(review) = panels::companion_install(ui, d, self.prefs.model) {
                install = Some(review);
                ui.close();
            }
            if ui.button("Duplicates & dependencies").on_hover_text("Compares SHA-256 and checks NRO shared-library references at the card root. This may take several minutes over USB.").clicked(){run=Some(Request::Scan(true))}
            if ui.button("Speed test…").clicked(){
                confirm=Some((Request::Benchmark,if matches!(d.source,Source::Local(_))&&d.writable{"Write, read and remove a temporary 32 MiB sample on this volume?"}else{"Measure read and hash speed using an existing NRO? No data is written."}.to_owned()));
            }
            if let Source::Local(root)=&d.source && library::storage::ejectable(root) && ui.button("Eject card…").clicked(){
                confirm=Some((Request::Eject,format!("Eject {}? Close open files on this volume first.",root.display())));
            }
            if let Some(report)=&v.report && ui
                    .button("Save report…")
                    .on_hover_text("Includes local file paths.")
                    .clicked()
                    && let Some(path) = FileDialog::new()
                        .set_file_name("Orbit-storage.json")
                        .save_file()
                {
                    let saved = (|| -> anyhow::Result<()> {
                        let out = fs::File::create_new(&path)?;
                        serde_json::to_writer_pretty(out, report)?;
                        Ok(())
                    })();
                    self.notice = match saved {
                        Ok(()) => "Report saved.".into(),
                        Err(e) => format!("Choose an unused file name. {e}"),
                    };
                }
            if run.is_some() || confirm.is_some() || package.is_some(){ui.close();}
            });
            if let Some(r)=&v.report {note(ui,format!("{} files  ·  {} folders  ·  {} skipped",r.files,r.folders,r.skipped));}
        });
        if !v.message.is_empty() {
            ui.colored_label(OK, &v.message);
        }
        if let Some(report) = &v.report {
            if report
                .findings
                .contains_key("Incomplete system folder totals")
            {
                note(
                    ui,
                    "Partial map · System folder scan interrupted. Launch Orbit on the console to measure it directly.",
                );
            } else if report
                .categories
                .keys()
                .any(|name| name.starts_with("emuMMC/"))
            {
                note(
                    ui,
                    "USB file transfer can undercount files over 4 GiB. For full sizes, eject and launch Orbit on the console.",
                );
            }
            if let Some(paths) = report.findings.get("Unreadable") {
                ui.horizontal_wrapped(|ui| {
                    ui.colored_label(
                        Color32::from_rgb(255, 191, 134),
                        if report.interrupted {
                            "Partial map  ·  USB timed out before all folders could be read"
                                .to_string()
                        } else {
                            format!(
                                "Partial map  ·  Couldn’t read {}",
                                panels::brief(paths[0].split(" · ").next().unwrap_or_default(), 64)
                            )
                        },
                    );
                    if ui.small_button("Review").clicked() {
                        v.section = 1;
                    }
                });
            }
            ui.separator();
            match v.section {
                0 => v
                    .map
                    .show(ui, report, d.name(), matches!(d.source, Source::Usb { .. })),
                4 => {
                    let sum = report.categories.values().sum::<u64>();
                    ui.strong(format!("{} in visible files", units(sum)));
                    for (name, size) in &report.categories {
                        let part = *size as f32 / sum.max(1) as f32;
                        ui.horizontal(|ui| {
                            ui.add_sized([148., 20.], Label::new(name));
                            ui.add(
                                ProgressBar::new(part)
                                    .desired_height(9.)
                                    .desired_width((ui.available_width() - 93.).max(30.))
                                    .fill(SKY),
                            );
                            ui.label(units(*size));
                        });
                    }
                    note(
                        ui,
                        "Only visible, accessible files are counted. Protected storage, links and hidden paths are excluded. This report cannot diagnose physical flash wear.",
                    );
                    if report.deep {
                        note(
                            ui,
                            format!(
                                "Repeated contents · {}. Copies can be intentional.",
                                units(report.duplicates)
                            ),
                        );
                    }
                }
                1 => {
                    if !report.deep {
                        note(
                            ui,
                            "Choose Duplicates & dependencies to compare file hashes and inspect library references.",
                        );
                    }
                    note(
                        ui,
                        "Potential issues need review. An app folder may contain data only. Asset hints cover selected release layouts.",
                    );
                    if report.findings.is_empty() {
                        ui.label("No findings for this scan.");
                    }
                    for (group, paths) in &report.findings {
                        CollapsingHeader::new(format!("{group} ({})", paths.len()))
                            .default_open(group == "Unreadable")
                            .show(ui, |ui| {
                                for path in paths {
                                    ui.label(path);
                                }
                            });
                    }
                }
                2 => {
                    note(
                        ui,
                        "Includes /config and recognized settings files under /switch. The backup may contain private settings. Choose a separate, trusted destination.",
                    );
                    if ui
                        .add_enabled(!report.config.is_empty(), Button::new("Back up settings…"))
                        .clicked()
                        && let Some(out) = FileDialog::new().pick_folder()
                    {
                        confirm = Some((
                            Request::Config(out.clone()),
                            format!(
                                "Rescan and copy settings to a new verified folder inside {}?",
                                out.display()
                            ),
                        ));
                    }
                    ui.label(format!("{} configuration files", report.config.len()));
                    for file in &report.config {
                        ui.label(file);
                    }
                }
                _ => {
                    if matches!(d.source, Source::Usb { .. }) {
                        note(
                            ui,
                            "Use a card reader or local copy to inspect hidden Mac files.",
                        );
                    } else {
                        note(
                            ui,
                            "Only recognized .DS_Store and AppleDouble files can be moved. AppleDouble files can contain resource forks. Recovery copies preserve their original relative paths.",
                        );
                        if report.metadata.is_empty() {
                            ui.label("No recognized Finder metadata found.");
                        }
                        if ui
                            .add_enabled(
                                d.writable && !v.selected.is_empty(),
                                Button::new(format!("Review {} selected…", v.selected.len())),
                            )
                            .clicked()
                        {
                            let items = report
                                .metadata
                                .iter()
                                .filter(|m| v.selected.contains(&m.path))
                                .cloned()
                                .collect();
                            confirm = Some((
                                Request::Quarantine(items),
                                format!(
                                    "Move selected metadata to {}?",
                                    config().with_file_name("Metadata Recovery").display()
                                ),
                            ));
                        }
                        for meta in &report.metadata {
                            let mut chosen = v.selected.contains(&meta.path);
                            if ui
                                .checkbox(
                                    &mut chosen,
                                    format!("{} · {}", meta.path, units(meta.size)),
                                )
                                .changed()
                            {
                                if chosen {
                                    v.selected.insert(meta.path.clone());
                                } else {
                                    v.selected.remove(&meta.path);
                                }
                            }
                        }
                    }
                }
            }
        } else if !self.browser.busy {
            ui.add_space(16.);
            ui.strong("Storage map");
            note(
                ui,
                "Start with a read-only scan of the selected card or folder. Review file sizes, empty folders, partial transfers, app headers and possible missing assets.",
            );
            note(
                ui,
                "Speed tests and metadata cleanup require separate confirmation. Duplicate files are never deleted automatically.",
            );
        }
        if let Some(review) = install {
            self.browser.waiting = Some(review);
            return;
        }
        if let Some(job) = package {
            self.run(Task::Package(job));
            return;
        }
        if let Some(op) = run {
            self.run(Task::Storage(op));
        }
        if let Some((op, label)) = confirm {
            self.browser.waiting = Some((Task::Storage(op), label));
        }
    }
}
