use super::*;
use library::{
    package::{Job, Plan},
    units,
};
use rfd::FileDialog;

pub(super) fn utilities(ui: &mut Ui) -> Option<Job> {
    let mut task = None;
    ui.horizontal_wrapped(|ui|{
        if ui.button("Migrate from card…").on_hover_text("Choose the old card or a local copy. The currently selected volume is the destination.").clicked()
            && let Some(path)=FileDialog::new().set_title("Select source card or SD backup").pick_folder(){ task=Some(Job::Migration(path)); }
        if ui.button("Restore settings…").clicked()
            && let Some(path)=FileDialog::new().set_title("Choose a configuration backup with SHA256.json").pick_folder(){ task=Some(Job::Settings(path)); }
    });
    task
}
pub(super) fn review(ui: &mut Ui, plan: &mut Plan) -> bool {
    if let Some(d) = plan.destination() {
        note(ui, format!("Destination · {}", d));
    }
    let selected = plan.rows.iter().filter(|r| r.selected).count();
    let bytes = plan
        .rows
        .iter()
        .filter(|r| r.selected)
        .map(|r| r.size)
        .sum::<u64>();
    ui.strong(format!(
        "{selected} of {} files · {}",
        plan.rows.len(),
        units(bytes)
    ));
    ui.checkbox(&mut plan.keep, "Keep recovery copies on this computer");
    note(
        ui,
        "New files are selected by default. Review conflicts before replacing existing data. Locked files stay untouched.",
    );
    ui.horizontal_wrapped(|ui| {
        if ui.button("New files only").clicked() {
            for r in &mut plan.rows {
                r.selected = !r.locked && r.old.is_none() && r.new.is_some();
            }
        }
        if ui.button("Select eligible files").clicked() {
            for r in &mut plan.rows {
                r.selected = !r.locked;
            }
        }
        if ui.button("Clear selection").clicked() {
            for r in &mut plan.rows {
                r.selected = false;
            }
        }
    });
    if !plan.skipped.is_empty() {
        ui.collapsing(
            format!("Excluded or external files ({})", plan.skipped.len()),
            |ui| {
                ScrollArea::vertical()
                    .id_salt("excluded")
                    .max_height(85.)
                    .show(ui, |ui| {
                        for path in &plan.skipped {
                            ui.label(path);
                        }
                    });
            },
        );
    }
    ScrollArea::vertical()
        .id_salt("package")
        .max_height(210.)
        .show_rows(ui, 24., plan.rows.len(), |ui, range| {
            for i in range {
                let row = &mut plan.rows[i];
                let action = if row.old == row.new {
                    "Unchanged"
                } else if row.locked {
                    "Preserve"
                } else if row.new.is_none() {
                    "Remove"
                } else if row.old.is_some() {
                    "Replace"
                } else {
                    "Add"
                };
                let text = format!("{action} · {} · {}", row.path, units(row.size));
                ui.push_id(i, |ui| {
                    ui.add_enabled(
                        !row.locked,
                        Checkbox::new(
                            &mut row.selected,
                            RichText::new(panels::brief(&text, 74)).monospace(),
                        ),
                    )
                    .on_hover_text(&text);
                });
            }
        });
    plan.rows.iter().any(|r| r.selected && !r.locked)
}
