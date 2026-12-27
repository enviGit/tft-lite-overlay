//! Augment ratings, search, and the result of an F9 scan.

use eframe::egui::{
    self, Align, Align2, FontId, Label, Layout, RichText, ScrollArea, Sense, TextEdit, pos2, vec2,
};

use super::{ACCENT, MUTED, mode_label, mode_switch, tier_color, tier_text};
use crate::{
    icons::Icons,
    lang::{is_english, tr},
    model::{Mode, RatingSource, Tier},
    store::{Store, normalize},
};

const ROW: f32 = 28.0;

#[derive(Default)]
pub struct State {
    query: String,
    tier: Option<Tier>,
    pub scanned: Option<[Option<usize>; 3]>,
    /// The scan is still being refreshed.
    pub live: bool,
}

/// Returns true when settings changed and should be saved.
pub fn show(
    ui: &mut egui::Ui,
    store: &mut Store,
    icons: Option<&Icons>,
    state: &mut State,
) -> bool {
    let mut changed = false;
    ui.horizontal(|ui| {
        changed |= mode_switch(ui, store);
        if store.settings.mode == Mode::DoubleUp {
            let text = tr(
                "tier listy pro są pod Ranked",
                "pro tier lists are made for Ranked",
            );
            ui.label(RichText::new(text).small().color(MUTED));
        }
    });
    ui.horizontal(|ui| {
        for (source, name) in [
            (RatingSource::Average, tr("Średnia", "Average")),
            (RatingSource::TftAcademy, "TFTAcademy"),
            (RatingSource::MetaTft, "MetaTFT"),
            (RatingSource::Own, tr("Moje", "Mine")),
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
            ui.set_min_width(ui.available_width());
            ui.horizontal(|ui| {
                ui.label(
                    RichText::new(if state.live {
                        tr("Odczyt F9 na żywo", "F9 scan, live")
                    } else {
                        tr("Odczyt F9", "F9 scan")
                    })
                    .color(ACCENT),
                );
                if ui.small_button(tr("wyczyść", "clear")).clicked() {
                    state.scanned = None;
                }
            });
            for found in scanned {
                match found {
                    Some(index) => changed |= row(ui, store, icons, index),
                    None => {
                        ui.label(
                            RichText::new(tr(
                                "?  nie rozpoznano albo zasłonięte tym oknem",
                                "?  not recognised or covered by this window",
                            ))
                            .color(MUTED),
                        );
                    }
                }
            }
        });
    }

    ui.add(
        TextEdit::singleline(&mut state.query)
            .hint_text(tr("Szukaj (EN / PL)", "Search (EN / PL)"))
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
        RichText::new(tr(
            "Po prawej: TFTAcademy / MetaTFT. Prawy klik ustawia własną ocenę (*).",
            "Right side: TFTAcademy / MetaTFT. Right click sets your own rating (*).",
        ))
        .small()
        .color(MUTED),
    );

    ScrollArea::vertical()
        .auto_shrink(false)
        .show_rows(ui, ROW, rows.len(), |ui, range| {
            for (_, index) in &rows[range] {
                changed |= row(ui, store, icons, *index);
            }
        });
    changed
}

fn row(ui: &mut egui::Ui, store: &mut Store, icons: Option<&Icons>, index: usize) -> bool {
    let mode = store.settings.mode;
    let rating = store.rating(index);
    let sites = store
        .site_scores(index)
        .map(|score| score.map(Tier::from_score));
    let Some(augment) = store.data.augments.get(index) else {
        return false;
    };
    // The other language is shown on hover.
    let (name, other) = match &augment.name_pl {
        Some(polish) if !is_english() => (polish.clone(), Some(augment.name.clone())),
        polish => (augment.name.clone(), polish.clone()),
    };
    let id = &augment.id;
    let right = ui.max_rect().right().min(ui.clip_rect().right()) - 16.0;

    let response = ui
        .horizontal(|ui| {
            ui.set_min_height(ROW);
            ui.label(tier_text(rating.map(|r| r.tier)));
            let (rect, _) = ui.allocate_exact_size(vec2(ROW - 2.0, ROW - 2.0), Sense::hover());
            if let Some(icons) = icons {
                icons.paint(ui.painter(), id, rect);
            }
            let own = if rating.is_some_and(|r| r.own) {
                " *"
            } else {
                ""
            };
            let name_width = (right - ui.cursor().left() - 28.0).max(40.0);
            ui.allocate_ui_with_layout(
                vec2(name_width, ROW),
                Layout::left_to_right(Align::Center),
                |ui| {
                    ui.add(
                        Label::new(format!("{name}{own}"))
                            .truncate()
                            .sense(Sense::click()),
                    )
                },
            )
            .inner
        })
        .inner;
    // Fixed columns, clear of the scroll bar.
    for (column, tier) in sites.into_iter().enumerate() {
        ui.painter().text(
            pos2(right - 16.0 * (1 - column) as f32, response.rect.center().y),
            Align2::CENTER_CENTER,
            tier.map_or("-", Tier::label),
            FontId::monospace(13.0),
            tier.map_or(MUTED, tier_color),
        );
    }
    let response = match other {
        Some(other) => response.on_hover_text(other),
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
        if ui
            .button(tr("Usuń własną ocenę", "Remove own rating"))
            .clicked()
        {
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
