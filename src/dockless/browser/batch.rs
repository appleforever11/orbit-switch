// The displayed token and both destination roots are captured when the sheet
// opens. Never replay completed jobs or follow a receiver across a reconnect.
use super::*;
use sha2::{Digest, Sha256};
use std::{collections::VecDeque, path::Path, time::Instant};

#[derive(Clone, Debug)]
pub(super) enum Item {
    Upload(PathBuf, String),
    Download(String, PathBuf, bool),
}
impl Item {
    fn description(&self) -> String {
        match self {
            Self::Upload(p, d) => format!("{}  →  {d}", p.display()),
            Self::Download(p, d, _) => format!("{p}  →  {}", d.display()),
        }
    }
}
#[derive(Default)]
pub(super) struct Queue {
    pub open: bool,
    pub verify: bool,
    pub selected: std::collections::BTreeSet<String>,
    pub sources: Vec<PathBuf>,
    pub state: Arc<Mutex<Work>>,
}
#[derive(Default)]
pub(in crate::dockless) struct Work {
    remaining: VecDeque<Item>,
    done: usize,
    started: Option<Instant>,
    amount: u64,
    pub paused: bool,
    pub cancel: bool,
    pub running: bool,
    pub error: String,
    pub message: String,
    pub verify: bool,
}
impl Work {
    pub fn status(&self) -> String {
        let secs = self.started.map_or(0., |s| s.elapsed().as_secs_f64());
        let speed = if secs > 0.2 {
            self.amount as f64 / secs
        } else {
            0.
        };
        format!(
            "{} complete · {} pending · {:.1} MB/s",
            self.done,
            self.remaining.len(),
            speed / 1e6
        )
    }
    pub fn pending(&self) -> bool {
        !self.remaining.is_empty()
    }
    fn prepare(&mut self, items: Vec<Item>, verify: bool) {
        *self = Self {
            remaining: items.into(),
            verify,
            ..Default::default()
        };
    }
}
impl Drop for Queue {
    fn drop(&mut self) {
        if let Ok(mut w) = self.state.lock() {
            w.cancel = true;
        }
    }
}
fn valid_child(name: &str) -> Result<()> {
    ensure!(
        crate::library::allowed_name(name) && drive::join("/", name).is_ok(),
        "Unsupported filename {name}"
    );
    Ok(())
}
fn checked_parent(file: &Path) -> Result<()> {
    let parent = file.parent().context("Choose a destination folder")?;
    ensure!(
        parent.is_absolute()
            && parent.canonicalize()? == parent
            && parent.symlink_metadata()?.is_dir(),
        "Folder changed or linked"
    );
    Ok(())
}
pub(super) fn upload_item(file: PathBuf, root: &str) -> Result<Item> {
    checked_parent(&file)?;
    let name = file
        .file_name()
        .and_then(|s| s.to_str())
        .context("Invalid upload name")?;
    valid_child(name)?;
    let target = join(root, name)?;
    let meta = file.symlink_metadata()?;
    ensure!(
        meta.is_dir() || meta.is_file(),
        "Links and devices cannot be queued"
    );
    Ok(Item::Upload(file, target))
}
fn local_hash(path: &Path) -> Result<(String, u64)> {
    let (mut f, size) = drive::source(path)?;
    let mut hash = Sha256::new();
    let n = std::io::copy(&mut f, &mut hash)?;
    ensure!(n == size, "Local size changed");
    Ok((format!("{:x}", hash.finalize()), size))
}
fn perform(
    token: &str,
    item: &Item,
    verify: bool,
    counter: &Counter,
    state: &Arc<Mutex<Work>>,
) -> Result<(Vec<Item>, u64)> {
    let progress = |n, total| *counter.lock().unwrap() = Some((n, total));
    let check = |path: &str, file: &Path| -> Result<u64> {
        if !verify {
            return Ok(file.metadata()?.len());
        }
        let (expected, size) = local_hash(file)?;
        let actual = stream::checksum(
            |args| desktop::call(token, OP, args),
            path,
            size,
            |n| progress(n, size),
        )?;
        ensure!(actual == expected, "SHA-256 differs. Inspect both copies.");
        Ok(size)
    };
    let stop = || state.lock().unwrap().cancel;
    match item {
        Item::Upload(file, path) => {
            checked_parent(file)?;
            let meta = file.symlink_metadata()?;
            if meta.is_dir() {
                let mut items = vec![];
                for row in std::fs::read_dir(file)? {
                    let entry = row?;
                    if entry.file_name().as_encoded_bytes().starts_with(b".") {
                        continue;
                    }
                    ensure!(items.len() < 10000, "Too many children");
                    items.push(upload_item(entry.path(), path)?);
                }
                desktop::call(
                    token,
                    OP,
                    json!({"action":"mkdir","path":path,"exchange":false}),
                )?;
                Ok((items, 0))
            } else {
                stream::queued(token, path, file, true, progress, stop)?;
                Ok((vec![], check(path, file)?))
            }
        }
        Item::Download(path, file, dir) => {
            checked_parent(file)?;
            if *dir {
                let rows = Files::Desktop(token).list(path, false)?;
                let mut items = vec![];
                for row in rows {
                    if row.name.starts_with('.') {
                        continue;
                    }
                    valid_child(&row.name)?;
                    ensure!(items.len() < 10000, "Too many children");
                    items.push(Item::Download(
                        join(path, &row.name)?,
                        file.join(&row.name),
                        row.dir,
                    ));
                }
                std::fs::create_dir(file)?;
                Ok((items, 0))
            } else {
                stream::queued(token, path, file, false, progress, stop)?;
                Ok((vec![], check(path, file)?))
            }
        }
    }
}
fn process(token: &str, state: &Arc<Mutex<Work>>, progress: &Counter) -> Result<String> {
    loop {
        let (item, verify) = {
            let w = state.lock().unwrap();
            ensure!(
                !w.cancel,
                "Cancelled. Check the destination before retrying."
            );
            let Some(item) = w.remaining.front() else {
                return Ok(format!(
                    "{} items copied{}",
                    w.done,
                    if w.verify { " · SHA-256 checked" } else { "" }
                ));
            };
            if w.paused {
                drop(w);
                thread::sleep(Duration::from_millis(120));
                continue;
            }
            (item.clone(), w.verify)
        };
        *progress.lock().unwrap() = None;
        let (children, size) = perform(token, &item, verify, progress, state)?;
        let mut w = state.lock().unwrap();
        w.remaining.pop_front();
        w.done += 1;
        w.amount += size;
        for child in children.into_iter().rev() {
            w.remaining.push_front(child)
        }
        ensure!(w.remaining.len() <= 50000, "Queue limit reached");
    }
}
pub(super) fn run(
    token: String,
    path: String,
    state: Arc<Mutex<Work>>,
    progress: Counter,
) -> Update {
    let outcome = process(&token, &state, &progress);
    let message = match &outcome {
        Ok(s) => s.clone(),
        Err(e) => format!("{e:#}"),
    };
    {
        let mut w = state.lock().unwrap();
        w.running = false;
        if outcome.is_err() {
            w.error = message.clone()
        } else {
            w.message = message.clone()
        }
    }
    let rows = Files::Desktop(&token).list(&path, false)?;
    Ok((path, rows, message))
}
impl Browser {
    pub(in crate::dockless) fn interrupt_queue(&self) -> Option<super::Pending> {
        let mut w = self.queue.state.lock().unwrap();
        if !w.pending() {
            return None;
        }
        w.cancel = true;
        w.error = "Connection changed. Review pending paths before retrying.".into();
        Some(self.queue.state.clone())
    }
    pub(in crate::dockless) fn resume_review(&mut self, token: &str, pending: super::Pending) {
        self.source = Some(Backend::Desktop(token.to_owned()));
        self.queue.state = pending;
        self.queue.open = true;
    }
    pub(super) fn launch_batch(&mut self, token: &str) {
        if self.task.is_some() {
            return;
        }
        let state = self.queue.state.clone();
        {
            let mut w = state.lock().unwrap();
            if w.running || !w.pending() {
                return;
            }
            w.running = true;
            w.cancel = false;
            w.paused = false;
            w.error.clear();
            w.started = Some(Instant::now());
            w.amount = 0;
        }
        self.progress = Counter::default();
        let progress = self.progress.clone();
        let path = self.path.clone();
        let token = token.to_string();
        self.panes.refresh = true;
        self.task = Some(thread::spawn(move || run(token, path, state, progress)));
    }
}
impl Queue {
    pub fn sheet(
        &mut self,
        ctx: &egui::Context,
        card: &str,
        local: &Path,
        rows: &[Entry],
        counter: &Counter,
        ready: bool,
    ) -> bool {
        if !self.open {
            return false;
        }
        let mut launch = false;
        let mut w = self.state.lock().unwrap();
        let id = egui::Id::new("transfer-queue");
        let modal=egui::Modal::new(id)
            .area(egui::Modal::default_area(id).fade_in(false))
            .frame(egui::Frame::new().fill(Color32::from_rgb(30,30,45)).corner_radius(20).inner_margin(22))
            .show(ctx,|ui|{
            ui.set_width(510.);ui.spacing_mut().item_spacing.y=8.;
            ui.heading("Transfer queue");
            ui.label(format!("microSD   {card}"));
            ui.label(format!("Computer   {}",local.display()));
            ui.separator();
            if w.running || w.pending(){
                ui.strong(w.status());
                if let Some(front)=w.remaining.front(){ui.label(front.description());}
                if !w.running{
                    egui::ScrollArea::vertical().max_height(150.).show(ui,|u|{
                        for item in w.remaining.iter().skip(1){u.small(item.description());}
                    });
                }
                if let Some((done,total))=*counter.lock().unwrap(){
                    let fraction=done as f32 / total.max(1) as f32;
                    ui.add(egui::ProgressBar::new(fraction).show_percentage());
                    if let Some(start)=w.started && w.amount+done>0{
                        let rate=(w.amount+done)as f64/start.elapsed().as_secs_f64().max(0.1);
                        ui.small(format!("{:.1} MB/s · approximately {:.0} s left",rate/1e6,total.saturating_sub(done)as f64/rate));
                    }
                }
                if w.running{
                    ui.horizontal(|u|{
                        let text=if w.paused{"Resume"}else{"Pause after this file"};
                        if u.button(text).clicked(){w.paused=!w.paused;}
                        if u.button("Cancel").clicked(){w.cancel=true;}
                    });
                }else{
                    ui.colored_label(Color32::LIGHT_RED,&w.error);
                    ui.small("Check the destination before retrying. Completed items stay in place.");
                    ui.horizontal(|u|{
                        if u.add_enabled(ready,egui::Button::new("Retry pending")).clicked(){launch=true;}
                        if u.button("Skip current").clicked(){w.remaining.pop_front();}
                        if u.button("Clear queue").clicked(){*w=Work::default();}
                    });
                }
            }else{
                if !w.message.is_empty(){ui.label(&w.message);}
                if !w.error.is_empty(){ui.colored_label(Color32::LIGHT_RED,&w.error);}
                ui.horizontal(|u|{
                    if u.button("Add files…").clicked() && let Some(paths)=rfd::FileDialog::new().pick_files(){self.sources.extend(paths);}
                    if u.button("Add folder…").clicked() && let Some(folder)=rfd::FileDialog::new().pick_folder(){self.sources.push(folder);}
                    if u.button("Clear").clicked(){self.sources.clear();self.selected.clear();w.error.clear();}
                });
                ui.small("Drop files or folders to upload. Check card items to download. Hidden items are skipped inside folders. Existing files stay in place.");
                egui::ScrollArea::vertical().max_height((ctx.content_rect().height()-410.).clamp(100.,260.)).show(ui,|u|{
                    for path in &self.sources{u.label(format!("↑  {}",path.display()));}
                    for e in rows{
                        let mut yes=self.selected.contains(&e.name);
                        if u.checkbox(&mut yes,format!("↓  {}{}",e.name,if e.dir{"/"}else{""})).changed(){
                            if yes{self.selected.insert(e.name.clone());}else{self.selected.remove(&e.name);}
                        }
                    }
                });
                ui.checkbox(&mut self.verify,"Verify SHA-256 by reading each file back");
                let count=self.selected.len()+self.sources.len();
                if ui.add_enabled(ready&&count>0,egui::Button::new(format!("Start transfer  ·  {count} selected"))).clicked(){
                    let plan=(||->Result<Vec<Item>>{
                        let mut items=vec![];
                        for path in &self.sources{items.push(upload_item(path.clone(),card)?);}
                        for name in &self.selected{
                            let entry=rows.iter().find(|r|r.name==*name).context("Selection changed")?;
                            valid_child(name)?;
                            items.push(Item::Download(join(card,name)?,local.join(name),entry.dir));
                        }
                        Ok(items)
                    })();
                    match plan{Ok(items)=>{w.prepare(items,self.verify);self.selected.clear();self.sources.clear();launch=true;},Err(e)=>w.error=e.to_string()}
                }
            }
            if ui.button(if w.running{"Run in background"}else{"Close"}).clicked(){self.open=false;}
        });
        if modal.should_close() {
            self.open = false;
        }
        launch
    }
}
#[test]
fn queue_rejects_link_sources_and_invalid_paths() -> Result<()> {
    let tmp = tempfile::tempdir()?;
    let dir = tmp.path().canonicalize()?;
    let path = dir.join("source");
    std::fs::write(&path, b"test")?;
    std::os::unix::fs::symlink(&path, dir.join("link"))?;
    assert!(upload_item(dir.join("link"), "/").is_err());
    assert!(upload_item(path.clone(), "/..").is_err());
    assert!(upload_item(path, "/switch").is_ok());
    Ok(())
}

#[test]
fn reconnect_requires_review_and_does_not_carry_directory_state() {
    let old = Browser {
        path: "/switch".into(),
        ..Default::default()
    };
    old.queue.state.lock().unwrap().prepare(
        vec![Item::Upload(
            "/tmp/example".into(),
            "/switch/example".into(),
        )],
        true,
    );
    let pending = old.interrupt_queue().unwrap();
    let mut next = Browser::default();
    next.resume_review("new", pending);
    assert!(next.queue.open && next.task.is_none() && next.path.is_empty());
    let w = next.queue.state.lock().unwrap();
    assert!(w.cancel && !w.running && w.pending());
}
