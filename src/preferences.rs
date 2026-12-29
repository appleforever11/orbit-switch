//! AppKit lives on the event-loop thread. Menu actions enqueue an individual
//! edit and wake egui even when the gallery is idle or behind Settings.
use super::*;
use block2::{Block, RcBlock};
use std::ffi::c_void;

#[derive(Clone, Copy, PartialEq)]
#[repr(C)]
struct Values {
    lighting: i32,
    artwork: i32,
    cover: i32,
    mount: i32,
    daily: i32,
    notifications: i32,
    updates: i32,
    switch2: i32,
    loading: i32,
}

unsafe extern "C" {
    fn orbit_settings_create(change: &Block<dyn Fn(i32, i32)>) -> *mut c_void;
    fn orbit_settings_sync(owner: *mut c_void, prefs: Values);
    fn orbit_settings_release(owner: *mut c_void);
}

pub struct Window {
    owner: *mut c_void,
    last: Option<Values>,
}
impl Window {
    pub fn new(tx: &Sender<Message>, ctx: &Context) -> Self {
        // Headless egui tests have no winit event loop or AppKit menu.
        if cfg!(test) {
            return Self {
                owner: std::ptr::null_mut(),
                last: None,
            };
        }
        let (tx, ctx) = (tx.clone(), ctx.clone());
        let changed = RcBlock::new(move |key, value| {
            let _ = tx.send(Message::Preference(key, value));
            ctx.request_repaint();
        });
        // SAFETY: the controller copies the block and retains no App reference.
        // winit creates the application menu before the first window.
        let owner = unsafe { orbit_settings_create(&changed) };
        if owner.is_null() {
            eprintln!("The Orbit application menu was unavailable.");
        }
        Self { owner, last: None }
    }

    pub fn sync(&mut self, prefs: &Settings, loading: bool, updater: Option<&updater::Updater>) {
        if self.owner.is_null() {
            return;
        }
        let values = Values {
            lighting: prefs.lighting.into(),
            artwork: prefs.display.into(),
            cover: prefs.lid.into(),
            mount: prefs.auto_mount.into(),
            daily: prefs.daily.into(),
            notifications: prefs.notifications.into(),
            updates: updater.map_or(-1, |u| u.automatic().into()),
            switch2: (prefs.model == Generation::Two).into(),
            loading: loading.into(),
        };
        if self.last != Some(values) {
            // SAFETY: same UI thread as construction. The C layout matches OrbitPreferences.
            unsafe { orbit_settings_sync(self.owner, values) };
            self.last = Some(values);
        }
    }
}
impl Drop for Window {
    fn drop(&mut self) {
        // SAFETY: balance the retained controller exactly once, on the UI thread.
        if !self.owner.is_null() {
            unsafe { orbit_settings_release(self.owner) }
        }
    }
}

impl Settings {
    fn apply_control(&mut self, key: i32, value: i32) -> bool {
        match key {
            0 if (0..=3).contains(&value) => self.lighting = value as u8,
            1 => self.display = value != 0,
            2 if self.model == Generation::Two => self.lid = value != 0,
            3 => self.auto_mount = value != 0,
            4 => self.daily = value != 0,
            5 => self.notifications = value != 0,
            _ => return false,
        }
        true
    }
}
impl App {
    pub(super) fn preference_changed(&mut self, key: i32, value: i32) {
        if self.prefs.apply_control(key, value) {
            if self.shot.is_none()
                && let Err(e) = self.prefs.save()
            {
                self.notice = format!("Couldn’t save settings. {e}");
            }
            return;
        }
        match key {
            6 => {
                if let Some(updater) = self.updater.as_ref() {
                    updater.set_automatic(value != 0);
                }
            }
            7 if !self.browser.loading => self.import_photo(false),
            8 if !self.browser.loading => {
                self.studio.wallpaper(None);
                self.notice.clear();
            }
            _ => (),
        }
    }
}

#[test]
fn controls_preserve_model_and_existing_preferences() {
    let mut prefs: Settings =
        serde_json::from_str(r#"{"model":"Switch","lighting":2,"display":false}"#).unwrap();
    assert!(prefs.auto_mount);
    assert!(!prefs.apply_control(2, 1));
    assert!(!prefs.apply_control(0, 9));
    assert!(prefs.apply_control(3, 0));
    assert!(prefs.apply_control(4, 1));
    assert!(prefs.apply_control(5, 1));
    let saved: Settings = serde_json::from_slice(&serde_json::to_vec(&prefs).unwrap()).unwrap();
    assert!(saved.daily && saved.notifications);
    assert!(!saved.auto_mount && !saved.display && !saved.lid);
    assert_eq!(saved.lighting, 2);
    assert_eq!(saved.model, Generation::Switch);
}
