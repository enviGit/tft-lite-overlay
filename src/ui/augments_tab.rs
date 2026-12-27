//! Augment ratings, search, and the result of an F9 scan.

use eframe::egui::{self, Align, Label, Layout, RichText, ScrollArea, Sense, TextEdit};

use super::{ACCENT, MUTED, mode_label, tier_text};
use crate::{
    model::{Mode, RatingSource, Tier},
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
        for mode in [Mode::Tockers, Mode::Ranked, Mode::DoubleUp] {
            changed |= ui
                .selectable_value(&mut store.settings.mode, mode, mode_label(mode))
                .changed();
        }
    });
    ui.horizontal(|ui| {
        for (source, name) in [
            (RatingSource::Average, "Średnia"),
            (RatingSource::TftAcademy, "TFTAcademy"),
            (RatingSource::MetaTft, "MetaTFT"),
            (RatingSource::Own, "Moje"),
        ] {
            changed |= ui
                .selectable_value(&mut store.settings.rating_source, source, name)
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

    let query = normalize(&state.query);
    let mut rows: Vec<(f32, usize)> = store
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
        .map(|(index, _)| (store.rating(index), index))
        .filter(|(rating, _)| state.tier.is_none() || rating.map(|r| r.tier) == state.tier)
        .map(|(rating, index)| (rating.map_or(0.0, |r| r.score), index))
        .collect();
    // Best first; the sort is stable and the data is already sorted by name.
    rows.sort_by(|a, b| b.0.total_cmp(&a.0));

    ui.label(
        RichText::new("Po prawej: TFTAcademy / MetaTFT. Prawy klik ustawia własną ocenę (*).")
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
    let rating = store.rating(index);
    let sites = store
        .site_scores(index)
        .map(|score| score.map(Tier::from_score));
    let Some(augment) = store.data.augments.get(index) else {
        return false;
    };
    let name = augment.name.clone();
    let local = augment.name_pl.clone();
    let height = ui.spacing().interact_size.y;

    let response = ui
        .horizontal(|ui| {
            ui.set_min_height(height);
            ui.label(tier_text(rating.map(|r| r.tier)));
            let own = if rating.is_some_and(|r| r.own) {
                " *"
            } else {
                ""
            };
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                ui.add_space(8.0);
                for tier in sites.into_iter().rev() {
                    ui.label(tier_text(tier));
                }
                ui.with_layout(Layout::left_to_right(Align::Center), |ui| {
                    ui.add(
                        Label::new(format!("{name}{own}"))
                            .truncate()
                            .sense(Sense::click()),
                    )
                })
                .inner
            })
            .inner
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
        store.set_own_rating(index, tier);
        return true;
    }
    false
}
