//! Comp suggestions from the first drops: components, units and F10 traits.

use std::collections::BTreeSet;

use eframe::egui::{self, Align2, Color32, FontId, RichText, Sense, Stroke, StrokeKind, vec2};

use super::{ACCENT, MUTED, View, comp_title, mode_switch, tier_text};
use crate::{
    lang::tr,
    store::Store,
    suggest::{Opener, suggest},
};

const SHOWN: usize = 8;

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
        let components = store
            .data
            .items
            .iter()
            .filter(|item| item.id.starts_with("DA_Component_"));
        for item in components {
            let held = opener.components.get(&item.name).copied().unwrap_or(0);
            let response = view.icon(ui, &item.name, 34.0, held > 0);
            if held > 0 {
                let corner = response.rect.right_bottom() - vec2(2.0, 1.0);
                ui.painter().text(
                    corner,
                    Align2::RIGHT_BOTTOM,
                    held.to_string(),
                    FontId::proportional(15.0),
                    Color32::WHITE,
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
                let held = opener.units.contains(&champion.name);
                if view.icon(ui, &champion.name, 26.0, held).clicked() {
                    toggle(&mut opener.units, &champion.name);
                }
            }
        });
    }
    if !opener.traits.is_empty() {
        let names: Vec<&str> = opener.traits.iter().map(|name| store.local(name)).collect();
        ui.label(
            RichText::new(format!("F10: {}", names.join(", ")))
                .small()
                .color(ACCENT),
        );
    }
    ui.separator();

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
        let row = ui
            .horizontal(|ui| {
                ui.set_min_height(30.0);
                ui.label(tier_text(comp.tier));
                if let Some(carry) = &comp.carry {
                    view.icon(ui, carry, 28.0, false);
                }
                let name = ui.selectable_label(
                    *selected == suggestion.comp,
                    RichText::new(comp_title(store, suggestion.comp)).strong(),
                );
                for item in &suggestion.craft {
                    view.icon(ui, item, 22.0, false);
                }
                for unit in &suggestion.units {
                    view.icon(ui, unit, 22.0, true);
                }
                name
            })
            .inner;
        // How well it fits, relative to the best one.
        let line = row.rect.translate(vec2(0.0, 1.0));
        let width = line.width() * (suggestion.score / best).clamp(0.0, 1.0);
        ui.painter().line_segment(
            [line.left_bottom(), line.left_bottom() + vec2(width, 0.0)],
            Stroke::new(2.0, ACCENT),
        );
        if row.clicked() {
            *selected = suggestion.comp;
            output.open = true;
        }
    }
    ui.label(
        RichText::new(tr(
            "Ikony obok nazwy: itemy, które złożysz od razu, i pasujące jednostki.",
            "Icons by the name: items you can craft now and matching units.",
        ))
        .small()
        .color(MUTED),
    );
    output
}

fn toggle(set: &mut BTreeSet<String>, name: &str) {
    if !set.remove(name) {
        set.insert(name.to_owned());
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
            if highlight {
                ui.painter()
                    .rect_stroke(rect, 3.0, Stroke::new(2.0, ACCENT), StrokeKind::Inside);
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
            painter.rect_filled(rect, 3.0, Color32::from_rgb(52, 58, 76));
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
