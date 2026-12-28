//! Augment ratings, search, and the result of a screen scan.

use std::time::Instant;

use eframe::egui::{
    self, Align, Align2, FontId, Label, Layout, Painter, Rect, RichText, ScrollArea, TextEdit,
    UiBuilder, pos2, vec2,
};

use super::{
    ACCENT, GOLD, MUTED, View, card, mode_label,
    theme::{glow, grade_badge},
    tier_text,
};
use crate::{
    icons::Icons,
    lang::{is_english, tr},
    model::{Augment, Mode, RatingSource, Tier},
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
    /// When a top augment showed up in each slot.
    glow: [Option<Instant>; 3],
}

impl State {
    /// Takes over a scan and marks top augments that were not there before.
    pub fn update(&mut self, store: &Store, cards: [Option<usize>; 3]) {
        let before = self.scanned.replace(cards).unwrap_or_default();
        for (slot, card) in cards.into_iter().enumerate() {
            let top = card
                .and_then(|index| store.rating(index))
                .is_some_and(|rating| rating.tier == Tier::S);
            if !top || !store.settings.effects {
                self.glow[slot] = None;
            } else if before[slot] != card {
                self.glow[slot] = Some(Instant::now());
            }
        }
    }

    pub fn glow(&self, slot: usize) -> Option<Instant> {
        self.glow[slot]
    }
}

/// Name in the interface language, then in the other one.
pub fn names(augment: &Augment) -> (&str, Option<&str>) {
    match &augment.name_pl {
        Some(polish) if !is_english() => (polish, Some(&augment.name)),
        polish => (&augment.name, polish.as_deref()),
    }
}

/// Marks an augment that suits the chosen comp, or wins the choice, with a
/// short note and the carry at the right edge. Returns where the mark starts.
pub fn paint_mark(
    painter: &Painter,
    view: &View,
    rect: Rect,
    comp: Option<usize>,
    augment: usize,
    best: bool,
) -> f32 {
    let fit = comp.map_or(0.0, |comp| view.store.augment_fit(comp, augment));
    let mut right = rect.right() - 6.0;
    if fit > 0.0
        && let Some(carry) = comp.and_then(|comp| view.store.comps.get(comp)?.carry.as_ref())
    {
        let size = vec2(22.0, 22.0);
        let icon = Rect::from_center_size(pos2(right - 11.0, rect.center().y), size);
        view.paint(painter, carry, icon);
        right = icon.left() - 6.0;
    }
    let note = if best {
        tr("najlepszy wybór", "best pick")
    } else if fit >= 1.0 {
        tr("polecany tu", "great here")
    } else if fit > 0.0 {
        tr("pasuje", "fits")
    } else {
        return right;
    };
    let color = if best { GOLD } else { ACCENT };
    let at = pos2(right, rect.center().y);
    let font = FontId::proportional(12.0);
    painter
        .text(at, Align2::RIGHT_CENTER, note, font, color)
        .left()
        - 6.0
}

/// `comp` is the comp the player chose, if any. Returns true when settings
/// changed and should be saved.
pub fn show(
    ui: &mut egui::Ui,
    store: &mut Store,
    icons: Option<&Icons>,
    state: &mut State,
    comp: Option<usize>,
) -> bool {
    let mut changed = false;
    if store.settings.mode == Mode::DoubleUp {
        let text = tr(
            "Tier listy pro są pod Ranked.",
            "Pro tier lists are made for Ranked.",
        );
        ui.label(RichText::new(text).small().color(MUTED));
    }
    ui.horizontal(|ui| {
        // All five tiers have to fit next to the sources.
        ui.spacing_mut().item_spacing.x = 2.0;
        for (source, name) in [
            (RatingSource::Average, tr("Ogólna", "Overall")),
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
                if let Some(comp) = comp.and_then(|comp| store.comps.get(comp)) {
                    let text = format!("{} {}", tr("pod kompozycję", "for"), comp.name);
                    ui.label(RichText::new(text).small().color(MUTED));
                }
            });
            let best = store.best_augment(scanned, comp);
            for (slot, found) in scanned.into_iter().enumerate() {
                match found {
                    Some(index) => {
                        let (rect, rated) = row(ui, store, icons, index, comp, best == Some(slot));
                        changed |= rated;
                        glow(ui, rect, state.glow(slot));
                    }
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
        .map(|(rating, index)| {
            let fit = comp.map_or(0.0, |comp| store.augment_fit(comp, index));
            (rating.map_or(0.0, |r| r.score) + fit, index)
        })
        .collect();
    // Best first; the sort is stable and the data is already sorted by name.
    rows.sort_by(|a, b| b.0.total_cmp(&a.0));

    let mut help = tr(
        "Najedź: oceny źródeł. Prawy klik: własna (*).",
        "Hover: rating of each source. Right click: your own (*).",
    )
    .to_owned();
    if let Some(age) = store.patch() {
        help += &format!(" {age}.");
    }
    ui.label(RichText::new(help).small().color(MUTED));

    ScrollArea::vertical()
        .auto_shrink(false)
        .show_rows(ui, ROW, rows.len(), |ui, range| {
            for (_, index) in &rows[range] {
                changed |= row(ui, store, icons, *index, comp, false).1;
            }
        });
    changed
}

/// Where the row is, and whether the user changed its rating.
fn row(
    ui: &mut egui::Ui,
    store: &mut Store,
    icons: Option<&Icons>,
    index: usize,
    comp: Option<usize>,
    best: bool,
) -> (Rect, bool) {
    let mode = store.settings.mode;
    let rating = store.rating(index);
    let sites = store
        .site_scores(index)
        .map(|score| score.map(Tier::from_score));
    let Some(augment) = store.data.augments.get(index) else {
        return (Rect::NOTHING, false);
    };
    // The other language and the sources are shown on hover.
    let (name, other) = names(augment);
    let [academy, metatft] = sites.map(|tier| tier.map_or("-", Tier::label));
    let mut hint = format!("TFTAcademy: {academy}, MetaTFT: {metatft}");
    if let Some(other) = other {
        hint = format!("{other}\n{hint}");
    }
    let name = name.to_owned();
    let id = &augment.id;
    let own = if rating.is_some_and(|r| r.own) {
        " *"
    } else {
        ""
    };

    let response = card(ui, ROW, best);
    let rect = response.rect;
    let middle = rect.center().y;
    let painter = ui.painter();
    grade_badge(
        painter,
        pos2(rect.left() + 17.0, middle),
        24.0,
        rating.map(|r| (r.tier, r.grade())),
    );
    if let Some(icons) = icons {
        let center = pos2(rect.left() + 48.0, middle);
        icons.paint(
            painter,
            id,
            Rect::from_center_size(center, vec2(26.0, 26.0)),
        );
    }
    let view = View { store, icons };
    let mark = paint_mark(painter, &view, rect, comp, index, best);
    let name_rect = Rect::from_min_max(
        pos2(rect.left() + 68.0, rect.top()),
        pos2(mark, rect.bottom()),
    );
    let content = UiBuilder::new()
        .max_rect(name_rect)
        .layout(Layout::left_to_right(Align::Center));
    ui.scope_builder(content, |ui| {
        ui.add(Label::new(format!("{name}{own}")).truncate());
    });
    let response = response.on_hover_text(hint);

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
        return (rect, true);
    }
    (rect, false)
}
