//! Comp suggestions from the first drops: items, units and scanned traits.

use eframe::egui::{
    self, Align, Align2, Button, Color32, FontId, Layout, RichText, Sense, Stroke, StrokeKind,
    UiBuilder, vec2,
};

use super::{
    ACCENT, GOLD, MUTED, View, badge, card, cost_color, heading,
    theme::{self, EMPTY, TEXT, bold, paint_star, paint_trend},
};
use crate::{
    hints::Hint,
    lang::tr,
    model::{Encounter, Favour, Item, ItemKind},
    store::Store,
    suggest::{Opener, Reason, Why, suggest},
};

const SHOWN: usize = 8;
const CARD_HEIGHT: f32 = 38.0;
/// Lines that explain a suggestion, and the height of one.
const REASONS: usize = 3;
const REASON_HEIGHT: f32 = 22.0;

/// Returns true when a suggestion was clicked and the board should open.
pub fn show(
    ui: &mut egui::Ui,
    store: &Store,
    icons: Option<&crate::icons::Icons>,
    opener: &mut Opener,
    hints: &mut Vec<Hint>,
    selected: &mut usize,
    grown: f32,
) -> bool {
    let mut open = false;
    let view = View { store, icons };
    ui.horizontal(|ui| {
        // As tall as the picker, so that all of it is centred on one line.
        ui.set_min_height(24.0);
        ui.label(
            RichText::new(tr(
                "Kliknij, co wypadło. Prawy klik odejmuje.",
                "Click what dropped. Right click removes.",
            ))
            .small()
            .color(MUTED),
        );
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            ui.add_space(10.0); // clear of the scroll bar, like the cards
            // Always there, so the first click does not move the icons.
            let clear = Button::new(tr("Wyczyść", "Clear"));
            if ui.add_enabled(!opener.is_empty(), clear).clicked() {
                *opener = Opener::default();
                hints.clear();
            }
            encounter_picker(ui, store, opener);
        });
    });
    super::hints::card(ui, &view, hints);
    // Components are always there to click, anything else once it is held.
    item_row(ui, &view, opener, 34.0, |item, held| {
        item.is_component() || (held && item.kind().is_some())
    });
    egui::CollapsingHeader::new(tr(
        "Gotowe itemy, artefakty, radianty, emblematy, duplikatory",
        "Finished items, artifacts, radiants, emblems, duplicators",
    ))
    .id_salt("special items")
    .show(ui, |ui| {
        for kind in [
            ItemKind::Finished,
            ItemKind::Duplicator,
            ItemKind::Artifact,
            ItemKind::Radiant,
            ItemKind::Emblem,
        ] {
            item_row(ui, &view, opener, 26.0, |item, _| item.kind() == Some(kind));
            ui.add_space(2.0);
        }
    });

    let any = !opener.units.is_empty() || !opener.board.is_empty();
    for cost in 1..=3 {
        ui.add_space(5.0);
        ui.label(
            RichText::new(format!("{} {cost}", tr("Koszt", "Cost")))
                .font(bold(11.5))
                .color(cost_color(cost)),
        );
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing = vec2(3.0, 3.0);
            for champion in store.data.champions.iter().filter(|c| c.cost == cost) {
                let held = opener.has(&champion.name);
                let response = view.pick(ui, &champion.name, 28.0, held, any);
                if held {
                    check_mark(ui.painter(), response.rect);
                }
                if response.clicked() {
                    opener.toggle(&champion.name);
                }
            }
        });
    }
    ui.add_space(4.0);
    if !opener.traits.is_empty() {
        let mut names: Vec<&str> = opener.traits.iter().map(|name| store.local(name)).collect();
        // Shown, so that a wrong board is no mystery.
        names.extend(std::iter::repeat_n("?", opener.unread));
        ui.label(
            RichText::new(format!("{}: {}", tr("Traity", "Traits"), names.join(", ")))
                .small()
                .color(MUTED),
        );
    }
    if !opener.board.is_empty() {
        let names: Vec<&str> = opener.board.iter().map(|name| store.local(name)).collect();
        ui.label(
            RichText::new(format!(
                "{}: {}",
                tr("Na planszy (z traitów)", "On the board (from traits)"),
                names.join(", ")
            ))
            .small()
            .color(MUTED),
        );
    }
    heading(ui, tr("Pasujące kompozycje", "Matching comps"));

    let suggestions = suggest(store, opener);
    if suggestions.is_empty() {
        let text = if opener.is_empty() {
            tr(
                "Tu pojawią się pasujące kompozycje.",
                "Matching comps will show up here.",
            )
        } else {
            tr("Nic nie pasuje.", "Nothing matches.")
        };
        ui.label(RichText::new(text).color(MUTED));
        return open;
    }
    let best = suggestions[0].score;
    for (place, suggestion) in suggestions.iter().take(SHOWN).enumerate() {
        // The cards light up one after another.
        ui.set_opacity((grown * 2.5 - place as f32 * 0.2).clamp(0.0, 1.0));
        let Some(comp) = store.comps.get(suggestion.comp) else {
            continue;
        };
        let current = store.lead(*selected) == store.lead(suggestion.comp);
        let reasons = &suggestion.reasons[..suggestion.reasons.len().min(REASONS)];
        let extra = reasons.len() as f32 * REASON_HEIGHT;
        let row = card(ui, CARD_HEIGHT + extra, current);
        let inner = row.rect.shrink2(vec2(8.0, 0.0));
        let mut line = inner;
        line.set_height(CARD_HEIGHT);
        let content = UiBuilder::new()
            .max_rect(line)
            .layout(Layout::left_to_right(Align::Center));
        // Icons lie on top of the card, so their clicks count too.
        let mut clicked = row.clicked();
        // A child does not move the cursor, the card already did.
        {
            let ui = &mut ui.new_child(content);
            badge(ui, 20.0, comp.tier);
            if let Some(carry) = &comp.carry {
                clicked |= view.icon(ui, carry, 30.0, false).clicked();
            }
            ui.label(RichText::new(store.comp_name(suggestion.comp)).font(bold(13.5)));
            if store.is_favourite(suggestion.comp) {
                let (rect, _) = ui.allocate_exact_size(vec2(12.0, 12.0), Sense::hover());
                paint_star(ui.painter(), rect.center(), 6.0, GOLD);
            }
            if let Some(stat) = store.comp_stat(suggestion.comp) {
                ui.label(
                    RichText::new(format!("{:.2}", stat.average))
                        .small()
                        .color(MUTED),
                )
                .on_hover_text(tr("Średnie miejsce", "Average placement"));
            }
            if let Some((better, text)) = store.comp_trend(suggestion.comp) {
                let (rect, response) = ui.allocate_exact_size(vec2(10.0, 12.0), Sense::hover());
                paint_trend(ui.painter(), rect.center(), better);
                response.on_hover_text(text);
            }
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                ui.spacing_mut().item_spacing.x = 3.0;
                for item in suggestion.craft.iter().take(3) {
                    clicked |= view.icon(ui, item, 24.0, false).clicked();
                }
                for unit in suggestion.buy.iter().take(3) {
                    let icon = view.icon(ui, unit, 24.0, false);
                    let frame = Stroke::new(2.0, GOLD);
                    ui.painter()
                        .rect_stroke(icon.rect, 4.0, frame, StrokeKind::Inside);
                    clicked |= icon.clicked();
                }
                for unit in suggestion.units.iter().take(3) {
                    clicked |= view.icon(ui, unit, 24.0, true).clicked();
                }
            });
        }
        for (index, reason) in reasons.iter().enumerate() {
            let top = line.bottom() - 4.0 + index as f32 * REASON_HEIGHT;
            let icon = egui::Rect::from_min_size(
                egui::pos2(inner.left(), top),
                vec2(REASON_HEIGHT - 2.0, REASON_HEIGHT - 2.0),
            );
            if matches!(reason.why, Why::Encounter { .. }) {
                ui.painter().circle_filled(icon.center(), 5.0, GOLD);
            } else {
                view.paint(ui.painter(), &reason.item, icon);
            }
            ui.painter().with_clip_rect(inner).text(
                icon.right_center() + vec2(6.0, 0.0),
                Align2::LEFT_CENTER,
                explain(store, reason),
                FontId::proportional(12.0),
                TEXT,
            );
        }
        // How well it fits, relative to the best one.
        let width = inner.width() * (suggestion.score / best).clamp(0.0, 1.0) * grown;
        let start = row.rect.left_bottom() + vec2(8.0, -2.0);
        ui.painter()
            .line_segment([start, start + vec2(width, 0.0)], Stroke::new(2.0, ACCENT));
        if clicked {
            *selected = suggestion.comp;
            open = true;
        }
    }
    ui.set_opacity(1.0);
    ui.label(
        RichText::new(tr(
            "Ikony: itemy do złożenia, złota ramka - kup teraz ze sklepu, niebieska - już masz.",
            "Icons: items to craft, gold frame - buy from the shop now, blue - you have it.",
        ))
        .small()
        .color(MUTED),
    );
    open
}

/// Icons of the chosen items: left click adds one, right click takes one away.
fn item_row(
    ui: &mut egui::Ui,
    view: &View,
    opener: &mut Opener,
    size: f32,
    shown: impl Fn(&Item, bool) -> bool,
) {
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing = vec2(4.0, 4.0);
        let any = !opener.items.is_empty();
        let (components, others): (Vec<&Item>, Vec<&Item>) = view
            .store
            .data
            .items
            .iter()
            .partition(|item| item.is_component());
        for item in components.into_iter().chain(others) {
            let held = opener.items.get(&item.name).copied().unwrap_or(0);
            if !shown(item, held > 0) {
                continue;
            }
            let response = view.pick(ui, &item.name, size, held > 0, any);
            if held > 0 {
                let center = response.rect.right_bottom() - vec2(8.0, 8.0);
                ui.painter().circle_filled(center, 7.5, ACCENT);
                ui.painter().text(
                    center,
                    Align2::CENTER_CENTER,
                    held.to_string(),
                    FontId::proportional(12.0),
                    Color32::BLACK,
                );
            }
            if response.clicked() {
                opener.set_item(&item.name, held.saturating_add(1));
            } else if response.secondary_clicked() {
                opener.set_item(&item.name, held.saturating_sub(1));
            }
        }
    });
}

/// A tick in the corner of a chosen champion.
fn check_mark(painter: &egui::Painter, rect: egui::Rect) {
    let center = rect.right_bottom() - vec2(6.0, 6.0);
    painter.circle_filled(center, 6.0, ACCENT);
    let stroke = Stroke::new(1.8, Color32::BLACK);
    let corner = center + vec2(-0.8, 2.5);
    painter.line_segment([center + vec2(-3.2, 0.2), corner], stroke);
    painter.line_segment([corner, center + vec2(3.2, -2.4)], stroke);
}

/// The encounter cannot be read from the screen, so the player picks it.
fn encounter_picker(ui: &mut egui::Ui, store: &Store, opener: &mut Opener) {
    let current = opener.encounter.as_ref().and_then(|id| store.encounter(id));
    let none = tr("Encounter: brak", "Encounter: none");
    let picker = egui::ComboBox::from_id_salt("encounter")
        .width(160.0)
        .height(420.0)
        .selected_text(current.map_or(none, |encounter| encounter.name.as_str()))
        .show_ui(ui, |ui| {
            ui.selectable_value(&mut opener.encounter, None, none);
            let (useful, neutral): (Vec<&Encounter>, Vec<&Encounter>) = store
                .data
                .encounters
                .iter()
                .partition(|encounter| encounter.favours.is_some());
            let mut choice = |ui: &mut egui::Ui, encounter: &Encounter| {
                let id = Some(encounter.id.clone());
                let name = RichText::new(&encounter.name);
                ui.selectable_value(&mut opener.encounter, id, name)
                    .on_hover_text(&encounter.about);
            };
            for encounter in useful {
                choice(ui, encounter);
            }
            ui.separator();
            let title = tr("Bez wpływu na wybór kompozycji", "No effect on the comp");
            ui.label(RichText::new(title).small().color(MUTED));
            for encounter in neutral {
                choice(ui, encounter);
            }
        });
    if let Some(encounter) = current {
        picker.response.on_hover_text(&encounter.about);
    }
}

fn explain_encounter(favour: Option<Favour>, augments: usize) -> String {
    let Some(favour) = favour else {
        return tr("poradnik poleca ten encounter", "the guide recommends it").into();
    };
    let text = match favour {
        Favour::GoldAugments => tr(
            "złotych augmentów w poradniku",
            "gold augments in the guide",
        ),
        Favour::PrismaticAugments => tr(
            "pryzmatycznych augmentów w poradniku",
            "prismatic augments in the guide",
        ),
        Favour::Reroll1 | Favour::Reroll2 | Favour::Reroll3 | Favour::Reroll => {
            return tr("ułatwia ten reroll", "helps this reroll").into();
        }
        Favour::Levels => {
            return tr(
                "łatwiej dojść do drogich postaci",
                "makes expensive champions easier",
            )
            .into();
        }
        Favour::Emblems => {
            return tr("kompozycja używa emblematów", "the comp uses emblems").into();
        }
        Favour::Items => {
            return tr("wielu nosicieli itemów", "many champions with items").into();
        }
    };
    format!("{augments} {text}")
}

/// Says in one line why a held item fits the comp.
fn explain(store: &Store, reason: &Reason) -> String {
    let item = store.local(&reason.item);
    match &reason.why {
        Why::Guide { unit } => format!(
            "{item} - {} {}",
            tr("polecany na:", "recommended on"),
            store.local(unit)
        ),
        Why::Stats { unit, average } => format!(
            "{item} - {} {} ({} {average:.2})",
            tr("dobry na:", "good on"),
            store.local(unit),
            tr("śr. miejsce", "avg. place")
        ),
        Why::Trait { name } => format!(
            "{item} - {} {}",
            tr("kompozycja gra", "the comp plays"),
            store.local(name)
        ),
        Why::Encounter { favour, augments } => {
            format!("{item} - {}", explain_encounter(*favour, *augments))
        }
        Why::Copy { unit } => format!(
            "{item} - {} {}",
            tr("najlepiej skopiować:", "best used on"),
            store.local(unit)
        ),
        Why::Reroll { unit } => format!(
            "{item} - {} {}",
            tr("kopia pod 3*:", "a copy towards 3*:"),
            store.local(unit)
        ),
    }
}

impl View<'_> {
    /// Icon of a champion or item, with its name (and recipe) on hover.
    pub fn icon(
        &self,
        ui: &mut egui::Ui,
        name: &str,
        size: f32,
        highlight: bool,
    ) -> egui::Response {
        let (rect, response) = ui.allocate_exact_size(vec2(size, size), Sense::click());
        if ui.is_rect_visible(rect) {
            self.paint(ui.painter(), name, rect);
            // Champions get a frame in their cost colour, like in the shop.
            if highlight {
                let frame = Stroke::new(2.0, ACCENT);
                ui.painter()
                    .rect_stroke(rect, 4.0, frame, StrokeKind::Inside);
            } else if let Some(cost) = self.store.champion_cost(name) {
                theme::cost_frame(ui.painter(), rect, 1.5, cost);
            }
        }
        response.on_hover_ui(|ui| {
            ui.label(RichText::new(self.store.local(name)).strong());
            if let Some([a, b]) = self.store.recipe(name) {
                ui.label(format!("{} + {}", self.store.local(a), self.store.local(b)));
            }
        })
    }

    /// An icon to choose from. Chosen ones get a white frame, which no cost
    /// colour comes close to, and the rest is dimmed once `any` is chosen.
    pub fn pick(
        &self,
        ui: &mut egui::Ui,
        name: &str,
        size: f32,
        held: bool,
        any: bool,
    ) -> egui::Response {
        let response = self.icon(ui, name, size, false);
        let rect = response.rect;
        if held {
            let frame = Stroke::new(2.5, Color32::WHITE);
            ui.painter()
                .rect_stroke(rect, 4.0, frame, StrokeKind::Inside);
        } else if any && !response.hovered() {
            ui.painter()
                .rect_filled(rect, 4.0, Color32::from_black_alpha(130));
        }
        response
    }

    /// Falls back to a short name until the icons are downloaded.
    pub fn paint(&self, painter: &egui::Painter, name: &str, rect: egui::Rect) {
        let painted = self
            .icons
            .zip(self.store.id_of(name))
            .is_some_and(|(icons, id)| icons.paint(painter, id, rect));
        if !painted {
            painter.rect_filled(rect, 4.0, EMPTY);
            let short: String = self.store.local(name).chars().take(3).collect();
            painter.text(
                rect.center(),
                Align2::CENTER_CENTER,
                short,
                FontId::proportional((rect.height() * 0.4).max(7.0)),
                Color32::WHITE,
            );
        }
    }
}
