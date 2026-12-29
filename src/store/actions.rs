//! One release decision for Discover, Installed, Updates, Downloads and app details.
//! A saved scan may describe an offer. Only a fresh writable scan can start it.
use super::*;

#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) enum Offer {
    Install,
    Update(String),
    Current,
    Manual(&'static str),
}
impl Offer {
    pub(super) fn upgrade(&self) -> bool {
        matches!(self, Self::Update(_))
    }
    pub(super) fn label(&self, ready: bool) -> Option<&'static str> {
        match self {
            Self::Install if ready => Some("Install…"),
            Self::Update(_) if ready => Some("Update"),
            _ => None,
        }
    }
}

pub(super) fn decide(packages: &[Package], apps: &[Installed], p: &Package) -> Offer {
    // A view may retain its pre-download copy of a package. Use the
    // verified executable digest from this exact release after a rescan.
    let p = if p.archive() && p.executable_sha256.is_none() {
        packages
            .iter()
            .find(|candidate| {
                candidate.id() == p.id()
                    && candidate.asset.sha256 == p.asset.sha256
                    && candidate.member() == p.member()
                    && candidate.executable_sha256.is_some()
            })
            .unwrap_or(p)
    } else {
        p
    };
    let mut found = updates::copies(p, apps);
    let Some(app) = found.next() else {
        return if p.available() && p.downloadable() {
            Offer::Install
        } else {
            Offer::Manual("Follow the publisher’s installation instructions.")
        };
    };
    if found.next().is_some() {
        return Offer::Manual("Multiple installed copies match. Check their paths in Advanced.");
    }
    if p.status(app) == "Up to date" {
        return Offer::Current;
    }
    if !p.matches(app) || updates::matching(packages, app).is_none_or(|m| m.id() != p.id()) {
        return Offer::Manual("Orbit couldn’t match this file to a single release.");
    }
    if updates::eligible(packages, apps, app).is_some_and(|m| m.id() == p.id()) {
        return Offer::Update(app.path.clone());
    }
    if !p.available() || !p.downloadable() {
        return Offer::Manual("Follow the publisher’s installation instructions.");
    }
    if app.checksum.is_none() {
        return Offer::Manual("Scan the card to verify the installed file.");
    }
    if !p.identity(&app.title) {
        return Offer::Manual("The installed app name differs from the release.");
    }
    let stable = |v: &str| {
        semver::Version::parse(v.trim_start_matches('v'))
            .is_ok_and(|v| v.pre.is_empty() && v.build.is_empty())
    };
    if !stable(&app.version) || !stable(&p.version) {
        return Offer::Manual("Check the custom or prerelease version in Advanced.");
    }
    if !p.newer(app) {
        return Offer::Manual("No newer version found. The installed build may differ.");
    }
    if !p.components().is_empty() {
        return Offer::Manual(
            "This package contains shared components. Open the package tools to choose files.",
        );
    }
    Offer::Manual("Check the installed files in Advanced.")
}
impl App {
    pub(super) fn offer(&self, p: &Package) -> Offer {
        let packages = self
            .browser
            .catalog
            .as_ref()
            .and_then(|v| v.as_deref().ok())
            .unwrap_or_default();
        decide(packages, self.installed(), p)
    }
    pub(super) fn run_offer(&mut self, p: &Package) {
        if !self.quick_ready() {
            return;
        }
        match self.offer(p) {
            Offer::Update(path) => self.quick_update(Some(&path)),
            Offer::Install => self.review_store(p),
            _ => {}
        }
    }
    pub(super) fn release_button(&mut self, ui: &mut Ui, p: &Package, offer: &Offer) {
        if let Some(label) = offer.label(self.quick_ready()) {
            let clicked = if offer.upgrade() {
                ui.add(
                    Button::new(RichText::new(label).font(bold(14.)).color(BG))
                        .fill(INK)
                        .corner_radius(9)
                        .min_size(vec2(88., 32.)),
                )
                .on_hover_text("Back up the installed app, replace its NRO and verify the update.")
                .clicked()
            } else {
                primary(ui, label)
            };
            if clicked {
                self.run_offer(p);
            }
        } else if matches!(offer, Offer::Current) {
            note(
                ui,
                if self.live().is_some() {
                    "Up to date"
                } else {
                    "Matches saved scan"
                },
            );
        }
    }
    pub(crate) fn update_count(&self) -> usize {
        let original = self
            .live()
            .map(|l| l.drive.source.generation().unwrap_or(self.prefs.model))
            .or_else(|| {
                self.store
                    .data
                    .profiles
                    .get(self.store.data.selected)
                    .and_then(|p| p.generation)
            });
        if original == Some(Generation::Switch) {
            return 0;
        }
        let packages = self
            .browser
            .catalog
            .as_ref()
            .and_then(|r| r.as_deref().ok())
            .unwrap_or_default();
        let apps = self.installed();
        apps.iter()
            .filter(|app| updates::eligible(packages, apps, app).is_some())
            .count()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn app(p: &Package) -> Installed {
        Installed {
            checksum: Some("0".repeat(64)),
            path: p.destination(),
            version: "0.0.1".into(),
            title: p.title.into(),
            size: 1024,
            icon: None,
        }
    }
    #[test]
    fn archive_detail_uses_verified_catalog_digest_but_never_another_release() {
        let stale = homebrew::bundled()
            .into_iter()
            .find(|p| p.id() == "sphaira")
            .unwrap();
        let mut installed = app(&stale);
        installed.version = stale.version.clone();
        let mut fresh = stale.clone();
        fresh.executable_sha256 = installed.checksum.clone();
        assert_eq!(
            decide(
                std::slice::from_ref(&fresh),
                std::slice::from_ref(&installed),
                &stale
            ),
            Offer::Current
        );
        fresh.asset.sha256 = "e".repeat(64);
        assert_ne!(decide(&[fresh], &[installed], &stale), Offer::Current);
    }
    #[test]
    fn single_click_archive_only_for_unique_stable_installed_apps() {
        let catalog = homebrew::bundled();
        let p = catalog.iter().find(|p| p.title == "Sphaira").unwrap();
        let mut a = app(p);
        assert!(p.archive() && p.executable_sha256.is_none());
        assert_eq!(
            decide(&catalog, &[a.clone()], p),
            Offer::Update(a.path.clone())
        );
        let Some(Task::Manage(changes, true, _)) =
            updates::plan(&catalog, std::slice::from_ref(&a), None, true)
        else {
            panic!("archive should use the executable updater")
        };
        assert_eq!(changes.len(), 1);
        assert_eq!(changes[0].target(), a.path);
        for v in [
            "custom",
            "999.0.0",
            "0.0.1+local",
            "0.0.1-beta.1",
            &p.version,
        ] {
            a.version = v.into();
            assert!(matches!(
                decide(&catalog, &[a.clone()], p),
                Offer::Manual(_)
            ));
        }
        a.version = "0.0.1".into();
        a.checksum = None;
        assert!(matches!(
            decide(&catalog, &[a.clone()], p),
            Offer::Manual(_)
        ));
        a.checksum = Some("1".repeat(64));
        a.title = "Other App".into();
        assert!(matches!(decide(&catalog, &[a], p), Offer::Manual(_)));
    }
    #[test]
    fn duplicate_copy_and_changed_name_cannot_trigger_replacements() {
        let catalog = homebrew::bundled();
        let p = catalog.iter().find(|p| p.title == "Akira").unwrap();
        let a = app(p);
        let mut b = app(p);
        b.path = "/switch/renamed.nro".into();
        b.checksum = p.executable_sha256.clone();
        assert_eq!(decide(&catalog, &[b.clone()], p), Offer::Current);
        let both = [a, b];
        assert!(matches!(decide(&catalog, &both, p), Offer::Manual(_)));
        assert!(updates::plan(&catalog, &both, None, true).is_none());
    }
    #[test]
    fn saved_scan_never_offers_card_writes() {
        for offer in [
            Offer::Install,
            Offer::Update("a.nro".into()),
            Offer::Current,
            Offer::Manual("unknown"),
        ] {
            assert!(offer.label(false).is_none());
        }
    }
}
