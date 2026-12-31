//! Roll calculator, levelling table, roll timings and reset conditions for the
//! chosen comp.

use eframe::egui::{self, Grid, RichText};

use super::{
    ACCENT, Header, MUTED, View, comp_header, comp_notes, odds_panel, paragraphs, section,
};
use crate::{lang::tr, odds::Calculator, suggest::Opener};

pub fn show(
    ui: &mut egui::Ui,
    view: &View,
    selected: &mut usize,
    opener: &Opener,
    calculator: &mut Calculator,
) -> Header {
    let store = view.store;
    let header = comp_header(ui, store, selected);
    let Some(comp) = store.comps.get(*selected) else {
        return header;
    };
    odds_panel::show(ui, view, comp, opener, calculator);
    ui.add_space(6.0);
    let Some(plan) = comp
        .tempo
        .as_ref()
        .and_then(|id| store.data.tempo.iter().find(|plan| plan.id == *id))
    else {
        // The table would carry the name of the style.
        if !comp.style.is_empty() {
            ui.label(RichText::new(&comp.style).strong());
        }
        ui.label(
            RichText::new(tr(
                "Brak tabeli leveli dla tego stylu.",
                "No levelling table for this style.",
            ))
            .color(MUTED),
        );
        comp_notes(ui, comp, true);
        return header;
    };

    section(ui, plan.name.get(), |ui| {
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
    });
    comp_notes(ui, comp, true);
    for (title, entries) in [
        (tr("Kiedy rollować", "When to roll"), &plan.roll),
        (tr("Zmiana planu", "Change of plan"), &plan.reset),
    ] {
        section(ui, title, |ui| {
            paragraphs(ui, entries.iter().map(|entry| entry.get()));
        });
    }
    ui.label(RichText::new(&plan.source).small().color(MUTED));
    header
}
