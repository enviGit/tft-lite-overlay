//! What the player holds: items, champions and the encounter. Scans fill it in;
//! this is the place to correct them.

use eframe::egui::{
    self, Align, Align2, Button, Color32, FontId, Layout, RichText, Sense, Stroke, StrokeKind, vec2,
};

use super::{
    ACCENT, GOLD, MUTED, View, cost_color,
    theme::{self, EMPTY, bold},
};
use crate::{
    hints::Hint,
    lang::tr,
    model::{Encounter, Favour, Item, ItemKind},
    store::Store,
    suggest::{Opener, Reason, Why},
};

/// Returns true when the player is done here.
pub fn show(
    ui: &mut egui::Ui,
    store: &Store,
    icons: Option<&crate::icons::Icons>,
    opener: &mut Opener,
    hints: &mut Vec<Hint>,
) -> bool {
    let mut done = false;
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
            let text = RichText::new(tr("Gotowe", "Done")).color(GOLD);
            done = ui.button(text).clicked();
            // Always there, so the first click does not move the icons.
            let clear = Button::new(tr("Wyczyść", "Clear"));
            if ui.add_enabled(!opener.is_empty(), clear).clicked() {
                *opener = Opener::default();
                hints.clear();
            }
            encounter_picker(ui, store, opener);
        });
    });
    // Components are always there to click, anything else once it is held.
    item_row(ui, &view, opener, 34.0, |item, held| {
        item.is_component() || (held && item.kind().is_some())
    });
    special_items(ui, &view, opener);
    champions(ui, &view, opener);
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
    done
}

/// Everything that is not a component, folded away until asked for.
pub fn special_items(ui: &mut egui::Ui, view: &View, opener: &mut Opener) {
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
            item_row(ui, view, opener, 26.0, |item, _| item.kind() == Some(kind));
            ui.add_space(2.0);
        }
    });
}

/// Champions of the first three costs to click.
pub fn champions(ui: &mut egui::Ui, view: &View, opener: &mut Opener) {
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
            for champion in view.store.data.champions.iter().filter(|c| c.cost == cost) {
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
}

/// All encounters side by side. Returns true once one was picked.
pub fn encounters(ui: &mut egui::Ui, store: &Store, opener: &mut Opener) -> bool {
    let before = opener.encounter.clone();
    let mut clicked = false;
    let all = &store.data.encounters;
    let useful = tr(
        "Zmieniają wybór kompozycji",
        "They change which comp is best",
    );
    let neutral = tr("Bez wpływu na wybór kompozycji", "No effect on the comp");
    for (title, matters) in [(useful, true), (neutral, false)] {
        ui.label(RichText::new(title).small().color(MUTED));
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing = vec2(4.0, 4.0);
            for encounter in all.iter().filter(|e| e.favours.is_some() == matters) {
                let chosen = before.as_ref() == Some(&encounter.id);
                let color = if chosen { GOLD } else { theme::TEXT };
                let name = RichText::new(&encounter.name).font(FontId::proportional(12.0));
                let button = ui.button(name.color(color));
                if button.on_hover_text(&encounter.about).clicked() {
                    // A second click takes it back.
                    opener.encounter = (!chosen).then(|| encounter.id.clone());
                    clicked = true;
                }
            }
        });
    }
    clicked
}

/// Icons of the chosen items: left click adds one, right click takes one away.
pub fn item_row(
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
pub fn check_mark(painter: &egui::Painter, rect: egui::Rect) {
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
pub fn explain(store: &Store, reason: &Reason) -> String {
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
