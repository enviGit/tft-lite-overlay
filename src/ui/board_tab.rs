//! 4x7 hex board with items, alternatives and optional F10 matches.

use eframe::egui::{
    self, Align2, Color32, FontId, Pos2, RichText, Sense, Shape, Stroke, pos2, vec2,
};

use super::{ACCENT, MUTED, comp_picker};
use crate::{
    hotkey::StateScan,
    model::{BOARD_COLS, BOARD_ROWS, BoardUnit, Comp, Tier},
    store::Store,
};

const EMPTY: Color32 = Color32::from_rgb(52, 58, 76);

pub fn show(ui: &mut egui::Ui, store: &Store, selected: &mut usize, scan: Option<&StateScan>) {
    comp_picker(ui, store, selected);
    let Some(comp) = store.comps.get(*selected) else {
        ui.label("Brak kompozycji w danych.");
        return;
    };

    let on_board: Vec<&str> = scan
        .map(|scan| {
            scan.traits
                .iter()
                .filter_map(|i| Some(store.data.traits.get(*i)?.name.as_str()))
                .collect()
        })
        .unwrap_or_default();
    let in_shop: Vec<&str> = scan
        .map(|scan| {
            scan.champions
                .iter()
                .filter_map(|i| Some(store.data.champions.get(*i)?.name.as_str()))
                .collect()
        })
        .unwrap_or_default();

    ui.horizontal_wrapped(|ui| {
        for name in &comp.traits {
            let matched = on_board.contains(&name.as_str());
            let color = if matched { ACCENT } else { MUTED };
            ui.label(RichText::new(name).small().color(color));
        }
    });

    hex_board(ui, store, comp, &in_shop);
    ui.label(
        RichText::new("Góra = front. Najedź na pole, aby zobaczyć itemy i zamienniki.")
            .small()
            .color(MUTED),
    );

    if scan.is_some() {
        ui.separator();
        ui.label(RichText::new("Odczyt F10").color(ACCENT));
        ui.label(format!("Traity: {}", list(&on_board)));
        ui.label(format!("Sklep: {}", list(&in_shop)));
        let mut matches: Vec<(usize, usize)> = store
            .comps
            .iter()
            .enumerate()
            .map(|(index, comp)| (overlap(comp, &on_board, &in_shop), index))
            .filter(|(score, _)| *score > 0)
            .collect();
        // Stable sort: comps that fit equally well stay in tier order.
        matches.sort_by_key(|(score, _)| std::cmp::Reverse(*score));
        ui.label("Najbliższe kompozycje:");
        for (_, index) in matches.into_iter().take(5) {
            let other = &store.comps[index];
            let tier = other.tier.map_or("X", Tier::label);
            let text = format!("[{tier}] {} ({})", other.name, other.origin.label());
            if ui.selectable_label(index == *selected, text).clicked() {
                *selected = index;
            }
        }
    }

    ui.separator();
    for unit in &comp.board {
        if unit.items.is_empty() && unit.alternatives.is_empty() {
            continue;
        }
        ui.horizontal_wrapped(|ui| {
            ui.label(RichText::new(&unit.name).strong());
            if !unit.items.is_empty() {
                ui.label(RichText::new(unit.items.join(", ")).small());
            }
            if !unit.alternatives.is_empty() {
                let text = format!("zamiennik: {}", unit.alternatives.join(", "));
                ui.label(RichText::new(text).small().color(ACCENT));
            }
        });
    }
    if !comp.notes.is_empty() {
        ui.separator();
        for note in &comp.notes {
            ui.label(format!("- {note}"));
        }
    }
    ui.label(
        RichText::new(format!("Źródło: {}", comp.source))
            .small()
            .color(MUTED),
    );
}

/// Shared traits weigh more than units that happen to be in the shop.
fn overlap(comp: &Comp, traits: &[&str], shop: &[&str]) -> usize {
    let traits = comp
        .traits
        .iter()
        .filter(|name| traits.contains(&name.as_str()))
        .count();
    let units = comp
        .board
        .iter()
        .filter(|unit| shop.contains(&unit.name.as_str()))
        .count();
    2 * traits + units
}

fn list(names: &[&str]) -> String {
    if names.is_empty() {
        "nic".into()
    } else {
        names.join(", ")
    }
}

fn hex_board(ui: &mut egui::Ui, store: &Store, comp: &Comp, in_shop: &[&str]) {
    // Odd rows are shifted by half a hex, so the board is 7.5 hexes wide.
    let width = ui.available_width().min(520.0);
    let hex_w = width / (BOARD_COLS as f32 + 0.5);
    let radius = hex_w / 3f32.sqrt();
    let height = radius * (1.5 * (BOARD_ROWS as f32 - 1.0) + 2.0);
    let (response, painter) = ui.allocate_painter(vec2(width, height), Sense::hover());
    let origin = response.rect.min;
    let center = |row: usize, col: usize| -> Pos2 {
        let shift = if row % 2 == 1 { 1.0 } else { 0.5 };
        pos2(
            origin.x + (col as f32 + shift) * hex_w,
            origin.y + radius * (1.0 + 1.5 * row as f32),
        )
    };

    let mut hovered: Option<&BoardUnit> = None;
    for row in 0..BOARD_ROWS {
        for col in 0..BOARD_COLS {
            let middle = center(row, col);
            let points: Vec<Pos2> = (0..6)
                .map(|corner| {
                    let angle =
                        std::f32::consts::FRAC_PI_3 * corner as f32 + std::f32::consts::FRAC_PI_6;
                    middle + (radius - 1.5) * vec2(angle.cos(), angle.sin())
                })
                .collect();
            let Some(unit) = comp.board.iter().find(|u| (u.row, u.col) == (row, col)) else {
                painter.add(Shape::convex_polygon(
                    points,
                    Color32::from_rgba_unmultiplied(30, 34, 46, 120),
                    Stroke::new(1.0, EMPTY),
                ));
                continue;
            };
            let color = store.champion_cost(&unit.name).map_or(EMPTY, cost_color);
            let border = if in_shop.contains(&unit.name.as_str()) {
                Stroke::new(3.0, ACCENT)
            } else {
                Stroke::new(1.5, color)
            };
            painter.add(Shape::convex_polygon(
                points,
                color.gamma_multiply(0.35),
                border,
            ));
            let galley = painter.layout(
                unit.name.clone(),
                FontId::proportional((hex_w * 0.19).clamp(8.0, 12.0)),
                Color32::WHITE,
                hex_w * 0.92,
            );
            painter.galley(middle - galley.size() / 2.0, galley, Color32::WHITE);
            if let Some(stars) = unit.stars {
                painter.text(
                    middle - vec2(0.0, radius * 0.62),
                    Align2::CENTER_CENTER,
                    format!("{stars}*"),
                    FontId::proportional(9.0),
                    Color32::from_rgb(255, 214, 110),
                );
            }
            for slot in 0..unit.items.len() {
                let offset = slot as f32 - (unit.items.len() as f32 - 1.0) / 2.0;
                painter.circle_filled(
                    middle + vec2(offset * 7.0, radius * 0.62),
                    2.5,
                    Color32::from_rgb(255, 214, 110),
                );
            }
            if response
                .hover_pos()
                .is_some_and(|pointer| pointer.distance(middle) < hex_w / 2.0)
            {
                hovered = Some(unit);
            }
        }
    }

    if let Some(unit) = hovered {
        let items = if unit.items.is_empty() {
            "bez konkretnych itemów".to_owned()
        } else {
            unit.items.join("\n")
        };
        let mut text = format!("{}\n{items}", unit.name);
        if !unit.alternatives.is_empty() {
            text.push_str(&format!("\nZamiennik: {}", unit.alternatives.join(", ")));
        }
        response.on_hover_text_at_pointer(text);
    }
}

fn cost_color(cost: u8) -> Color32 {
    match cost {
        1 => Color32::from_rgb(150, 158, 170),
        2 => Color32::from_rgb(70, 180, 110),
        3 => Color32::from_rgb(70, 145, 230),
        4 => Color32::from_rgb(190, 90, 220),
        _ => Color32::from_rgb(235, 180, 60),
    }
}
