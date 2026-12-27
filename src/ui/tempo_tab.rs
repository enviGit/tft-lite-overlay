//! Levelling table, roll timings and reset conditions for the chosen comp.

use eframe::egui::{self, Grid, RichText};

use super::{ACCENT, MUTED, comp_header, comp_notes};
use crate::{lang::tr, store::Store};

/// Returns true when settings changed and should be saved.
pub fn show(ui: &mut egui::Ui, store: &mut Store, selected: &mut usize) -> bool {
    let changed = comp_header(ui, store, selected);
    let Some(comp) = store.comps.get(*selected) else {
        return changed;
    };
    if !comp.style.is_empty() {
        ui.label(RichText::new(&comp.style).strong());
    }
    comp_notes(ui, comp);
    let Some(plan) = comp
        .tempo
        .as_ref()
        .and_then(|id| store.data.tempo.iter().find(|plan| plan.id == *id))
    else {
        ui.label(
            RichText::new(tr(
                "Brak tabeli leveli dla tego stylu.",
                "No levelling table for this style.",
            ))
            .color(MUTED),
        );
        return changed;
    };

    ui.separator();
    ui.heading(plan.name.get());
    for line in &plan.lines {
        ui.label(RichText::new(line.name.get()).color(ACCENT));
        Grid::new(line.name.get())
            .spacing([12.0, 2.0])
            .show(ui, |ui| {
                ui.label(RichText::new(tr("Runda", "Round")).small().color(MUTED));
                for step in &line.steps {
                    ui.label(RichText::new(&step.round).small());
                }
                ui.end_row();
                ui.label(RichText::new(tr("Poziom", "Level")).small().color(MUTED));
                for step in &line.steps {
                    ui.label(RichText::new(step.level.to_string()).strong());
                }
                ui.end_row();
            });
        ui.add_space(4.0);
    }
    for (title, entries) in [
        (tr("Kiedy rollować", "When to roll"), &plan.roll),
        (tr("Zmiana planu", "Change of plan"), &plan.reset),
    ] {
        ui.separator();
        ui.label(RichText::new(title).color(ACCENT));
        for entry in entries {
            ui.label(format!("- {}", entry.get()));
        }
    }
    ui.label(RichText::new(&plan.source).small().color(MUTED));
    changed
}
