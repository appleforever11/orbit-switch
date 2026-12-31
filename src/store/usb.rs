//! Homebrew attaches to the receiver only while this workspace is open.
//! Never publish the ephemeral attachment as an MTP or Finder device.
use super::*;

fn active(source: Option<&Source>, token: Option<&str>) -> bool {
    match source {
        Some(Source::Orbit(attached)) => Some(attached.as_str()) == token,
        _ => true,
    }
}
impl App {
    pub(crate) fn orbit_card(&self) -> bool {
        matches!(
            self.browser
                .drives
                .get(self.browser.active)
                .map(|d| &d.source),
            Some(Source::Orbit(_))
        )
    }
    pub(crate) fn orbit_scan_busy(&self) -> bool {
        self.browser.busy
            && (self.orbit_card() || matches!(self.browser.failed_probe, Some(Source::Orbit(_))))
    }
    pub(crate) fn orbit_ready(&self, source: &Source) -> bool {
        active(Some(source), self.bench.homebrew_token().as_deref())
    }
    pub(crate) fn leave_orbit_card(&mut self) {
        if self.orbit_card() {
            self.browser.listing = None;
            self.browser.drives.clear();
            self.browser.active = 0;
            self.browser.waiting = None;
            self.browser.icons.clear();
        }
        if matches!(self.browser.failed_probe, Some(Source::Orbit(_))) {
            self.browser.failed_probe = None;
        }
    }
    pub(crate) fn sync_homebrew_usb(&mut self) {
        if self.browser.busy {
            return;
        }
        if self.panel != Some(Panel::Apps) {
            self.leave_orbit_card();
            return;
        }
        let token = self.bench.homebrew_token();
        let source = self
            .browser
            .drives
            .get(self.browser.active)
            .map(|d| &d.source);
        if !active(source, token.as_deref())
            || !active(self.browser.failed_probe.as_ref(), token.as_deref())
        {
            self.leave_orbit_card();
            self.store.reviewing = None;
            self.store.receipt = None;
            self.notice =
                "Orbit connection changed. Scan the card again before installing.".into();
        }
        if let Some(token) = token
            && self.browser.drives.is_empty()
            && self.browser.sources.is_empty()
            && self.browser.failed_probe.is_none()
            && !self.browser.mounting
            && self.browser.mount.is_none()
            && self.browser.waiting.is_none()
            && self.browser.verification.is_none()
            && !self.browser.fetching
            && !self.store.manage
            && !self.bench.transferring()
        {
            self.connect(Source::Orbit(token));
        }
    }
    pub(super) fn usb_card_button(&mut self, ui: &mut Ui) {
        if !self.orbit_card()
            && let Some(token) = self.bench.homebrew_token()
        {
            let enabled =
                !self.browser.busy && !self.bench.transferring() && self.browser.mount.is_none();
            if ui
                .add_enabled(enabled, Button::new(if self.bench.eclipse_status()["wifi_full"]==true{"Use Orbit Wi-Fi"}else{"Use Orbit USB-C"}))
                .on_disabled_hover_text(
                    "Finish other file transfers and eject any mounted card first.",
                )
                .clicked()
            {
                self.connect(Source::Orbit(token));
            }
        }
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn review_expires_on_usb_reattach() {
        let s = Source::Orbit("previous-token".into());
        assert!(!active(Some(&s), None));
        assert!(active(Some(&s), Some("previous-token")));
        assert!(!active(Some(&s), Some("other")));
        assert!(active(Some(&Source::Local("sd".into())), Some("other")));
        assert!(!format!("{s:?}").contains("previous-token"));
    }
    #[test]
    fn ephemeral_usb_credential_never_enters_saved_profiles() {
        let d = Drive {
            source: Source::Orbit("session-private".into()),
            id: 0,
            title: "microSD".into(),
            capacity: 0,
            free: 0,
            writable: true,
        };
        let mut saved = Saved::default();
        saved.remember(&d, &[]);
        assert!(
            !serde_json::to_string(&saved)
                .unwrap()
                .contains("session-private")
        );
        assert_eq!(saved.profiles[0].generation, Some(Generation::Two));
        assert_ne!(
            profile_key(&d),
            profile_key(&Drive {
                source: Source::Local("microSD".into()),
                ..d
            })
        );
    }
}
