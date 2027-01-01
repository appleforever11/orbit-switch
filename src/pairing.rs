use eframe::egui;
mod card;
mod setup;
#[cfg(windows)]
pub(crate) fn saved_key()->Result<[u8;32]>{setup::saved_key()}
use anyhow::{Context, Result, ensure};
use card::Card;
use mtp_rs::MtpDevice;
use serde_json::{Value, json};
use setup::action;
#[cfg(unix)]
use std::os::unix::fs::MetadataExt;
use std::{
    path::{Path, PathBuf},
    time::Duration,
};

async fn run(verb: &str, source: &str, token: &str) -> Result<Value> {
    #[cfg(windows)]
    let home=crate::platform::home()?;
    #[cfg(unix)]
    let home = std::env::home_dir().context("Missing home folder")?;
    if source != "usb" {
        let root = Path::new(source);
        #[cfg(windows)]
        let marker=crate::platform::marker(root)?;
        #[cfg(unix)]
        ensure!(
            root.parent().is_some_and(|p| p == Path::new("/Volumes")
                || p.starts_with("/media")
                || p.starts_with("/run/media")
                || p.starts_with("/mnt"))
                && root.canonicalize()? == root
                && root.metadata()?.dev() != root.parent().unwrap().metadata()?.dev(),
            "Select a mounted microSD volume at its root."
        );
        #[cfg(unix)]
        let marker = format!("card:{}:{}", root.metadata()?.dev(), root.display());
        return action(&Card::Reader(root), &home, verb, token, &marker).await;
    }
    let list: Vec<_> = MtpDevice::list_devices()?
        .into_iter()
        .filter(|d| {
            d.vendor_id == 0x057e
                && (d.product_id == 0x201d
                    || d.product
                        .as_deref()
                        .unwrap_or_default()
                        .to_lowercase()
                        .contains("switch"))
        })
        .collect();
    let [usb] = list.as_slice() else {
        anyhow::bail!(
            "Connect one Switch 2 by the bottom USB-C port. Exit the Orbit helper and start USB file transfer in hbmenu. Or choose a card reader."
        )
    };
    let dev=MtpDevice::builder().timeout(Duration::from_secs(15)).open_by_location(usb.location_id).await
        .context("Cannot open USB. Close other file sessions, Photos and other transfer apps. Leave hbmenu file transfer open.")?;
    let result = async {
        let stores = dev.storages().await?;
        let candidates: Vec<_> = stores
            .iter()
            .filter(|s| {
                let info = s.info();
                let label = info.description.to_ascii_lowercase();
                info.is_writable
                    && (label.contains("sd") || label.contains("switch") || label.is_empty())
                    && !["nand", "internal", "system", "bis", "user"]
                        .iter()
                        .any(|n| label.contains(n))
            })
            .collect();
        let [s] = candidates.as_slice() else {
            anyhow::bail!("Expected one writable microSD. Check hbmenu MTP or use a card reader.")
        };
        if verb == "prepare" {
            ensure!(
                s.info().free_space >= 12 * 1024 * 1024,
                "The microSD needs 12 MB free."
            );
        }
        let marker = format!(
            "usb:{}:{:?}:{}:{}",
            usb.location_id,
            s.id(),
            s.info().total_capacity,
            s.info().volume_identifier
        );
        action(&Card::Usb(s), &home, verb, token, &marker).await
    }
    .await;
    let close = dev.close().await;
    let value = result?;
    close.context(
        "The USB session did not close cleanly. Reconnect and check the card before proceeding.",
    )?;
    Ok(value)
}

#[derive(Default)]
pub(crate) struct Wizard {
    pub open: bool,
    source: String,
    report: Value,
    error: String,
    confirm: bool,
    inspect_only: bool,
    #[cfg(windows)]
    windows_note:String,
    job: Option<std::sync::mpsc::Receiver<Result<Value>>>,
}
impl Wizard {
    pub(crate) fn writing(&self) -> bool {
        self.job.is_some()
    }
    fn execute(&mut self, ctx: &egui::Context, verb: &'static str) {
        let source = self.source.clone();
        let token = self.report["token"].as_str().unwrap_or_default().to_owned();
        let (tx, rx) = std::sync::mpsc::channel();
        self.job = Some(rx);
        self.confirm = false;
        self.error.clear();
        self.report = Value::Null;
        let c = ctx.clone();
        std::thread::spawn(move || {
            let res = tokio::runtime::Builder::new_current_thread()
                .enable_all()
                .build()
                .map_err(anyhow::Error::from)
                .and_then(|rt| rt.block_on(run(verb, &source, &token)));
            let _ = tx.send(res);
            c.request_repaint();
        });
    }
    pub fn show(&mut self, ctx: &egui::Context, live: bool, busy: bool, status: &Value) -> bool {
        #[cfg(windows)] let _ = status;
        use eframe::egui::*;
        if let Some(rx) = &self.job {
            match rx.try_recv() {
                Ok(r) => {
                    match r {
                        Ok(v) => self.report = v,
                        Err(e) => self.error = format!("{e:#}"),
                    };
                    self.job = None;
                }
                Err(std::sync::mpsc::TryRecvError::Empty) => {
                    ctx.request_repaint_after(Duration::from_millis(60))
                }
                _ => {
                    self.job = None;
                    self.error = "Check the card again before continuing.".into();
                }
            }
        }
        let mut go = false;
        let modal=Modal::new(Id::new("Orbit pairing")).area(Modal::default_area(Id::new("Orbit pairing")).fade_in(false)).frame(Frame::new().fill(Color32::from_rgb(30,30,45)).corner_radius(20).inner_margin(22)).show(ctx,|u|{
            u.set_width(460.);
            u.heading("Set up Switch 2");
            let state=self.report["state"].as_str().unwrap_or("");
            let step=if live{4}else{match state{"fresh"=>2,"ready"|"installed"=>3,_=>1}};
            u.horizontal_wrapped(|u|{
                for (i,label) in ["1   Connect","2   Pair","3   Start Orbit","4   Check live"].iter().enumerate(){
                    u.colored_label(if i+1<=step{Color32::from_rgb(108,224,198)}else{Color32::GRAY},*label);
                    u.add_space(6.);
                }
            });
            u.separator();
            if self.job.is_some(){u.spinner();u.label("Checking files. Keep the card connected.");return;}
            if live {
                #[cfg(unix)]
                crate::eclipse::connection_check(u,status);
                #[cfg(unix)]
                u.label("Open Stream to check card writes or adjust playback. Use Files for transfers and Homebrew for installations.");
                if u.button(if cfg!(windows){"Open Files"}else{"Open Live Control"}).clicked(){go=true;}
            }else if busy{u.label("Finish the other transfer before starting setup.");}
            else{
                if !self.report.is_object(){
                    u.strong("One app on your Switch 2");
                    u.label("Orbit includes video, audio, input and file transfer. You need a compatible kaiHEN installation and a microSD card.");
                    u.label("In hbmenu start USB file transfer using the bottom USB-C port. Or power off and mount the microSD in a card reader.");
                }
                #[cfg(windows)]
                if !self.report.is_object(){
                    u.collapsing("Already paired on another computer?",|u|{
                        u.label("Choose your own orbit-drive.key to save it encrypted for this Windows account. This leaves the card and any existing pairing unchanged.");
                        if u.button("Import and protect key…").clicked()&&let Some(file)=rfd::FileDialog::new().add_filter("Orbit key",&["key"]).pick_file(){
                            self.windows_note=match setup::import_key(&file){Ok(())=>"Key saved. Open Live Control and connect.".into(),Err(e)=>e.to_string()};
                        }
                    });
                    if u.button("Check Ultrahand from a folder…").clicked()&&let Some(root)=rfd::FileDialog::new().pick_folder(){
                        self.windows_note=crate::ultrahand::local_report(&root);
                    }
                    if !self.windows_note.is_empty(){u.label(&self.windows_note);if u.button("Copy report").clicked(){u.ctx().copy_text(self.windows_note.clone())}}
                }
                if u.checkbox(&mut self.inspect_only,"Inspect an existing setup or backup without pairing").changed(){self.confirm=false;self.report=Value::Null;self.error.clear();}
                let verb=if self.inspect_only{"inventory"}else{"scan"};
                u.horizontal(|u|{
                    if u.button("Check USB card").clicked(){self.source="usb".into();self.execute(ctx,verb);}
                    if u.button("Choose mounted card…").clicked() && let Some(dir)=rfd::FileDialog::new().pick_folder(){self.source=dir.to_string_lossy().into();self.execute(ctx,verb);}
                });
                if self.report.is_object(){
                    u.label(format!("{}  ·  {} plugins",if self.source=="usb"{"USB microSD"}else{&self.source},self.report["plugins"].as_array().map_or(0,Vec::len)));
                    if let Some(plugins)=self.report["plugins"].as_array(){
                        u.collapsing("Review detected plugins",|u|{for item in plugins{u.label(item.as_str().unwrap_or_default());}});
                    }
                    let state=self.report["state"].as_str().unwrap_or("");
                    match state{
                        "inventory"=>{
                            u.strong(self.report["service"].as_str().unwrap_or_default());
                            let entries=self.report["findings"].as_array().into_iter().flatten().filter_map(Value::as_str).collect::<Vec<_>>();
                            u.label(entries.join(" · "));
                            u.small("No writes made. Back up your card before upgrading. Open Orbit in hbmenu to review a recognized upgrade or press X to review restore. Start kaiHEN normally after changes.");
                        }
                        "removed"=>{u.label("Rollback verified. Finish cleanup on the original computer.");}
                        "fresh"=>{u.label("Orbit will copy one NRO and create a private pairing on this computer and card. Use a trusted network. The service allows video, audio, input, card browsing, writes and Homebrew updates over USB-C and paired Wi-Fi.");}
                        "ready"=>{u.label("Card verified. Close USB transfer or safely eject the card. Open Orbit from hbmenu. Press A to review, release, then press A again to install. Save your game and start kaiHEN normally when ready.");}
                        "installed"=>{u.label("Installed on the card. Close MTP, start kaiHEN normally and check your connection.");}
                        "clean"=>{u.label("Cleanup verified.");}
                        _=>{u.label("Incomplete setup. Review the card and use the original computer for recovery.");}
                    }
                    if matches!(state,"ready"|"installed"){
                        u.strong("Connect after startup");
                        u.label(if cfg!(windows){"Exit hbmenu file transfer. Connect with WinUSB or enter the console IPv4 address for Wi-Fi."}else{"Exit hbmenu file transfer. Use the bottom USB-C port or choose Wi-Fi → Find Switch on the same network."});
                        if u.button(if cfg!(windows){"Continue to connection"}else{"Check in Live Control"}).clicked(){go=true;}
                    }
                    if !matches!(state,"clean"|"inventory"){
                        let start=state=="fresh";
                        if self.confirm{
                            u.label(if start{"Write the verified helper and pairing files to this card?"}else{"Remove only matching setup files and this computer’s setup pairing? This cannot be undone."});
                            u.horizontal(|u|{
                                if u.button("Confirm").clicked(){self.execute(ctx,if start{"prepare"}else{"undo"});}
                                if u.button("Cancel").clicked(){self.confirm=false;}
                            });
                        }else if u.button(if start{"Prepare & pair…"}else if state=="removed"{"Finish cleanup…"}else{"Review rollback…"}).clicked(){self.confirm=true;}
                    }
                }
                if !self.report.is_object(){
                    u.separator();
                    if u.button(if cfg!(windows){"Already paired? Return to Files"}else{"Already paired? Open Live Control"}).clicked(){go=true;}
                }
                if !self.error.is_empty(){u.colored_label(Color32::LIGHT_RED,&self.error);}
            }
            u.separator();
            if u.button("Close").clicked(){self.open=false;}
        });
        if go || !self.writing() && modal.should_close() {
            self.open = false;
        }
        if !self.open {
            self.confirm = false;
            self.report = Value::Null;
            self.error.clear();
        }
        go
    }
}

#[cfg(all(test, target_os = "macos"))]
mod tests;

#[cfg(windows)]
pub fn check_fixture()->Result<()> {
    let card_dir=tempfile::tempdir()?;
    let user=tempfile::tempdir()?;
    let root=card_dir.path();
    let home=user.path();
    let card=Card::Reader(root);
    std::fs::create_dir_all(root.join("kaihen/plugins/nx-ovlloader"))?;
    std::fs::create_dir(root.join("switch"))?;
    let sentinel=root.join("kaihen/plugins/nx-ovlloader/nx-ovlloader.nso");
    std::fs::write(&sentinel,b"unchanged")?;
    tokio::runtime::Builder::new_current_thread().enable_all().build()?.block_on(async {
        let scan=action(&card,home,"scan","","fixture").await?;
        ensure!(scan["state"]=="fresh","Unexpected initial state");
        let token=scan["token"].as_str().unwrap();
        ensure!(action(&card,home,"prepare",token,"different-card").await.is_err(),"Stale approval accepted");
        let ready=action(&card,home,"prepare",token,"fixture").await?;
        ensure!(ready["state"]=="ready","Pairing failed");
        let ticket=std::fs::read(root.join("switch/OrbitStorage/Pairing.bin"))?;
        let secret=std::fs::read(home.join(".orbit-usb/orbit-drive.key"))?;
        ensure!(ticket.len()==32 && secret!=ticket && crate::platform::protect(&secret,false)?==ticket,"Invalid DPAPI round trip");
        ensure!(action(&card,home,"prepare",token,"fixture").await.is_err(),"Duplicate setup allowed");
        action(&card,home,"undo",ready["token"].as_str().unwrap(),"fixture").await?;
        ensure!(!root.join("switch/OrbitStorage").exists() && !home.join(".orbit-usb/orbit-drive.key").exists() && std::fs::read(sentinel)?==b"unchanged","Failed cleanup");
        Ok(())
    })
}
