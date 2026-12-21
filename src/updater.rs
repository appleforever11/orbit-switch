//! Sparkle 2's public Objective-C interface. A source build or screenshot can
//! run without a framework. Never search the working directory or /Library.
use objc2::{
    MainThreadMarker, msg_send,
    rc::{Allocated, Retained},
    runtime::{AnyClass, AnyObject},
    sel,
};
use objc2_app_kit::{NSApplication, NSMenu, NSMenuItem};
use objc2_foundation::{NSBundle, NSError, NSString};
use std::ptr;

pub struct Updater {
    _framework: Retained<NSBundle>,
    _controller: Retained<AnyObject>,
    updater: Retained<AnyObject>,
    menu_item: Option<(Retained<NSMenu>, Retained<NSMenuItem>)>,
}

impl Updater {
    pub fn start() -> Option<Self> {
        let main = MainThreadMarker::new()?;
        let host = NSBundle::mainBundle();
        if host.bundleIdentifier()?.to_string() != "io.github.appleforever11.orbit-switch" {
            return None;
        }
        let path = host
            .privateFrameworksPath()?
            .stringByAppendingPathComponent(&NSString::from_str("Sparkle.framework"));
        let framework = NSBundle::bundleWithPath(&path)?;
        if framework.bundleIdentifier()?.to_string() != "org.sparkle-project.Sparkle" {
            return None;
        }
        // SAFETY: the release build signs the embedded framework and uses
        // hardened runtime library validation. Types below correspond to
        // SPUStandardUpdaterController.h and SPUUpdater.h. Both delegates are
        // nullable. Keep the controller and framework alive for the app menu.
        let (controller, updater) = unsafe {
            if !framework.load() {
                return None;
            }
            let class = AnyClass::get(c"SPUStandardUpdaterController")?;
            let obj: Allocated<AnyObject> = msg_send![class, alloc];
            let nil = ptr::null::<AnyObject>();
            let controller: Retained<AnyObject> = msg_send![obj,
                initWithStartingUpdater: false, updaterDelegate: nil, userDriverDelegate: nil
            ];
            let updater: Retained<AnyObject> = msg_send![&*controller, updater];
            let mut error: *mut NSError = ptr::null_mut();
            let started: bool = msg_send![&*updater, startUpdater: &mut error];
            if !started {
                if let Some(error) = error.as_ref() {
                    eprintln!(
                        "Sparkle startup failed ({}) — {}",
                        error.code(),
                        error.localizedDescription()
                    );
                }
                return None;
            }
            (controller, updater)
        };
        let menu_item = NSApplication::sharedApplication(main)
            .mainMenu()
            .filter(|bar| bar.numberOfItems() > 0)
            .and_then(|bar| bar.itemAtIndex(0)?.submenu())
            .map(|menu| {
                // SAFETY: Sparkle provides this IBAction and validates its
                // availability. Drop removes the item before its target dies.
                let item = unsafe {
                    let item = menu.insertItemWithTitle_action_keyEquivalent_atIndex(
                        &NSString::from_str("Check for Updates…"),
                        Some(sel!(checkForUpdates:)),
                        &NSString::from_str(""),
                        menu.numberOfItems().min(1),
                    );
                    item.setTarget(Some(&controller));
                    item
                };
                (menu, item)
            });
        Some(Self {
            _framework: framework,
            _controller: controller,
            updater,
            menu_item,
        })
    }

    pub fn controls(&self, ui: &mut eframe::egui::Ui, busy: bool) {
        // SAFETY: retained SPUUpdater, only accessed from eframe's main thread.
        let (ready, mut automatic): (bool, bool) = unsafe {
            (
                msg_send![&*self.updater, canCheckForUpdates],
                msg_send![&*self.updater, automaticallyChecksForUpdates],
            )
        };
        if ui
            .add_enabled(
                ready && !busy,
                eframe::egui::Button::new("Check for Updates…"),
            )
            .clicked()
        {
            // SAFETY: SPUUpdater permits a manual check when ready.
            unsafe {
                let _: () = msg_send![&*self.updater, checkForUpdates];
            }
        }
        if ui
            .checkbox(&mut automatic, "Automatically check for updates")
            .changed()
        {
            // SAFETY: this is the documented BOOL setter on SPUUpdater.
            unsafe {
                let _: () = msg_send![&*self.updater, setAutomaticallyChecksForUpdates: automatic];
            }
        }
    }
}

impl Drop for Updater {
    fn drop(&mut self) {
        if let Some((menu, item)) = self.menu_item.take() {
            menu.removeItem(&item);
        }
    }
}
