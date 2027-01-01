use anyhow::{Context, Result, ensure};
use eframe::egui::{self, Color32, RichText};
use serde_json::Value;
use sha2::{Digest, Sha256};
use std::{
    io::{Read, Write},
    net::{Ipv4Addr, TcpStream},
    path::PathBuf,
    sync::{Mutex, mpsc},
    thread,
    time::Duration,
};
mod library {
    pub fn allowed_name(n: &str) -> bool {
        !n.starts_with('.')
            && !n.to_lowercase().ends_with(".keys")
            && crate::drive::join("/", n).is_ok()
    }
}
static KEY: Mutex<Option<[u8; 32]>> = Mutex::new(None);
fn pairing_key() -> Result<[u8; 32]> {
    KEY.lock()
        .unwrap()
        .context("Choose the 32-byte Orbit pairing key for this console first.")
}
fn read_key(p: PathBuf) -> Result<()> {
    let (mut f, n) = drive::source(&p)?;
    ensure!(n == 32, "Choose the original 32-byte orbit-drive.key");
    let mut key = [0; 32];
    f.read_exact(&mut key)?;
    ensure!(key != [0; 32], "Invalid key");
    *KEY.lock().unwrap() = Some(key);
    Ok(())
}
// Orbit 1.08 creates a fresh file session on the authenticated video channel.
// Discard media while the file window owns the connection.
struct Session {
    drive: drive::Drive,
    channel: Option<TcpStream>,
}
impl Drop for Session {
    fn drop(&mut self) {
        if let Some(s) = &self.channel {
            let _ = s.shutdown(std::net::Shutdown::Both);
        }
    }
}
fn connect(host: &str) -> Result<Session> {
    let key = pairing_key()?;
    if host.is_empty() {
        return Ok(Session {
            drive: drive::Drive::open_for(None, false)?,
            channel: None,
        });
    }
    let ip: Ipv4Addr = host.parse().context("Enter a local IPv4 address")?;
    ensure!(ip.is_private(), "Use a private LAN");
    let mut stream = TcpStream::connect_timeout(&(ip, 9091).into(), Duration::from_secs(4))?;
    stream.set_read_timeout(Some(Duration::from_secs(6)))?;
    stream.set_write_timeout(Some(Duration::from_secs(4)))?;
    use aws_lc_rs::hmac;
    use chacha20poly1305::{
        KeyInit, XChaCha20Poly1305,
        aead::{Aead, Payload},
    };
    let mut msg = [0u8; 69];
    stream.read_exact(&mut msg[..37])?;
    ensure!(&msg[..5] == b"OWF6C", "Requires Orbit service 1.08");
    getrandom::fill(&mut msg[37..]).map_err(|_| anyhow::anyhow!("No random source"))?;
    let k = hmac::Key::new(hmac::HMAC_SHA256, &key);
    stream.write_all(&msg[37..])?;
    stream.write_all(hmac::sign(&k, &msg).as_ref())?;
    msg[4] = b'V';
    let cipher = XChaCha20Poly1305::new_from_slice(hmac::sign(&k, &msg).as_ref()).unwrap();
    msg[4] = b'F';
    let file_key = hmac::sign(&k, &msg).as_ref().try_into().unwrap();
    let keep = stream.try_clone()?;
    let mut packet = move |seq: u64| -> Result<()> {
        let mut size = [0; 4];
        stream.read_exact(&mut size)?;
        let n = u32::from_le_bytes(size) as usize;
        ensure!((1..=65536).contains(&n), "Invalid media record");
        let mut data = vec![0; n + 16];
        stream.read_exact(&mut data)?;
        let mut nonce = [0; 24];
        nonce[..8].copy_from_slice(&seq.to_le_bytes());
        cipher
            .decrypt(
                (&nonce).into(),
                Payload {
                    msg: &data,
                    aad: &size,
                },
            )
            .map_err(|_| anyhow::anyhow!("Wi-Fi authentication failed"))?;
        Ok(())
    };
    packet(0)?;
    thread::spawn(move || {
        for seq in 1..u64::MAX {
            if packet(seq).is_err() {
                break;
            }
        }
    });
    let mut d = match drive::Drive::wireless(ip, file_key, true) {
        Ok(d) => d,
        Err(e) => {
            let _ = keep.shutdown(std::net::Shutdown::Both);
            return Err(e);
        }
    };
    d.verified_service = true;
    Ok(Session {
        drive: d,
        channel: Some(keep),
    })
}
enum Action {
    Connect(String),
    List(String),
    Get(String, PathBuf),
    Put(PathBuf),
    Probe,
    Inspect,
    Disconnect,
}
struct Report {
    folder: String,
    rows: Vec<drive::Entry>,
    msg: String,
    online: bool,
}
fn run(rx: mpsc::Receiver<Action>, tx: mpsc::Sender<Report>, ctx: egui::Context) {
    let mut session = None;
    let mut folder = "/".to_string();
    for a in rx {
        let result =
            (|| -> Result<(Vec<drive::Entry>, String)> {
                let mut msg = "Connected".to_string();
                let mut next = folder.clone();
                match a {
                    Action::Disconnect => {
                        session = None;
                        return Ok((vec![], "Disconnected".into()));
                    }
                    Action::Connect(host) => {
                        session = None;
                        session = Some(connect(&host)?);
                        next = "/".into()
                    }
                    _ => {
                        let d = &mut session.as_mut().context("Connect first")?.drive;
                        match a {
                            Action::List(p) => next = p,
                            Action::Inspect => {
                                msg = ultrahand::report(|relative, expected| {
                                    let path = format!("/{relative}");
                                    let n = d.file_size(&path).ok()?;
                                    if n != expected {
                                        return Some((n, String::new()));
                                    }
                                    let digest = d.checksum(&path).ok()?;
                                    Some((n, digest.iter().map(|b| format!("{b:02x}")).collect()))
                                });
                            }
                            Action::Probe => {
                                d.probe()?;
                                msg = "Temporary card test passed".into()
                            }
                            Action::Get(p, out) => {
                                d.get(&p, &out)?;
                                msg = "Download complete".into()
                            }
                            Action::Put(p) => {
                                let name = p
                                    .file_name()
                                    .and_then(|v| v.to_str())
                                    .context("Invalid name")?;
                                ensure!(
                                    library::allowed_name(name)
                                        && !name.eq_ignore_ascii_case("orbit-drive.key"),
                                    "Restricted name"
                                );
                                let dest = drive::join(&folder, name)?;
                                ensure!(
                                    !d.list(&folder)?.iter().any(|e| names::nfc(&e.name)
                                        .eq_ignore_ascii_case(&names::nfc(name))),
                                    "Destination already exists"
                                );
                                let (mut f, len) = drive::source(&p)?;
                                let mut hash = Sha256::new();
                                std::io::copy(&mut f, &mut hash)?;
                                use std::io::Seek;
                                f.rewind()?;
                                d.upload_from(&dest, len, &mut f)?;
                                ensure!(
                                    d.checksum(&dest)? == <[u8; 32]>::from(hash.finalize()),
                                    "Readback mismatch. Inspect the file before retrying."
                                );
                                msg = "Uploaded and verified with SHA-256".into()
                            }
                            _ => unreachable!(),
                        }
                    }
                }
                let mut rows = session
                    .as_mut()
                    .context("Disconnected")?
                    .drive
                    .list(&next)?;
                rows.sort_by_cached_key(|r| (!r.dir, r.name.to_lowercase()));
                folder = next;
                Ok((rows, msg))
            })();
        let (rows, msg) = result.unwrap_or_else(|e| {
            session = None;
            (vec![], format!("{e:#}"))
        });
        if tx
            .send(Report {
                folder: folder.clone(),
                rows,
                msg,
                online: session.is_some(),
            })
            .is_err()
        {
            break;
        }
        ctx.request_repaint();
    }
}
struct App {
    tx: mpsc::Sender<Action>,
    rx: mpsc::Receiver<Report>,
    state: Report,
    busy: bool,
    ip: String,
    wifi: bool,
    key: bool,
}
impl App {
    fn send(&mut self, a: Action) {
        self.busy = self.tx.send(a).is_ok();
        if !self.busy {
            self.state.msg = "Transfer worker closed. Reopen Orbit.".into()
        }
    }
}
impl eframe::App for App {
    fn update(&mut self, ctx: &egui::Context, _: &mut eframe::Frame) {
        if let Ok(r) = self.rx.try_recv() {
            self.state = r;
            self.busy = false;
        }
        let accent = Color32::from_rgb(138, 216, 249);
        egui::CentralPanel::default().frame(egui::Frame::new().fill(Color32::from_rgb(19,21,32)).inner_margin(24)).show(ctx,|ui|{
 ui.spacing_mut().item_spacing=egui::vec2(10.,10.);
 ui.horizontal(|ui|{
 ui.label(RichText::new("Orbit").size(30.).strong());
 ui.label(RichText::new("Windows 11   /   Files preview").color(accent));
 });
 ui.separator();
 let mut action=None;
 ui.add_enabled_ui(!self.busy,|ui|{
 if !self.state.online{
 if ui.button("Check Ultrahand from card or folder…").clicked()
 && let Some(root)=rfd::FileDialog::new().set_title("Choose the root containing switch and kaihen").pick_folder(){
 self.state.msg=ultrahand::report(|relative,expected|{
 let path=root.join(relative);
 let(mut f,n)=drive::source(&path).ok()?;
 if n!=expected{return Some((n,String::new()))}
 let mut h=Sha256::new();
 std::io::copy(&mut (&mut f).take(expected+1),&mut h).ok()?;
 Some((n,format!("{:x}",h.finalize())))
 });
 }
 ui.small("Read-only Switch 2 file check. Select the microSD root or a copy. No pairing needed.");
 ui.separator();
 ui.heading("Connect your Switch 2");
 ui.label("Use Orbit 1.08 on a paired console. Disconnect other receivers before connecting here.");
 ui.horizontal(|ui|{
 if ui.button(if self.key{"Change pairing key"}else{"Choose pairing key…"}).clicked()
 && let Some(p)=rfd::FileDialog::new().add_filter("Orbit pairing key",&["key"]).pick_file(){
 match read_key(p){Ok(())=>{self.key=true;self.state.msg="Key loaded for this session".into()},Err(e)=>self.state.msg=e.to_string()}
 }
 ui.label("The key stays in memory until you close Orbit.");
 });
 ui.horizontal(|ui|{
 ui.selectable_value(&mut self.wifi,false,"USB-C");
 ui.selectable_value(&mut self.wifi,true,"Wi-Fi");
 if self.wifi{ui.add(egui::TextEdit::singleline(&mut self.ip).hint_text("Console IPv4 address").desired_width(160.));}
 if ui.add_enabled(self.key && (!self.wifi||!self.ip.trim().is_empty()),egui::Button::new("Connect")).clicked(){
 action=Some(Action::Connect(if self.wifi{self.ip.trim().into()}else{String::new()}))}
 });
 if !self.wifi{ui.small("USB-C requires WinUSB on the Orbit file interface. Use Wi-Fi if the interface is unavailable.");}
 }else{
 ui.horizontal_wrapped(|ui|{
 if ui.add_enabled(self.state.folder!="/",egui::Button::new("Up")).clicked(){
 let parent=self.state.folder.rsplit_once('/').unwrap().0;
 action=Some(Action::List(if parent.is_empty(){"/".into()}else{parent.into()}))}
 if ui.button("Refresh").clicked(){action=Some(Action::List(self.state.folder.clone()))}
 if ui.button("Upload new file…").clicked() && let Some(p)=rfd::FileDialog::new().pick_file(){action=Some(Action::Put(p))}
 if ui.button("Check Ultrahand").clicked(){action=Some(Action::Inspect)}
 if ui.button("Test card").on_hover_text("Writes, reads and removes 32 temporary bytes").clicked(){action=Some(Action::Probe)}
 if ui.button("Disconnect").clicked(){action=Some(Action::Disconnect)}
 });
 ui.label(RichText::new(format!("{}    microSD  {}",if self.wifi{"Wi-Fi"}else{"USB-C"},self.state.folder)).color(accent));
 }
 });
 ui.separator();
 if self.busy{ui.horizontal(|ui|{ui.spinner();ui.label("Working… Leave the console connected.");});ctx.request_repaint_after(Duration::from_millis(120));}
 else{ui.label(&self.state.msg);
 if self.state.msg.starts_with("Ultrahand 2.7.0") && ui.button("Copy report").clicked(){ctx.copy_text(self.state.msg.clone());}}
 ui.add_enabled_ui(!self.busy,|ui|{
 egui::ScrollArea::vertical().auto_shrink([false,false]).show(ui,|ui|{
 for e in &self.state.rows{
 let Ok(p)=drive::join(&self.state.folder,&e.name) else{continue};
 ui.horizontal(|ui|{
 if e.dir{
 if ui.button("Open").clicked(){action=Some(Action::List(p));}
 }else{
 if ui.button("Download…").clicked() && let Some(out)=rfd::FileDialog::new().set_file_name(&e.name).save_file(){action=Some(Action::Get(p,out))}
 ui.small(format!("{} B",e.size));
 }
 ui.label(&e.name);
 });
 }
 });});
 if let Some(a)=action{self.send(a)}
 });
    }
}
fn main() -> eframe::Result {
    let mut options = eframe::NativeOptions::default();
    options.viewport = options
        .viewport
        .with_inner_size([850., 590.])
        .with_min_inner_size([630., 420.]);
    if let Ok(icon) =
        eframe::icon_data::from_png_bytes(include_bytes!("../../assets/Orbit-192.png"))
    {
        options.viewport = options.viewport.with_icon(icon)
    }
    eframe::run_native(
        "Orbit • Windows Files Preview",
        options,
        Box::new(|cc| {
            cc.egui_ctx.set_visuals(egui::Visuals::dark());
            let (ctx, (tx, commands), (reports, rx)) =
                (cc.egui_ctx.clone(), mpsc::channel(), mpsc::channel());
            thread::spawn(move || run(commands, reports, ctx));
            Ok(Box::new(App {
                tx,
                rx,
                ip: String::new(),
                wifi: false,
                key: false,
                busy: false,
                state: Report {
                    folder: "/".into(),
                    online: false,
                    rows: vec![],
                    msg: "Select your existing orbit-drive.key to begin.".into(),
                },
            }))
        }),
    )
}
