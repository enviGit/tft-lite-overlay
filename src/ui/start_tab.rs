//! Comp suggestions from the first drops: components, units and scanned traits.

use eframe::egui::{
    self, Align, Align2, Color32, FontId, Layout, RichText, Sense, Stroke, StrokeKind, UiBuilder,
    vec2,
};

use super::{
    ACCENT, GOLD, MUTED, View, badge, card, cost_color, heading, mode_switch,
    theme::{EMPTY, bold},
};
use crate::{
    lang::tr,
    store::Store,
    suggest::{Opener, suggest},
};

const SHOWN: usize = 8;
const CARD_HEIGHT: f32 = 38.0;

#[derive(Default)]
pub struct Output {
    pub settings_changed: bool,
    /// A suggestion was clicked; show it on the board tab.
    pub open: bool,
}

pub fn show(
    ui: &mut egui::Ui,
    store: &mut Store,
    icons: Option<&crate::icons::Icons>,
    opener: &mut Opener,
    selected: &mut usize,
) -> Output {
    let mut output = Output::default();
    ui.horizontal(|ui| {
        output.settings_changed = mode_switch(ui, store);
        if !opener.is_empty() && ui.button(tr("Wyczyść", "Clear")).clicked() {
            *opener = Opener::default();
        }
    });
    let view = View { store, icons };

    ui.label(
        RichText::new(tr(
            "Kliknij, co wypadło z mobków. Prawy klik odejmuje.",
            "Click what the first rounds dropped. Right click removes.",
        ))
        .small()
        .color(MUTED),
    );
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing = vec2(4.0, 4.0);
        let components = store.data.items.iter().filter(|item| item.is_component());
        for item in components {
            let held = opener.components.get(&item.name).copied().unwrap_or(0);
            let response = view.icon(ui, &item.name, 34.0, held > 0);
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
                opener
                    .components
                    .insert(item.name.clone(), held.saturating_add(1));
            } else if response.secondary_clicked() {
                if held > 1 {
                    opener.components.insert(item.name.clone(), held - 1);
                } else {
                    opener.components.remove(&item.name);
                }
            }
        }
    });

    ui.add_space(4.0);
    for cost in 1..=3 {
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing = vec2(3.0, 3.0);
            for champion in store.data.champions.iter().filter(|c| c.cost == cost) {
                let held = opener.has(&champion.name);
                if view.icon(ui, &champion.name, 26.0, held).clicked() {
                    opener.toggle(&champion.name);
                }
            }
        });
    }
    if !opener.traits.is_empty() {
        let names: Vec<&str> = opener.traits.iter().map(|name| store.local(name)).collect();
        ui.label(
            RichText::new(format!("{}: {}", tr("Traity", "Traits"), names.join(", ")))
                .small()
                .color(ACCENT),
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
            .color(ACCENT),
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
        return output;
    }
    let best = suggestions[0].score;
    for suggestion in suggestions.iter().take(SHOWN) {
        let Some(comp) = store.comps.get(suggestion.comp) else {
            continue;
        };
        let row = card(ui, CARD_HEIGHT, *selected == suggestion.comp);
        let inner = row.rect.shrink2(vec2(8.0, 0.0));
        let content = UiBuilder::new()
            .max_rect(inner)
            .layout(Layout::left_to_right(Align::Center));
        // Icons lie on top of the card, so their clicks count too.
        let mut clicked = row.clicked();
        ui.scope_builder(content, |ui| {
            badge(ui, 20.0, comp.tier);
            if let Some(carry) = &comp.carry {
                clicked |= view.icon(ui, carry, 30.0, false).clicked();
            }
            ui.label(RichText::new(&comp.name).font(bold(13.5)));
            if let Some(stat) = store.comp_stat(suggestion.comp) {
                ui.label(
                    RichText::new(format!("{:.2}", stat.average))
                        .small()
                        .color(MUTED),
                )
                .on_hover_text(tr("Średnie miejsce", "Average placement"));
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
        });
        // How well it fits, relative to the best one.
        let width = inner.width() * (suggestion.score / best).clamp(0.0, 1.0);
        let start = row.rect.left_bottom() + vec2(8.0, -2.0);
        ui.painter()
            .line_segment([start, start + vec2(width, 0.0)], Stroke::new(2.0, ACCENT));
        if clicked {
            *selected = suggestion.comp;
            output.open = true;
        }
    }
    ui.label(
        RichText::new(tr(
            "Ikony: itemy do złożenia, złota ramka - kup teraz ze sklepu, niebieska - już masz.",
            "Icons: items to craft, gold frame - buy from the shop now, blue - you have it.",
        ))
        .small()
        .color(MUTED),
    );
    output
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
            let frame = if highlight {
                Some(Stroke::new(2.0, ACCENT))
            } else {
                self.store
                    .champion_cost(name)
                    .map(|cost| Stroke::new(1.5, cost_color(cost)))
            };
            if let Some(frame) = frame {
                ui.painter()
                    .rect_stroke(rect, 4.0, frame, StrokeKind::Inside);
            }
        }
        response.on_hover_ui(|ui| {
            ui.label(RichText::new(self.store.local(name)).strong());
            if let Some([a, b]) = self.store.recipe(name) {
                ui.label(format!("{} + {}", self.store.local(a), self.store.local(b)));
            }
        })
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
