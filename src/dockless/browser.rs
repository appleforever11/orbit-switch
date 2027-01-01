use super::*;
use drive::{Drive, Entry, join};

mod batch;
mod eclipse;
pub(super) type Pending = Arc<Mutex<batch::Work>>;
pub(super) mod homebrew;
mod receiver;
mod stream;
pub(super) use receiver::serve;
pub(super) use stream::download;

const OP: &str = "_desktop_files";
#[derive(Clone, PartialEq)]
enum Backend {
    Direct(nusb::DeviceId),
    Desktop(String),
}

enum Job {
    Locate(String),
    List,
    Get(String, PathBuf),
    Put(PathBuf, String),
    Mkdir(String),
    Move(String, String),
}
type Update = Result<(String, Vec<Entry>, String)>;
type Counter = Arc<Mutex<Option<(u64, u64)>>>;

fn filter_exchange(rows: &mut Vec<Entry>, exchange: bool) {
    if exchange {
        rows.retain(|e| !e.dir && drive::exchange_path(&format!("/Orbit/{}", e.name)));
    }
}

enum Files<'a> {
    Direct(Drive),
    Desktop(&'a str),
}
impl Files<'_> {
    fn list(&mut self, path: &str, exchange: bool) -> Result<Vec<Entry>> {
        let mut rows = match self {
            Self::Direct(d) => d.list(path)?,
            Self::Desktop(token) => {
                let args = json!({"action":"list","path":path,"exchange":exchange});
                serde_json::from_slice(&desktop::call(token, OP, args)?)?
            }
        };
        filter_exchange(&mut rows, exchange);
        Ok(rows)
    }
}

fn run(source: Backend, path: String, exchange: bool, job: Job, counter: Counter) -> Update {
    // Window-only sessions can also have a local MCP observer. Use the
    // same USB lock even before the next GUI tick publishes browser_busy.
    let _direct = if matches!(&source, Backend::Direct(_)) {
        Some(
            agent::FILES
                .try_lock()
                .map_err(|_| anyhow::anyhow!("USB file operation in progress"))?,
        )
    } else {
        None
    };
    let progress = move |n, total| *counter.lock().unwrap() = Some((n, total));
    let mut files = match &source {
        Backend::Direct(id) => {
            let mut d = Drive::open_for(Some(*id), exchange)?;
            d.progress = Some(Box::new(progress.clone()));
            Files::Direct(d)
        }
        Backend::Desktop(token) => Files::Desktop(token),
    };
    let message = match job {
        Job::List => String::new(),
        Job::Locate(name) => {
            match &mut files {
                Files::Direct(d) => d.locate(&path, &name)?,
                Files::Desktop(token) => {
                    desktop::call(
                        token,
                        OP,
                        json!({"action":"locate","parent":path,"candidate":name}),
                    )?;
                }
            }
            format!("Found {name}")
        }
        Job::Get(from, to) => {
            match &mut files {
                Files::Direct(d) => d.get(&from, &to)?,
                Files::Desktop(token) => download(token, &from, exchange, &to, progress)?,
            }
            format!("Saved {}", to.display())
        }
        Job::Put(from, to) => {
            match &mut files {
                Files::Direct(d) => d.put(&from, &to)?,
                Files::Desktop(token) => stream::upload(token, &to, exchange, &from, progress)?,
            }
            format!("Uploaded {to}")
        }
        Job::Mkdir(to) => {
            match &mut files {
                Files::Direct(d) => d.mkdir(&to)?,
                Files::Desktop(token) => {
                    desktop::call(
                        token,
                        OP,
                        json!({"action":"mkdir","path":to,"exchange":exchange}),
                    )?;
                }
            }
            format!("Created {to}")
        }
        Job::Move(from, to) => {
            match &mut files {
                Files::Direct(d) => d.rename(&from, &to)?,
                Files::Desktop(token) => {
                    desktop::call(
                        token,
                        OP,
                        json!({"action":"move","path":from,"to":to,"exchange":exchange}),
                    )?;
                }
            }
            format!("Moved to {to}")
        }
    };
    match files.list(&path, exchange) {
        Ok(rows) => Ok((path, rows, message)),
        // A new request can be refused after a completed transfer. Preserve the
        // successful outcome and remove stale rows so a retry is never implied.
        Err(e) if !message.is_empty() => {
            Ok((path, vec![], format!("{message}. Refresh failed. {e:#}")))
        }
        Err(e) => Err(e),
    }
}

#[derive(Default)]
pub(super) struct Browser {
    source: Option<Backend>,
    open: bool,
    exchange: bool,
    path: String,
    rows: Vec<Entry>,
    status: String,
    folder: String,
    missing_name: String,
    moving: Option<(String, String)>,
    task: Option<thread::JoinHandle<Update>>,
    progress: Counter,
    panes: eclipse::Panes,
    queue: batch::Queue,
    started: Option<Instant>,
}
impl Browser {
    pub(super) fn busy(&self) -> bool {
        self.task.as_ref().is_some_and(|task| !task.is_finished())
    }

    fn start(&mut self, path: String, job: Job) {
        if self.task.is_some() || !self.open {
            return;
        }
        let Some(source) = self.source.clone() else {
            return;
        };
        self.started = Some(Instant::now());
        self.panes.starting(&job);
        self.status = match &job {
            Job::Get(from, _) => format!("Downloading {from}…"),
            Job::Put(_, to) => format!("Uploading {to}…"),
            _ => "Working…".into(),
        };
        let exchange = self.exchange;
        self.progress = Counter::default();
        let counter = self.progress.clone();
        self.task = Some(thread::spawn(move || {
            run(source, path, exchange, job, counter)
        }));
    }

    fn bind(&mut self, source: Backend) {
        if self.source.as_ref() != Some(&source) {
            // Keep an outstanding worker until it finishes, but discard its
            // result. No path, pending move or row crosses a receiver session.
            *self = Self {
                source: Some(source),
                task: self.task.take(),
                ..Default::default()
            };
        }
        if self.task.as_ref().is_some_and(|t| t.is_finished()) {
            let result = self
                .task
                .take()
                .unwrap()
                .join()
                .unwrap_or_else(|_| Err(anyhow::anyhow!("Transfer interrupted")));
            if !self.open {
                return;
            }
            self.panes.completed(&result);
            match result {
                Ok((path, rows, message)) => {
                    if self.path != path {
                        self.folder.clear();
                    }
                    self.path = path;
                    self.rows = rows;
                    self.status = message;
                    self.moving = None;
                }
                Err(e) => self.status = format!("{e:#}"),
            }
        }
    }

    pub(super) fn wireless(&mut self, ui: &mut Ui, token: &str) {
        self.bind(Backend::Desktop(token.to_owned()));
        ui.label("Wi-Fi  ·  Send and receive files in /Orbit while connected. USB-C opens the full card.");
        if !self.open && self.task.is_none() && ui.button("Open Wi-Fi exchange").clicked() {
            self.open = true;
            self.exchange = true;
            self.path = "/Orbit".into();
            self.start(self.path.clone(), Job::List);
        }
        self.panel(ui, false);
    }
    pub(super) fn shared(&mut self, ui: &mut Ui, token: &str, legacy: bool) {
        self.bind(Backend::Desktop(token.to_owned()));
        ui.horizontal_wrapped(|ui| self.open_buttons(ui));
        self.panel(ui, legacy);
    }
    pub(super) fn buttons(&mut self, ui: &mut Ui, id: nusb::DeviceId) {
        self.bind(Backend::Direct(id));
        self.open_buttons(ui);
    }
    fn open_buttons(&mut self, ui: &mut Ui) {
        ui.add_enabled_ui(self.task.is_none(), |ui| {
            for (title, root, exchange) in [
                ("File exchange in /Orbit", "/Orbit", true),
                ("Browse microSD…", "/", false),
            ] {
                if ui.button(title).clicked() {
                    self.open = true;
                    self.exchange = exchange;
                    self.path = root.into();
                    self.folder.clear();
                    self.rows.clear();
                    self.moving = None;
                    self.start(root.into(), Job::List);
                }
            }
        });
    }
    pub(super) fn show(&mut self, ui: &mut Ui, id: nusb::DeviceId, legacy: bool) {
        self.bind(Backend::Direct(id));
        self.panel(ui, legacy);
    }

    fn panel(&mut self, ui: &mut Ui, legacy: bool) {
        if self.task.is_some() {
            ui.ctx().request_repaint_after(Duration::from_millis(80));
        }
        if !self.open {
            return;
        }
        let mut job = None;
        let mut visible = true;
        ui.group(|ui| {
            if ui
                .add_enabled(
                    self.task.is_none(),
                    egui::Button::new("Close microSD browser"),
                )
                .clicked()
            {
                visible = false;
            }
            if self.task.is_some() {
                if let Some((done, total)) = *self.progress.lock().unwrap() {
                    let fraction = if total == 0 {
                        1.0
                    } else {
                        done as f32 / total as f32
                    };
                    let label = if done == total {
                        format!("Finishing · {total} bytes")
                    } else {
                        format!("{:.0}% · {done} of {total} bytes", fraction * 100.0)
                    };
                    ui.add(egui::ProgressBar::new(fraction).text(label));
                } else {
                    ui.spinner();
                }
            }
            if !self.status.is_empty() {
                ui.label(&self.status);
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
            ui.add_enabled_ui(self.task.is_none(), |ui| {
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
                if !self.exchange && !legacy {
                    ui.collapsing("Find a missing Unicode name",|ui|{
                        ui.label("Enter the filename or folder name in this directory. Orbit checks both Unicode forms without writing to the card.");
                        ui.horizontal(|ui|{
                            ui.text_edit_singleline(&mut self.missing_name);
                            if ui.button("Check name").clicked(){job=Some((path.clone(),Job::Locate(self.missing_name.clone())));}
                        });
                    });
                }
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
                egui::ScrollArea::vertical()
                    .id_salt(("sd-browser", &path, self.exchange))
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
        });
        self.open = visible || self.task.is_some();
        if visible && let Some((path, j)) = job {
            self.start(path, j);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn late_listing_cannot_cross_sessions_or_overlap_navigation() {
        let (tx, rx) = std::sync::mpsc::channel();
        let mut browser = Browser {
            source: Some(Backend::Desktop("old".into())),
            open: true,
            moving: Some(("/old/item".into(), "/other".into())),
            path: "/old".into(),
            task: Some(thread::spawn(move || {
                rx.recv().unwrap();
                Ok(("/old/next".into(), vec![], "old".into()))
            })),
            ..Default::default()
        };
        assert!(browser.busy());
        let original = browser.task.as_ref().unwrap().thread().id();
        browser.start("/".into(), Job::List);
        assert_eq!(original, browser.task.as_ref().unwrap().thread().id());
        let new = Backend::Desktop("new".into());
        browser.bind(new.clone());
        assert!(!browser.open && browser.moving.is_none() && browser.path.is_empty());
        tx.send(()).unwrap();
        let started = Instant::now();
        while browser.busy() {
            assert!(started.elapsed() < Duration::from_secs(5));
            thread::yield_now();
        }
        browser.bind(new);
        assert!(!browser.open && browser.task.is_none());
        assert!(browser.status.is_empty() && browser.path.is_empty());
    }
}

// Use the desktop file reservation and its authenticated stream. The paired
// receiver never receives local paths or a general Homebrew permission.
pub(crate) fn finder_task(
    token: &str,
    drive: &crate::library::Drive,
    task: crate::library::Task,
) -> Result<crate::library::Output> {
    use crate::library::Source;
    ensure!(
        matches!(&drive.source,Source::Orbit(t) if t==token) && !token.is_empty(),
        "Attachment changed"
    );
    finder_files(&mut Files::Desktop(token), drive, task)
}
fn finder_files(
    backend: &mut Files<'_>,
    drive: &crate::library::Drive,
    task: crate::library::Task,
) -> Result<crate::library::Output> {
    use crate::library::{Entry as Row, Listing, Output, Task, allowed_name};
    let path = |parts: &[String]| -> Result<String> {
        parts.iter().try_fold("/".to_owned(), |parent, n| {
            ensure!(allowed_name(n), "Unsupported name");
            join(&parent, n)
        })
    };
    match task {
        Task::List(parts) => {
            let rows = backend.list(&path(&parts)?, false)?;
            let entries = rows
                .into_iter()
                .filter(|e| allowed_name(&e.name))
                .map(|e| Row::orbit(e.name, e.dir, e.size))
                .collect();
            Ok(Output::Folder(Listing {
                drive: drive.clone(),
                path: parts,
                entries,
                installed: None,
            }))
        }
        Task::Export(parts, e, folder) => {
            ensure!(!e.folder && allowed_name(&e.name), "Invalid file");
            let src = join(&path(&parts)?, &e.name)?;
            let dest = folder.join(e.name);
            match backend {
                Files::Direct(d) => d.get(&src, &dest)?,
                Files::Desktop(token) => download(token, &src, false, &dest, |_, _| {})?,
            }
            Ok(Output::Saved("Downloaded".into()))
        }
        Task::Upload(parts, files) if drive.writable && files.len() == 1 => {
            let file = &files[0];
            let name = file
                .file_name()
                .and_then(|s| s.to_str())
                .filter(|s| allowed_name(s))
                .context("Invalid file")?;
            let target = join(&path(&parts)?, name)?;
            match backend {
                Files::Direct(d) => d.put(file, &target)?,
                Files::Desktop(token) => stream::upload(token, &target, false, file, |_, _| {})?,
            }
            Ok(Output::Saved("Uploaded".into()))
        }
        Task::CreateDir(parts, name) if drive.writable && allowed_name(&name) => {
            let target = join(&path(&parts)?, &name)?;
            match backend {
                Files::Direct(d) => d.mkdir(&target)?,
                Files::Desktop(token) => {
                    desktop::call(
                        token,
                        OP,
                        json!({"action":"mkdir","path":target,"exchange":false}),
                    )?;
                }
            }
            Ok(Output::Saved("Created".into()))
        }
        _ => bail!("Unsupported Finder operation"),
    }
}

#[cfg(all(test, target_os = "macos"))]
pub(super) fn check_mount(root: &std::path::Path, d: Drive) -> Result<()> {
    let fs = Mutex::new(Files::Direct(d));
    crate::mount::check_dav_backend(root, move |drive, task| {
        finder_files(&mut fs.lock().unwrap(), &drive, task)
    })
}
