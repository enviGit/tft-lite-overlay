//! Levelling table, roll timings and reset conditions for the chosen comp.

use eframe::egui::{self, Grid, RichText};

use super::{ACCENT, MUTED, comp_picker};
use crate::store::Store;

pub fn show(ui: &mut egui::Ui, store: &Store, selected: &mut usize) {
    comp_picker(ui, store, selected);
    let Some(comp) = store.comps.get(*selected) else {
        return;
    };
    if !comp.style.is_empty() {
        ui.label(RichText::new(&comp.style).strong());
    }
    if !comp.notes.is_empty() {
        for note in &comp.notes {
            ui.label(format!("- {note}"));
        }
        ui.separator();
    }
    let Some(plan) = comp
        .tempo
        .as_ref()
        .and_then(|id| store.data.tempo.iter().find(|plan| plan.id == *id))
    else {
        ui.label(RichText::new("Brak ogólnej tabeli leveli dla tego stylu.").color(MUTED));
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
