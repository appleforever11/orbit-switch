use super::*;
use drive::{Drive, Entry, join};
enum Job {
    List,
    Get(String, PathBuf),
    Put(PathBuf, String),
    Mkdir(String),
    Move(String, String),
}
type Update = Result<(String, Vec<Entry>, String)>;
#[derive(Default)]
pub(super) struct Browser {
    open: bool,
    exchange: bool,
    path: String,
    rows: Vec<Entry>,
    status: String,
    folder: String,
    moving: Option<(String, String)>,
    task: Option<thread::JoinHandle<Update>>,
}
impl Browser {
    pub(super) fn busy(&self) -> bool {
        self.task.is_some()
    }
    fn start(&mut self, id: nusb::DeviceId, path: String, job: Job) {
        self.status = "Working…".into();
        let exchange = self.exchange;
        self.task = Some(thread::spawn(move || {
            let mut d = Drive::open_for(Some(id), exchange)?;
            let message = match job {
                Job::List => "".into(),
                Job::Get(from, to) => {
                    d.get(&from, &to)?;
                    format!("Saved {}", to.display())
                }
                Job::Put(from, to) => {
                    d.put(&from, &to)?;
                    format!("Uploaded {to}")
                }
                Job::Mkdir(to) => {
                    d.mkdir(&to)?;
                    format!("Created {to}")
                }
                Job::Move(from, to) => {
                    d.rename(&from, &to)?;
                    format!("Moved to {to}")
                }
            };
            let rows = d
                .list(&path)
                .with_context(|| format!("{message}  Could not refresh {path}"))?;
            Ok((path, rows, message))
        }));
    }
    pub(super) fn buttons(&mut self, ui: &mut Ui, id: nusb::DeviceId) {
        ui.add_enabled_ui(!self.busy(), |ui| {
            for (title, root, exchange) in [
                ("USB file exchange", "/Orbit", true),
                ("Browse microSD…", "/", false),
            ] {
                if ui.button(title).clicked() {
                    self.open = true;
                    self.exchange = exchange;
                    self.path = root.into();
                    self.rows.clear();
                    self.moving = None;
                    self.start(id, root.into(), Job::List);
                }
            }
        });
    }
    pub(super) fn show(&mut self, ui: &mut Ui, id: nusb::DeviceId, legacy: bool) {
        if self.task.as_ref().is_some_and(|t| t.is_finished()) {
            match self
                .task
                .take()
                .unwrap()
                .join()
                .unwrap_or_else(|_| Err(anyhow::anyhow!("Transfer interrupted")))
            {
                Ok((path, rows, message)) => {
                    self.path = path;
                    self.rows = rows;
                    self.status = message;
                    self.moving = None;
                }
                Err(e) => self.status = format!("{e:#}"),
            }
        }
        if !self.open {
            return;
        }
        let mut job = None;
        let mut visible = true;
        ui.group(|ui| {
            if ui.button("Close microSD browser").clicked() {
                visible = false;
            }
            if legacy && !self.exchange {
                ui.label("Keep Orbit SD Live open on the console during transfers.");
            }
            let path = if self.path.is_empty() {
                "/"
            } else {
                &self.path
            }
            .to_string();
            ui.add_enabled_ui(!self.busy(), |ui| {
                ui.horizontal_wrapped(|ui| {
                    if ui
                        .add_enabled(!self.exchange && path != "/", egui::Button::new("Up"))
                        .clicked()
                    {
                        let parent = path.rsplit_once('/').unwrap().0;
                        job = Some((
                            if parent.is_empty() {
                                "/".to_owned()
                            } else {
                                parent.to_owned()
                            },
                            Job::List,
                        ));
                    }
                    if ui.button("Refresh").clicked() {
                        job = Some((path.clone(), Job::List));
                    }
                    ui.strong(format!("sdmc:{path}"));
                });
                ui.horizontal_wrapped(|ui| {
                    if ui.button("Upload file…").clicked()
                        && let Some(src) = rfd::FileDialog::new().pick_file()
                    {
                        match join(
                            &path,
                            src.file_name().and_then(|n| n.to_str()).unwrap_or(""),
                        ) {
                            Ok(to) => job = Some((path.clone(), Job::Put(src, to))),
                            Err(e) => self.status = e.to_string(),
                        }
                    }
                    if self.exchange {
                        return;
                    }
                    ui.add(
                        egui::TextEdit::singleline(&mut self.folder)
                            .hint_text("New folder name")
                            .desired_width(145.),
                    );
                    if ui.button("Create folder").clicked() {
                        match join(&path, &self.folder) {
                            Ok(to) => {
                                job = Some((path.clone(), Job::Mkdir(to)));
                                self.folder.clear()
                            }
                            Err(e) => self.status = e.to_string(),
                        }
                    }
                });
                if let Some((from, to)) = &mut self.moving {
                    let mut cancel = false;
                    ui.label(format!("Move {from} to an unused absolute path"));
                    ui.horizontal(|ui| {
                        ui.text_edit_singleline(to);
                        if ui.button("Move").clicked() {
                            job = Some((path.clone(), Job::Move(from.clone(), to.clone())));
                        }
                        cancel = ui.button("Cancel").clicked();
                    });
                    if cancel {
                        self.moving = None;
                    }
                }
                ui.label(
                    "New destinations only. System, game and save folders have write restrictions.",
                );
                ui.separator();
                if !self.status.is_empty() {
                    ui.label(&self.status);
                }
                egui::ScrollArea::vertical()
                    .id_salt("sd-browser")
                    .max_height(420.)
                    .show(ui, |ui| {
                        for e in &self.rows {
                            ui.push_id(&e.name, |ui| {
                                ui.horizontal_wrapped(|ui| {
                                    let Ok(full) = join(&path, &e.name) else {
                                        ui.label(&e.name);
                                        return;
                                    };
                                    if e.dir && !self.exchange {
                                        if ui.button("Open").clicked() {
                                            job = Some((full.clone(), Job::List));
                                        }
                                    } else if !e.dir
                                        && ui.button("Save as…").clicked()
                                        && let Some(to) = rfd::FileDialog::new()
                                            .set_file_name(&e.name)
                                            .save_file()
                                    {
                                        job = Some((path.clone(), Job::Get(full.clone(), to)));
                                    }
                                    if !self.exchange && ui.small_button("Move…").clicked() {
                                        self.moving = Some((full.clone(), full));
                                    }
                                    ui.label(&e.name);
                                    if !e.dir {
                                        ui.weak(format!("{} B", e.size));
                                    }
                                });
                            });
                        }
                    });
            });
            if self.busy() {
                ui.spinner();
                ui.ctx().request_repaint_after(Duration::from_millis(80));
            }
        });
        self.open = visible || self.busy();
        if let Some((path, j)) = job {
            self.start(id, path, j);
        }
    }
}
