use super::*;
use library::manage::{Action, Change};
use std::sync::atomic::Ordering;

struct ProgressCard {
    title: String,
    detail: String,
    verified: Option<(usize, usize)>,
    hint: &'static str,
}

fn versions(pkg: &Package, current: Option<&Installed>) -> String {
    match current {
        Some(app) if !app.version.is_empty() => format!("{} → {}", app.version, pkg.version),
        Some(_) => format!("Update to {}", pkg.version),
        None => format!("New install · {}", pkg.version),
    }
}

// Download messages identify an app by title, write messages by path. Use
// their ordinal for display only. Neither counter measures verification.
fn release_step(changes: &[Change], status: &str) -> Option<String> {
    let (position, rest) = status.split_once(" · ")?;
    let (_, step) = rest.split_once(" · ")?;
    let (index, _) = position
        .split_once(" / ")
        .or_else(|| position.split_once(" of "))?;
    let change = changes.get(index.parse::<usize>().ok()?.checked_sub(1)?)?;
    let Action::Release(pkg) = &change.action else {
        return None;
    };
    Some(if changes.len() == 1 {
        step.to_owned()
    } else {
        format!("{} · {step}", pkg.title)
    })
}

fn releases(changes: &[Change], verified: usize) -> Option<ProgressCard> {
    let first = changes.first()?;
    let Action::Release(pkg) = &first.action else {
        return None;
    };
    if !changes
        .iter()
        .all(|c| matches!(c.action, Action::Release(_)))
    {
        return None;
    }
    let total = changes.len();
    let updates = changes.iter().filter(|c| c.current.is_some()).count();
    let verb = if updates == total {
        "Updating"
    } else {
        "Installing"
    };
    let (title, detail) = if total == 1 {
        (
            format!("{verb} {}", pkg.title),
            versions(pkg, first.current.as_ref()),
        )
    } else {
        let detail = match updates {
            0 => "New installs".into(),
            n if n == total => "App updates".into(),
            n => format!("New installs · {}     Updates · {n}", total - n),
        };
        (format!("{verb} {total} apps"), detail)
    };
    Some(ProgressCard {
        title,
        detail,
        verified: Some((verified, total)),
        hint: if total == 1 {
            "The current file may finish before Orbit stops."
        } else {
            "The current file may finish. Completed changes stay in place."
        },
    })
}

impl App {
    fn package_progress(&self) -> Option<ProgressCard> {
        let applying = self.store.applying.is_some();
        let id = self
            .store
            .applying
            .as_ref()
            .or(self.store.reviewing.as_ref())?;
        let pkg = self
            .browser
            .catalog
            .as_ref()
            .and_then(|r| r.as_ref().ok())
            .and_then(|packages| packages.iter().find(|p| p.id() == id));
        let current = pkg.and_then(|p| {
            self.live()?
                .installed
                .as_ref()?
                .iter()
                .find(|app| p.matches(app))
        });
        let verb = if !applying {
            "Preparing"
        } else if current.is_some() {
            "Updating"
        } else {
            "Installing"
        };
        let name = pkg.map_or(id.as_str(), |p| p.title);
        Some(ProgressCard {
            title: format!("{verb} {name}"),
            detail: match pkg {
                Some(p) if p.components().is_empty() => versions(p, current),
                Some(p) => format!("Package · {}", p.version),
                None => "Homebrew package".into(),
            },
            verified: None,
            hint: if applying {
                "If you stop, Orbit may need time to restore files."
            } else {
                "You’ll review the files before Orbit makes changes."
            },
        })
    }

    pub(crate) fn homebrew_progress(&mut self, ui: &mut Ui) -> bool {
        let browser = &self.browser;
        if !browser.busy {
            return false;
        }
        let (card, step) = match &browser.active_job {
            Some((_, Task::Manage(changes, _, count))) => (
                releases(changes, count.load(Ordering::Acquire)),
                release_step(changes, &browser.status),
            ),
            // Package review and apply jobs are tracked by the store.
            None | Some((_, Task::Package(_))) => (self.package_progress(), None),
            _ => return false,
        };
        let Some(card) = card else { return false };
        let stopping = browser.stop.load(Ordering::Acquire);
        let finishing = card.verified.is_some_and(|(done, total)| done == total);
        Frame::new()
            .fill(SOFT)
            .stroke(Stroke::new(1_f32, LINE))
            .corner_radius(15)
            .inner_margin(16)
            .show(ui, |ui| {
                ui.set_min_width(ui.available_width());
                ui.horizontal_wrapped(|ui| {
                    ui.add(Spinner::new().size(18.).color(SKY));
                    ui.label(RichText::new(card.title).font(bold(20.)));
                });
                ui.horizontal_wrapped(|ui| {
                    note(ui, card.detail);
                    if let Some((done, total)) = card.verified {
                        ui.colored_label(OK, format!("{done} of {total} verified"));
                    }
                });
                // The worker prepares every download before writing the first app.
                // A transfer percentage only describes the current file and phase.
                if let Some((done, total)) = card.verified {
                    ui.add(
                        ProgressBar::new(done as f32 / total as f32)
                            .desired_height(7.)
                            .fill(if done == 0 { BG } else { OK }),
                    );
                }
                if finishing {
                    ui.label("Finishing up…");
                } else {
                    let status = step.as_deref().unwrap_or(&browser.status);
                    ui.add(Label::new(status).wrap())
                        .on_hover_text(&browser.status);
                    if card.verified.is_none()
                        && let Some(percent) = status
                            .split_whitespace()
                            .find_map(|token| token.strip_suffix('%')?.parse::<u8>().ok())
                    {
                        ui.add(
                            ProgressBar::new(percent as f32 / 100.)
                                .desired_height(5.)
                                .fill(SKY),
                        );
                    }
                }
                ui.separator();
                if stopping || finishing {
                    note(
                        ui,
                        if stopping {
                            "Stop requested. Keep storage connected until Orbit finishes."
                        } else {
                            "Keep storage connected until Orbit finishes."
                        },
                    );
                } else {
                    ui.horizontal_wrapped(|ui| {
                        if browser.can_stop && ui.button("Stop").clicked() {
                            browser.stop.store(true, Ordering::Release);
                        }
                        note(ui, card.hint);
                    });
                }
            });
        true
    }
}
