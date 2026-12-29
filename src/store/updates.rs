// Installed apps, the catalog, and bulk updates use the same eligibility rules.
// For a ZIP, Manage stages only the pinned NRO, never its adjacent resources.
use super::*;
use library::manage::{Action, Change};

pub(crate) fn matching<'a>(packages: &'a [Package], app: &Installed) -> Option<&'a Package> {
    if let Some(p) = packages
        .iter()
        .find(|p| p.executable_sha256.is_some() && p.executable_sha256 == app.checksum)
    {
        return Some(p);
    }
    let mut matches = packages.iter().filter(|p| p.matches(app));
    let p = matches.next()?;
    matches.next().is_none().then_some(p)
}

// Include renamed but byte-identical apps and occupied destinations when
// checking for duplicate installations. Batch and row actions must agree.
pub(super) fn copies<'a>(
    p: &'a Package,
    apps: &'a [Installed],
) -> impl Iterator<Item = &'a Installed> {
    let destination = p.destination();
    apps.iter().filter(move |a| {
        p.matches(a)
            || (p.executable_sha256.is_some() && p.executable_sha256 == a.checksum)
            || (!destination.is_empty() && destination.eq_ignore_ascii_case(&a.path))
    })
}
pub(crate) fn eligible<'a>(
    packages: &'a [Package],
    apps: &[Installed],
    app: &Installed,
) -> Option<&'a Package> {
    let pkg = matching(packages, app)?;
    let path = app.path.strip_prefix("/switch/")?;
    let stable = |v: &str| {
        semver::Version::parse(v.trim_start_matches('v'))
            .is_ok_and(|v| v.pre.is_empty() && v.build.is_empty())
    };
    let verified = app
        .checksum
        .as_ref()
        .is_some_and(|s| s.len() == 64 && s.bytes().all(|b| b.is_ascii_hexdigit()));
    let executable = if pkg.archive() {
        pkg.member().ends_with(".nro")
    } else {
        pkg.executable_sha256.is_some()
    };
    (verified
        && executable
        && pkg.components().is_empty()
        && pkg.enabled()
        && pkg.downloadable()
        && pkg.matches(app)
        && pkg.identity(&app.title)
        && (pkg.curated || pkg.destination().eq_ignore_ascii_case(&app.path))
        && path.split('/').count() <= 2
        && path.split('/').all(library::allowed_name)
        && path.to_lowercase().ends_with(".nro")
        && pkg.executable_sha256 != app.checksum
        && stable(&app.version)
        && stable(&pkg.version)
        && pkg.newer(app)
        && copies(pkg, apps).take(2).count() == 1)
        .then_some(pkg)
}

pub(crate) fn plan(
    packages: &[Package],
    apps: &[Installed],
    path: Option<&str>,
    keep: bool,
) -> Option<Task> {
    let changes: Vec<_> = apps
        .iter()
        .filter(|a| path.is_none_or(|s| s == a.path))
        .filter_map(|a| {
            eligible(packages, apps, a).map(|p| Change {
                current: Some(a.clone()),
                action: Action::Release(p.clone()),
            })
        })
        .collect();
    if changes.is_empty() || path.is_some() && changes.len() != 1 {
        return None;
    }
    Some(Task::Manage(changes, keep, Default::default()))
}

impl App {
    pub(crate) fn quick_ready(&self) -> bool {
        self.can_install()
            && !self.browser.fetching
            && !self.browser.needs_check
            && !self.browser.mounting
            && self.browser.verification.is_none()
            && self.browser.waiting.is_none()
    }
    pub(crate) fn quick_update(&mut self, path: Option<&str>) {
        if !self.quick_ready() {
            return;
        }
        let Some(list) = self.live() else { return };
        let Some(apps) = list.installed.as_ref() else {
            return;
        };
        let Some(Ok(packages)) = &self.browser.catalog else {
            return;
        };
        if let Some(task) = plan(packages, apps, path, true) {
            self.store.reviewing = None;
            self.run(task);
        }
    }
    pub(crate) fn update_bar(&mut self, ui: &mut Ui) {
        if self.browser.waiting.is_some()
            || self.browser.verification.is_some()
            || self.browser.busy
        {
            return;
        }
        let managing = self.store.manage;
        if managing && (self.store.cached.is_some() || !matches!(self.browser.section, 0 | 2)) {
            return;
        }
        if !managing
            && (self.store.detail.is_some()
                || !matches!(self.store.page, Page::Library | Page::Updates))
        {
            return;
        }
        if managing && self.live().is_none() {
            return;
        }
        let count = self.update_count();
        let live = self.live().is_some();
        let mut all = false;
        let mut refresh = false;
        let ready = self.quick_ready();
        ui.horizontal_wrapped(|ui| {
            if self.browser.fetching || (live && self.browser.needs_check) {
                ui.spinner();
                note(ui, "Checking for updates…");
                return;
            }
            if count > 1 && ready {
                all = primary(ui, &format!("Update all ({count})"));
            }
            if count > 0 && ready {
                note(ui, "Previous versions are backed up automatically.");
            } else if !live && !self.installed().is_empty() {
                note(ui, "Saved scan · Connect your Switch 2 to update apps.");
            } else if live {
                ui.strong(format!("{} installed", self.installed().len()));
            }
            if self.store.status == "Offline catalog" {
                note(ui, "Offline · Using saved releases");
            }
            let hint = if live {
                "Refresh releases and rescan the card"
            } else {
                "Refresh releases"
            };
            refresh = image_button(ui, "refresh-cw", hint);
        });
        ui.separator();
        if all {
            self.quick_update(None)
        } else if refresh {
            self.refresh_store();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn one_click_selection() {
        let catalog = homebrew::bundled();
        let mut apps: Vec<_> = ["Akira", "Brewstore", "OunceMTP", "Sphaira"]
            .into_iter()
            .map(|title| Installed {
                checksum: Some("0".repeat(64)),
                title: title.into(),
                path: format!("/switch/{}.nro", title.to_lowercase()),
                version: "0.0.1".into(),
                size: 123,
                icon: None,
            })
            .collect();
        let Some(Task::Manage(one, true, _)) = plan(&catalog, &apps, Some(&apps[0].path), true)
        else {
            panic!()
        };
        assert_eq!(one.len(), 1);
        assert_eq!(one[0].target(), apps[0].path);
        let Some(Task::Manage(all, false, _)) = plan(&catalog, &apps, None, false) else {
            panic!()
        };
        assert_eq!(all.len(), 4);
        apps[3].version = "custom".into();
        apps.push(apps[0].clone());
        apps[1].version = "custom".into();
        apps[2].checksum = None;
        assert!(plan(&catalog, &apps, None, true).is_none());
        apps.truncate(1);
        apps[0].checksum = matching(&catalog, &apps[0])
            .unwrap()
            .executable_sha256
            .clone();
        assert!(plan(&catalog, &apps, None, true).is_none());
    }
}
