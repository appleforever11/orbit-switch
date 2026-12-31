use super::*;
use crate::dockless::recovery::{self, Record};
use crate::library::units;
use std::sync::mpsc;

#[derive(Default)]
pub(crate) struct Manager {
    pub open: bool,
    token: String,
    rows: Vec<Record>,
    selected: Option<usize>,
    query: String,
    message: String,
    restore: String,
    confirm: Option<Action>,
    job: Option<mpsc::Receiver<anyhow::Result<(Vec<Record>, String)>>>,
    keep: bool,
    failed: bool,
}
enum Action {
    Refresh,
    Restore(Record, String),
    Delete(Vec<Record>),
    Export(Record, PathBuf),
    Verify(Record),
}
fn execute(token: &str, action: Action) -> anyhow::Result<(Vec<Record>, String)> {
    let mut verified = None;
    let message = match action {
        Action::Refresh => String::new(),
        Action::Verify(r) => {
            let hash = recovery::request(token, json!({"action":"recovery_verify","path":r.path}))?;
            verified = Some((r.id, hash.as_str().unwrap_or_default().to_owned()));
            "Readback verified".into()
        }
        Action::Export(r, to) => {
            recovery::export(token, &r, &to)?;
            format!("Verified export · {}", to.display())
        }
        Action::Restore(r, to) => {
            recovery::request(
                token,
                json!({"action":"recovery_restore","path":r.path,"hash":r.sha256,"to":to}),
            )?;
            format!("Restored and verified {to}. Backup retained.")
        }
        Action::Delete(rows) => {
            let count = rows.len();
            for (index, r) in rows.iter().enumerate() {
                recovery::request(
                    token,
                    json!({"action":"recovery_delete","path":r.path,"hash":r.sha256}),
                )
                .map_err(|e| {
                    anyhow::anyhow!("{index} confirmed deletions. Refresh before retrying. {e:#}")
                })?;
            }
            format!("Removed {count} verified backups")
        }
    };
    let mut rows: Vec<Record> =
        serde_json::from_value(recovery::request(token, json!({"action":"recovery_list"}))?)?;
    if let Some((id, hash)) = verified
        && let Some(row) = rows.iter_mut().find(|r| r.id == id)
    {
        row.sha256 = hash;
    }
    Ok((rows, message))
}
fn title(r: &Record) -> String {
    if !r.app.is_empty() {
        format!("{} {}", r.app, r.version)
    } else if !r.original.is_empty() {
        r.original
            .rsplit('/')
            .next()
            .unwrap_or_default()
            .to_string()
    } else {
        format!("Unidentified · {}", r.id)
    }
}
fn date(r: &Record) -> String {
    if r.created > 0
        && let Some(t) = chrono::DateTime::from_timestamp(r.created, 0)
    {
        return t
            .with_timezone(&chrono::Local)
            .format("%Y-%m-%d %H:%M")
            .to_string();
    }
    "Unknown date".into()
}
impl Manager {
    pub fn busy(&self) -> bool {
        self.job.is_some()
    }
    pub fn begin(&mut self, ctx: &Context, token: String) {
        *self = Self {
            open: true,
            token,
            keep: recovery::keep_successful(),
            ..Default::default()
        };
        self.submit(ctx, Action::Refresh);
    }
    fn submit(&mut self, ctx: &Context, action: Action) {
        let token = self.token.clone();
        let ctx = ctx.clone();
        let (tx, rx) = mpsc::channel();
        self.job = Some(rx);
        self.confirm = None;
        self.failed = false;
        std::thread::spawn(move || {
            let _ = tx.send(execute(&token, action));
            ctx.request_repaint();
        });
    }
    pub fn show(&mut self, ctx: &Context, token: Option<String>, can_delete: bool) {
        if token.as_ref() != Some(&self.token) && !self.busy() {
            *self = Default::default();
            return;
        }
        if let Some(job) = &self.job {
            match job.try_recv() {
                Ok(Ok((rows, msg))) => {
                    self.rows = rows;
                    self.message = msg;
                    self.selected = None;
                    self.job = None;
                }
                Ok(Err(e)) => {
                    self.failed = true;
                    self.rows.clear();
                    self.selected = None;
                    self.message = format!("{e:#}");
                    self.job = None;
                }
                Err(mpsc::TryRecvError::Empty) => {
                    ctx.request_repaint_after(Duration::from_millis(100))
                }
                Err(_) => {
                    self.message =
                        "Operation interrupted. Refresh to confirm the card state.".into();
                    self.job = None;
                    self.failed = true;
                }
            }
        }
        let mut run = None;
        let id = Id::new("Orbit Recovery");
        let modal=Modal::new(id).area(Modal::default_area(id).fade_in(false))
            .frame(Frame::new().fill(Color32::from_rgb(28,28,44)).corner_radius(20).inner_margin(22)).show(ctx,|u|{
            u.set_width((ctx.content_rect().width()-90.).clamp(480.,680.));
            u.horizontal(|u|{
                u.heading("Recovery");
                u.colored_label(JADE,format!("{} files    ·    {}",self.rows.len(),units(self.rows.iter().map(|r|r.bytes).sum())));
                u.with_layout(Layout::right_to_left(Align::Center),|u|{if u.add_enabled(!self.busy(),Button::new("Close")).clicked(){self.open=false;}});
            });
            u.separator();
            if self.busy(){u.horizontal(|u|{u.spinner();u.label("Checking the microSD. Keep Orbit connected.");});return;}
            if let Some(review)=&self.confirm{
                match review{
                    Action::Restore(row,to)=>{u.strong(format!("Restore {} to {to}?",title(row)));u.label("Only a new destination is allowed. The backup stays in Recovery.");}
                    Action::Delete(rows)=>{u.strong(format!("Permanently delete {} card backups?",rows.len()));
                        ScrollArea::vertical().max_height(230.).show(u,|u|{for r in rows{u.label(format!("{}  ·  {}  ·  {}",title(r),date(r),units(r.bytes)));}});
                        u.colored_label(GOLD,"This cannot be undone. Export any copies you want to keep first.");}
                    _=>{}
                }
                u.horizontal(|u|{
                    if u.button("Cancel").clicked(){self.confirm=None;}
                    if u.button("Confirm").clicked(){run=self.confirm.take();}
                });return;
            }
            let mut cleanup=!self.keep;
            if u.checkbox(&mut cleanup,"Remove temporary rollback copies after a verified install").changed(){
                match recovery::set_keep(!cleanup){Ok(())=>self.keep=!cleanup,Err(e)=>{self.failed=true;self.message=e.to_string();}}
            }
            u.small("Failed installs and items moved to Recovery are kept. Mac exports are unaffected.");
            if !can_delete{u.colored_label(GOLD,"Update OrbitDrive to USB 1.08 or Wi-Fi protocol 6 for verified cleanup.");}
            if !self.message.is_empty(){u.colored_label(if self.failed{ROSE}else{JADE},&self.message);}
            u.separator();
            u.horizontal(|u|{
                u.add(TextEdit::singleline(&mut self.query).hint_text("Filter by name or original path").desired_width(230.));
                if u.button("Refresh").clicked(){run=Some(Action::Refresh);}
                let limit=chrono::Utc::now().timestamp()-30*86400;
                let old:Vec<_>=self.rows.iter().filter(|r|r.created>0 && r.created<limit&&!r.sha256.is_empty()).cloned().collect();
                if u.add_enabled(can_delete&&!old.is_empty(),Button::new("Review older than 30 days")).clicked(){self.confirm=Some(Action::Delete(old));}
            });
            if self.rows.is_empty()&&!self.failed{
                u.add_space(26.);u.vertical_centered(|u|{u.strong("No backups on this card");u.label("Interrupted updates and files you set aside will appear here.");});u.add_space(24.);
            }
            let q=self.query.to_lowercase();
            ScrollArea::vertical().max_height((ctx.content_rect().height()-460.).clamp(92.,290.)).show(u,|u|{
                for (i,r) in self.rows.iter().enumerate(){
                    if !q.is_empty()&&!format!("{} {}",title(r),r.original).to_lowercase().contains(&q){continue;}
                    let text=format!("{}    ·    {}    ·    {}    ·    {}",title(r),r.reason,date(r),units(r.bytes));
                    if u.selectable_label(self.selected==Some(i),text).clicked(){
                        self.selected=Some(i);self.restore=if r.confirmed{r.original.clone()}else{String::new()};
                    }
                }
            });
            if let Some(r)=self.selected.and_then(|i|self.rows.get(i)).cloned(){
                u.separator();
                u.label(format!("{}  ·  {}",r.actor,r.original));
                u.small(&r.path);
                u.small(format!("SHA-256  {}",r.sha256));
                u.horizontal(|u|{u.label("Restore to");u.text_edit_singleline(&mut self.restore);});
                u.horizontal_wrapped(|u|{
                    if u.button("Verify").clicked(){run=Some(Action::Verify(r.clone()));}
                    let known=r.sha256.len()==64;
                    if u.add_enabled(known,Button::new("Export…")).clicked() && let Some(p)=rfd::FileDialog::new().set_file_name(format!("Orbit-{}.bak",r.id)).save_file(){run=Some(Action::Export(r.clone(),p));}
                    if u.add_enabled(known && self.restore.starts_with('/'),Button::new("Restore…")).clicked(){self.confirm=Some(Action::Restore(r.clone(),self.restore.clone()));}
                    if u.add_enabled(known&&can_delete,Button::new("Delete…")).clicked(){self.confirm=Some(Action::Delete(vec![r]));}
                });
            }
        });
        if modal.should_close() && !self.busy() {
            self.open = false;
        }
        if let Some(action) = run {
            self.submit(ctx, action);
        }
    }
}
