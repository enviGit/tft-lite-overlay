//! Augment ratings, search, and the result of an F9 scan.

use eframe::egui::{self, Label, RichText, ScrollArea, Sense, TextEdit};

use super::{ACCENT, MUTED, mode_label, tier_text};
use crate::{
    model::{Mode, Tier},
    store::{Store, normalize},
};

#[derive(Default)]
pub struct State {
    query: String,
    tier: Option<Tier>,
    pub scanned: Option<[Option<usize>; 3]>,
}

/// Returns true when settings changed and should be saved.
pub fn show(ui: &mut egui::Ui, store: &mut Store, state: &mut State) -> bool {
    let mut changed = false;
    ui.horizontal(|ui| {
        for mode in [Mode::Ranked, Mode::DoubleUp] {
            changed |= ui
                .selectable_value(&mut store.settings.mode, mode, mode_label(mode))
                .changed();
        }
        ui.separator();
        for tier in Tier::ALL {
            let selected = state.tier == Some(tier);
            if ui
                .selectable_label(selected, tier_text(Some(tier)))
                .clicked()
            {
                state.tier = (!selected).then_some(tier);
            }
        }
    });

    if let Some(scanned) = state.scanned {
        ui.group(|ui| {
            ui.horizontal(|ui| {
                ui.label(RichText::new("Odczyt F9 (kolejność z ekranu)").color(ACCENT));
                if ui.small_button("wyczyść").clicked() {
                    state.scanned = None;
                }
            });
            for found in scanned {
                match found {
                    Some(index) => changed |= row(ui, store, index),
                    None => {
                        ui.label(RichText::new("?  nie rozpoznano").color(MUTED));
                    }
                }
            }
        });
    }

    ui.add(
        TextEdit::singleline(&mut state.query)
            .hint_text("Szukaj (EN / PL)")
            .desired_width(f32::INFINITY),
    );

    let mode = store.settings.mode;
    let query = normalize(&state.query);
    let mut rows: Vec<(Option<Tier>, usize)> = store
        .data
        .augments
        .iter()
        .enumerate()
        .filter(|(_, augment)| {
            query.is_empty()
                || normalize(&augment.name).contains(&query)
                || augment
                    .name_pl
                    .as_ref()
                    .is_some_and(|name| normalize(name).contains(&query))
        })
        .map(|(index, _)| (store.rating(index, mode).map(|(tier, _)| tier), index))
        .filter(|(tier, _)| state.tier.is_none() || *tier == state.tier)
        .collect();
    // Rated first, best tier on top; the data is already sorted by name.
    rows.sort_by_key(|(tier, _)| (tier.is_none(), *tier));

    let rated = (0..store.data.augments.len())
        .filter(|index| store.rating(*index, mode).is_some())
        .count();
    ui.label(
        RichText::new(format!(
            "{}: ocenione {rated} z {}. Prawy klik ustawia własną ocenę (*).",
            mode_label(mode),
            store.data.augments.len()
        ))
        .small()
        .color(MUTED),
    );

    let height = ui.spacing().interact_size.y;
    ScrollArea::vertical()
        .auto_shrink(false)
        .show_rows(ui, height, rows.len(), |ui, range| {
            for (_, index) in &rows[range] {
                changed |= row(ui, store, *index);
            }
        });
    changed
}

fn row(ui: &mut egui::Ui, store: &mut Store, index: usize) -> bool {
    let mode = store.settings.mode;
    let rating = store.rating(index, mode);
    let Some(augment) = store.data.augments.get(index) else {
        return false;
    };
    let name = augment.name.clone();
    let local = augment.name_pl.clone();
    let height = ui.spacing().interact_size.y;

    let response = ui
        .horizontal(|ui| {
            ui.set_min_height(height);
            ui.label(tier_text(rating.map(|(tier, _)| tier)));
            let own = if rating.is_some_and(|(_, own)| own) {
                " *"
            } else {
                ""
            };
            ui.add(
                Label::new(format!("{name}{own}"))
                    .truncate()
                    .sense(Sense::click()),
            )
        })
        .inner;
    let response = match local {
        Some(local) => response.on_hover_text(local),
        None => response,
    };

    let mut choice = None;
    response.context_menu(|ui| {
        ui.label(format!("{} - {name}", mode_label(mode)));
        for tier in Tier::ALL {
            if ui.button(tier_text(Some(tier))).clicked() {
                choice = Some(Some(tier));
                ui.close();
            }
        }
        if ui.button("Usuń własną ocenę").clicked() {
            choice = Some(None);
            ui.close();
        }
    });
    if let Some(tier) = choice {
        store.set_rating(index, mode, tier);
        return true;
    }
    false
}
