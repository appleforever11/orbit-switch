//! Read the status of our own FSKit module. Only the user can enable it.
use super::*;
use block2::RcBlock;
use objc2::{
    msg_send,
    rc::Retained,
    runtime::{AnyClass, AnyObject},
    sel,
};
use objc2_foundation::{NSArray, NSBundle, NSError, NSString};
const MODULE: &str = "io.github.appleforever11.orbit-switch.filesystem";

#[derive(Default, Clone, Copy, PartialEq, Debug)]
pub enum Status {
    #[default]
    Checking,
    Unsupported,
    Disabled,
    Enabled,
    Unknown,
}

fn client() -> Option<Retained<AnyObject>> {
    let framework = NSBundle::bundleWithPath(&NSString::from_str(
        "/System/Library/Frameworks/FSKit.framework",
    ))?;
    // SAFETY: load only the system framework. FSClient.h exposes a retained
    // singleton through +sharedInstance. Older systems may lack the class.
    unsafe {
        if !framework.load() {
            return None;
        }
        let class = AnyClass::get(c"FSClient")?;
        msg_send![class, sharedInstance]
    }
}

fn supported() -> bool {
    static OK: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *OK.get_or_init(|| {
        std::process::Command::new("/usr/bin/sw_vers")
            .arg("-productVersion")
            .output()
            .ok()
            .and_then(|out| {
                String::from_utf8_lossy(&out.stdout)
                    .split('.')
                    .next()?
                    .parse::<u32>()
                    .ok()
            })
            .is_some_and(|major| major >= 26)
    })
}

pub fn status() -> Status {
    if !supported() {
        return Status::Unsupported;
    }
    let Some(client) = client() else {
        return Status::Unknown;
    };
    let (tx, rx) = std::sync::mpsc::channel();
    // SAFETY: callback arguments are borrowed for the duration of the
    // completion. Only the status enum leaves the callback.
    let reply = RcBlock::new(
        move |modules: *mut NSArray<AnyObject>, error: *mut NSError| {
            let mut status = Status::Unknown;
            if error.is_null()
                && let Some(items) = unsafe { modules.as_ref() }
            {
                for item in items.iter() {
                    let id: Retained<NSString> = unsafe { msg_send![&*item, bundleIdentifier] };
                    if id.to_string() == MODULE {
                        let enabled: bool = unsafe { msg_send![&*item, isEnabled] };
                        status = if enabled {
                            Status::Enabled
                        } else {
                            Status::Disabled
                        };
                        break;
                    }
                }
            }
            let _ = tx.send(status);
        },
    );
    unsafe {
        let _: () = msg_send![&*client,fetchInstalledExtensionsWithCompletionHandler:&*reply];
    }
    rx.recv_timeout(Duration::from_secs(4))
        .unwrap_or(Status::Unknown)
}

fn settings() -> bool {
    // The dedicated settings API was added in macOS 27.
    if let Some(client) = client() {
        unsafe {
            let available: bool =
                msg_send![&*client,respondsToSelector:sel!(openFileSystemExtensionsSettings)];
            if available && msg_send![&*client, openFileSystemExtensionsSettings] {
                return true;
            }
        }
    }
    std::process::Command::new("/usr/bin/open")
        .arg("x-apple.systempreferences:com.apple.LoginItems-Settings.extension")
        .spawn()
        .is_ok()
}

#[derive(Default)]
pub struct Setup {
    pub(super) status: Status,
    checking: bool,
    retry: bool,
    next: Option<Instant>,
    until: Option<Instant>,
}

impl App {
    pub(super) fn finder_tick(&mut self) {
        if self.shot.is_some() {
            return;
        }
        let now = Instant::now();
        if self.browser.mount.is_some() || self.browser.ejected {
            self.finder.retry = false;
        }
        if self.finder.retry
            && !self.browser.busy
            && !self.browser.mounting
            && self.browser.mount.is_none()
            && !self.browser.ejected
            && self.finder.status == Status::Enabled
        {
            self.finder.retry = false;
            if let Some(sd) = self
                .browser
                .drives
                .iter()
                .find(|d| d.is_sd() && matches!(d.source, Source::Usb { .. }))
                .cloned()
            {
                self.connect(sd.source);
            }
        }
        if self.finder.checking {
            return;
        }
        if let Some(next) = self.finder.next {
            if self.finder.until.is_none_or(|end| now > end) {
                return;
            }
            if now < next {
                self.ui_ctx.request_repaint_after(next - now);
                return;
            }
        }
        self.finder.checking = true;
        self.background(|| Message::Finder(objc2::rc::autoreleasepool(|_| status())));
    }
    pub(super) fn finder_result(&mut self, state: Status) {
        self.finder.checking = false;
        self.finder.status = state;
        self.finder.next = Some(Instant::now() + Duration::from_secs(2));
        if state == Status::Enabled || state == Status::Unsupported {
            self.finder.until = None;
        }
        if !self.prefs.finder_intro && self.shot.is_none() && state != Status::Checking {
            self.prefs.finder_intro = true;
            if matches!(state, Status::Disabled | Status::Unknown)
                && self.panel.is_none()
                && self.browser.mount.is_none()
            {
                self.open(Panel::Welcome);
            }
        }
    }
    pub(super) fn finder_setup(&mut self, ui: &mut Ui) {
        let status = if self.browser.mount.is_some() {
            Status::Enabled
        } else {
            self.finder.status
        };
        ui.separator();
        ui.label(RichText::new("Your microSD in Finder").font(bold(16.)));
        match status {
            Status::Unsupported => note(
                ui,
                "Use Files → Mount in Finder. Orbit uses this Mac’s built-in WebDAV client for USB-C and paired Wi-Fi. Keep Orbit open while mounted.",
            ),
            Status::Checking if self.shot.is_none() => note(ui, "Checking the Orbit extension…"),
            Status::Enabled => {
                ui.colored_label(
                    OK,
                    if self.browser.mount.is_some() {
                        "microSD ready in Finder → Locations"
                    } else {
                        "Extension enabled · Waiting for the microSD"
                    },
                );
                note(
                    ui,
                    "Keep Orbit open. Eject before changing connection or unplugging.",
                );
                if let Some(volume) = &self.browser.mount
                    && ui.button("Open in Finder").clicked()
                    && let Err(e) = volume.show()
                {
                    self.notice = e.to_string();
                }
            }
            _ => {
                note(
                    ui,
                    "Built-in WebDAV is available in Files without an extension. Optional OrbitFS setup for USB file sharing follows.",
                );
                note(
                    ui,
                    "1. Open System Settings. If needed, choose General → Login Items & Extensions → File System Extensions.",
                );
                note(
                    ui,
                    "2. Turn on OrbitFS (or Orbit) and approve the prompt. Leave Orbit open and start USB file sharing on your Switch.",
                );
                if self.finder.until.is_some_and(|end| end > Instant::now()) {
                    ui.horizontal(|ui| {
                        ui.spinner();
                        note(
                            ui,
                            "Waiting for macOS approval. Orbit will reconnect automatically.",
                        );
                    });
                } else if self.finder.retry && !self.finder.checking {
                    note(
                        ui,
                        "Orbit hasn’t detected the extension yet. Check the switch in System Settings and try again.",
                    );
                }
                ui.horizontal_wrapped(|ui| {
                    if ui.button("Open System Settings…").clicked() {
                        if settings() {
                            self.finder.until = Some(Instant::now() + Duration::from_secs(180));
                            self.finder.next = Some(Instant::now() + Duration::from_secs(2));
                            self.finder.retry = true;
                            self.ui_ctx.request_repaint_after(Duration::from_secs(2));
                        } else {
                            self.notice =
                                "Open System Settings → General → Login Items & Extensions.".into();
                        }
                    }
                    if ui.button("Check again").clicked() {
                        self.finder.next = None;
                        self.finder.retry = true;
                        self.ui_ctx.request_repaint();
                    }
                });
            }
        }
    }
}
