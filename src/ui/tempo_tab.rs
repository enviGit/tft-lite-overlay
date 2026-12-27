//! Levelling table, roll timings and reset conditions for the chosen comp.

use eframe::egui::{self, Grid, RichText};

use super::{ACCENT, MUTED, comp_picker};
use crate::store::Store;

pub fn show(ui: &mut egui::Ui, store: &Store, selected: &mut usize) {
    comp_picker(ui, store, selected);
    let Some(plan) = store
        .data
        .comps
        .get(*selected)
        .and_then(|comp| store.data.tempo.iter().find(|plan| plan.id == comp.tempo))
    else {
        ui.label("Brak planu tempa.");
        return;
    };

    ui.heading(&plan.name);
    for line in &plan.lines {
        ui.label(RichText::new(&line.name).color(ACCENT));
        Grid::new(&line.name).spacing([12.0, 2.0]).show(ui, |ui| {
            ui.label(RichText::new("Runda").small().color(MUTED));
            for step in &line.steps {
                ui.label(RichText::new(&step.round).small());
            }
            ui.end_row();
            ui.label(RichText::new("Poziom").small().color(MUTED));
            for step in &line.steps {
                ui.label(RichText::new(step.level.to_string()).strong());
            }
            ui.end_row();
        });
        ui.add_space(4.0);
    }
    for (title, entries) in [
        ("Kiedy rollować", &plan.roll),
        ("Zmiana planu", &plan.reset),
    ] {
        ui.separator();
        ui.label(RichText::new(title).color(ACCENT));
        for entry in entries {
            ui.label(format!("- {entry}"));
        }
    }
    ui.label(
        RichText::new(format!("Źródło: {}", plan.source))
            .small()
            .color(MUTED),
    );
}
