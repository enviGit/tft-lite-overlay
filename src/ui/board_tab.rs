//! 4x7 hex board and what to build: carousel, items, 3-stars and swaps.

use eframe::egui::{self, Color32, FontId, Pos2, Rect, RichText, Sense, Shape, Stroke, pos2, vec2};

use super::{ACCENT, MUTED, View, comp_header, comp_notes};
use crate::{
    icons::Icons,
    lang::tr,
    model::{BOARD_COLS, BOARD_ROWS, BoardUnit, Comp, CompOrigin},
    store::Store,
    suggest::Opener,
};

const EMPTY: Color32 = Color32::from_rgb(52, 58, 76);
const GOLD: Color32 = Color32::from_rgb(255, 214, 110);

/// Returns true when settings changed and should be saved.
pub fn show(
    ui: &mut egui::Ui,
    store: &mut Store,
    icons: Option<&Icons>,
    selected: &mut usize,
    opener: &Opener,
) -> bool {
    let changed = comp_header(ui, store, selected);
    let view = View { store, icons };
    let Some(comp) = store.comps.get(*selected) else {
        return changed;
    };

    ui.horizontal_wrapped(|ui| {
        for name in &comp.traits {
            let color = if opener.traits.contains(name) {
                ACCENT
            } else {
                MUTED
            };
            ui.label(RichText::new(store.local(name)).small().color(color));
        }
    });
    hex_board(ui, &view, comp, opener);

    carousel(ui, &view, comp);
    if comp.early.iter().any(|unit| !unit.items.is_empty()) {
        heading(
            ui,
            tr("Pierwsze itemy (kto trzyma)", "First items (holder)"),
        );
        ui.horizontal_wrapped(|ui| {
            for unit in comp.early.iter().filter(|unit| !unit.items.is_empty()) {
                unit_items(ui, &view, &unit.name, &unit.items);
                ui.add_space(8.0);
            }
        });
    }

    heading(ui, tr("Najlepsze itemy (BiS)", "Best in slot"));
    let mut carriers: Vec<&BoardUnit> = comp.board.iter().filter(|u| !u.items.is_empty()).collect();
    carriers.sort_by_key(|unit| {
        (
            comp.carry.as_ref() != Some(&unit.name),
            std::cmp::Reverse(unit.items.len()),
        )
    });
    for unit in carriers {
        ui.horizontal(|ui| unit_items(ui, &view, &unit.name, &unit.items));
    }
    if !comp.alt_builds.is_empty() {
        heading(ui, tr("Inne dobre buildy", "Other good builds"));
        for build in &comp.alt_builds {
            ui.horizontal(|ui| unit_items(ui, &view, &build.name, &build.items));
        }
    }

    let three_stars: Vec<&BoardUnit> = comp
        .board
        .iter()
        .filter(|unit| unit.stars.is_some_and(|stars| stars >= 3))
        .collect();
    if !three_stars.is_empty() {
        heading(ui, tr("Rób na 3 gwiazdki", "Worth 3-starring"));
        ui.horizontal_wrapped(|ui| {
            for unit in three_stars {
                view.icon(ui, &unit.name, 28.0, false);
                ui.label(&unit.name);
            }
        });
    }

    if comp.board.iter().any(|unit| !unit.alternatives.is_empty()) {
        // TFTAcademy lists late game upgrades, BunnyMuffins equal substitutes.
        heading(
            ui,
            match comp.origin {
                CompOrigin::TftAcademy => tr("Do wymiany w late game", "Swap out late game"),
                CompOrigin::BunnyMuffins => tr("Zamienniki", "Substitutes"),
            },
        );
        ui.horizontal_wrapped(|ui| {
            for unit in comp.board.iter().filter(|u| !u.alternatives.is_empty()) {
                view.icon(ui, &unit.name, 24.0, false);
                ui.label(">");
                for name in &unit.alternatives {
                    view.icon(ui, name, 24.0, false);
                }
                ui.add_space(10.0);
            }
        });
    }

    comp_notes(ui, comp);
    ui.label(RichText::new(&comp.source).small().color(MUTED));
    changed
}

fn heading(ui: &mut egui::Ui, text: &str) {
    ui.add_space(4.0);
    ui.label(RichText::new(text).color(ACCENT));
}

fn unit_items(ui: &mut egui::Ui, view: &View<'_>, unit: &str, items: &[String]) {
    view.icon(ui, unit, 28.0, false);
    ui.label(unit);
    for item in items {
        view.icon(ui, item, 24.0, false);
    }
}

/// Without a published priority, the components of the carry's items are shown.
fn carousel(ui: &mut egui::Ui, view: &View<'_>, comp: &Comp) {
    let (title, names) = if comp.carousel.is_empty() {
        (
            tr("Karuzela (komponenty carry)", "Carousel (carry components)"),
            carry_components(view.store, comp),
        )
    } else {
        (
            tr("Karuzela (od najważniejszego)", "Carousel (best first)"),
            comp.carousel.iter().map(String::as_str).collect(),
        )
    };
    if names.is_empty() {
        return;
    }
    heading(ui, title);
    ui.horizontal(|ui| {
        for name in names {
            view.icon(ui, name, 28.0, false);
        }
    });
}

fn carry_components<'a>(store: &'a Store, comp: &Comp) -> Vec<&'a str> {
    let mut names = Vec::new();
    for unit in &comp.board {
        if comp.carry.as_ref() != Some(&unit.name) {
            continue;
        }
        for component in unit
            .items
            .iter()
            .filter_map(|item| store.recipe(item))
            .flatten()
        {
            if !names.contains(&component.as_str()) {
                names.push(component.as_str());
            }
        }
    }
    names
}

fn hex_board(ui: &mut egui::Ui, view: &View<'_>, comp: &Comp, opener: &Opener) {
    // Odd rows are shifted by half a hex, so the board is 7.5 hexes wide.
    let width = ui.available_width().min(520.0);
    let hex_w = width / (BOARD_COLS as f32 + 0.5);
    let radius = hex_w / 3f32.sqrt();
    let height = radius * (1.5 * (BOARD_ROWS as f32 - 1.0) + 2.0);
    let (response, painter) = ui.allocate_painter(vec2(width, height), Sense::hover());
    let origin = response.rect.min;

    let mut hovered: Option<&BoardUnit> = None;
    for row in 0..BOARD_ROWS {
        for col in 0..BOARD_COLS {
            let shift = if row % 2 == 1 { 1.0 } else { 0.5 };
            let middle = pos2(
                origin.x + (col as f32 + shift) * hex_w,
                origin.y + radius * (1.0 + 1.5 * row as f32),
            );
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
            draw_unit(&painter, view, unit, middle, radius, points, opener);
            if response
                .hover_pos()
                .is_some_and(|pointer| pointer.distance(middle) < hex_w / 2.0)
            {
                hovered = Some(unit);
            }
        }
    }

    if let Some(unit) = hovered {
        let store = view.store;
        let mut lines = vec![unit.name.clone()];
        lines.extend(unit.items.iter().map(|item| store.local(item).to_owned()));
        response.on_hover_text_at_pointer(lines.join("\n"));
    }
}

fn draw_unit(
    painter: &egui::Painter,
    view: &View<'_>,
    unit: &BoardUnit,
    middle: Pos2,
    radius: f32,
    points: Vec<Pos2>,
    opener: &Opener,
) {
    let color = view
        .store
        .champion_cost(&unit.name)
        .map_or(EMPTY, cost_color);
    let border = if opener.units.contains(&unit.name) {
        Stroke::new(3.0, ACCENT)
    } else {
        Stroke::new(2.0, color)
    };
    let painted = view
        .icons
        .zip(view.store.id_of(&unit.name))
        .is_some_and(|(icons, id)| icons.paint_polygon(painter, id, middle, &points));
    if painted {
        painter.add(Shape::closed_line(points, border));
    } else {
        painter.add(Shape::convex_polygon(
            points,
            color.gamma_multiply(0.35),
            border,
        ));
        let galley = painter.layout(
            unit.name.clone(),
            FontId::proportional((radius * 0.33).clamp(8.0, 12.0)),
            Color32::WHITE,
            radius * 1.6,
        );
        painter.galley(middle - galley.size() / 2.0, galley, Color32::WHITE);
    }

    if let Some(stars) = unit.stars {
        // Drawn, because the font has no star glyph at every size.
        for star in 0..stars {
            let offset = (star as f32 - (stars as f32 - 1.0) / 2.0) * 7.0;
            let at = middle + vec2(offset, -radius * 0.68);
            painter.circle(at, 3.0, GOLD, Stroke::new(1.0, Color32::BLACK));
        }
    }
    let size = radius * 0.42;
    for (slot, item) in unit.items.iter().enumerate() {
        let offset = (slot as f32 - (unit.items.len() as f32 - 1.0) / 2.0) * (size + 1.0);
        let at = middle + vec2(offset, radius * 0.55);
        view.paint(painter, item, Rect::from_center_size(at, vec2(size, size)));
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
