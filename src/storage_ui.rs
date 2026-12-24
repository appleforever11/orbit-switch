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
}
impl View {
    pub fn set(&mut self, report: Report) {
        self.report = Some(report);
        self.selected.clear();
        self.message.clear();
        self.section = 0;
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
        if d.writable
            && let Some(job) = package_ui::utilities(ui)
        {
            self.run(Task::Package(job));
            return;
        }
        let mut run = None;
        let mut confirm = None;
        let v = &mut self.browser.storage;
        ui.horizontal_wrapped(|ui|{
            if panels::primary(ui,"Scan storage"){run=Some(Request::Scan(false))}
            if ui.button("Duplicates & dependencies").on_hover_text("Compares SHA-256 and checks NRO shared-library references at the card root. This may take several minutes over USB.").clicked(){run=Some(Request::Scan(true))}
            if ui.button("Speed test…").clicked(){
                confirm=Some((Request::Benchmark,if matches!(d.source,Source::Local(_))&&d.writable{"Write, read and remove a temporary 32 MiB sample on this volume?"}else{"Measure read and hash speed using an existing NRO? No data is written."}.to_owned()));
            }
            if let Source::Local(root)=&d.source && library::storage::ejectable(root) && ui.button("Eject card…").clicked(){
                confirm=Some((Request::Eject,format!("Eject {}? Close open files on this volume first.",root.display())));
            }
        });
        if matches!(d.source, Source::Usb { .. }) {
            note(
                ui,
                "USB scans skip extracted KaiDump archives. Use a card reader to include them. File transfers are unaffected.",
            );
        }
        if !v.message.is_empty() {
            ui.colored_label(OK, &v.message);
        }
        if let Some(report) = &v.report {
            note(
                ui,
                format!(
                    "{} · {} files · {} folders · {} skipped",
                    report.filesystem, report.files, report.folders, report.skipped
                ),
            );
            ui.horizontal_wrapped(|ui| {
                for (n, label) in ["Usage", "Findings", "Settings", "Mac metadata"]
                    .iter()
                    .enumerate()
                {
                    ui.selectable_value(&mut v.section, n, *label);
                }
                if ui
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
            });
            ui.separator();
            match v.section {
                0 => {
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
                        ui.collapsing(format!("{group} ({})", paths.len()), |ui| {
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
            ui.strong("Storage report");
            note(
                ui,
                "Start with a read-only scan of the selected card or folder. Review file sizes, empty folders, partial transfers, app headers and possible missing assets.",
            );
            note(
                ui,
                "Speed tests and metadata cleanup require separate confirmation. Duplicate files are never deleted automatically.",
            );
        }
        if let Some(op) = run {
            self.run(Task::Storage(op));
        }
        if let Some((op, label)) = confirm {
            self.browser.waiting = Some((Task::Storage(op), label));
        }
    }
}
