//! Augment ratings, search, and the result of a screen scan.

use eframe::egui::{
    self, Align, Align2, FontId, Label, Layout, Rect, RichText, ScrollArea, TextEdit, UiBuilder,
    pos2, vec2,
};

use super::{
    ACCENT, MUTED, card, mode_label, mode_switch, theme::paint_badge, tier_color, tier_text,
};
use crate::{
    icons::Icons,
    lang::{is_english, tr},
    model::{Mode, RatingSource, Tier},
    store::{Store, normalize},
};

const ROW: f32 = 32.0;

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
        // All five tiers have to fit next to the sources.
        ui.spacing_mut().item_spacing.x = 2.0;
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
                        tr("Odczyt na żywo", "Live scan")
                    } else {
                        tr("Odczyt z ekranu", "Screen scan")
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
    let own = if rating.is_some_and(|r| r.own) {
        " *"
    } else {
        ""
    };

    let response = card(ui, ROW, false);
    let rect = response.rect;
    let middle = rect.center().y;
    let painter = ui.painter();
    paint_badge(
        painter,
        pos2(rect.left() + 16.0, middle),
        20.0,
        rating.map(|r| r.tier),
    );
    if let Some(icons) = icons {
        let center = pos2(rect.left() + 46.0, middle);
        icons.paint(
            painter,
            id,
            Rect::from_center_size(center, vec2(26.0, 26.0)),
        );
    }
    for (column, tier) in sites.into_iter().enumerate() {
        painter.text(
            pos2(rect.right() - 14.0 - 18.0 * (1 - column) as f32, middle),
            Align2::CENTER_CENTER,
            tier.map_or("-", Tier::label),
            FontId::proportional(13.0),
            tier.map_or(MUTED, tier_color),
        );
    }
    let name_rect = Rect::from_min_max(
        pos2(rect.left() + 66.0, rect.top()),
        pos2(rect.right() - 46.0, rect.bottom()),
    );
    let content = UiBuilder::new()
        .max_rect(name_rect)
        .layout(Layout::left_to_right(Align::Center));
    ui.scope_builder(content, |ui| {
        ui.add(Label::new(format!("{name}{own}")).truncate());
    });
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
