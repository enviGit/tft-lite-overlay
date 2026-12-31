//! 4x7 hex board and what to build: carousel, items, 3-stars and swaps.

use eframe::egui::{
    self, Align, Color32, FontId, Layout, Pos2, Rect, RichText, Sense, Shape, Stroke, UiBuilder,
    pos2, vec2,
};

use super::{
    ACCENT, Header, MUTED, View,
    augments_tab::names,
    badge, card, comp_header, comp_notes, cost_color, heading, section,
    theme::{self, EMPTY, bold},
};
use crate::{
    icons::Icons,
    lang::tr,
    model::{BOARD_COLS, BOARD_ROWS, BoardUnit, Comp, CompOrigin},
    store::Store,
    suggest::{self, Opener, Why, plan_b},
};

const STAR: Color32 = Color32::from_rgb(255, 214, 110);

pub fn show(
    ui: &mut egui::Ui,
    store: &Store,
    icons: Option<&Icons>,
    selected: &mut usize,
    opener: &Opener,
) -> Header {
    let header = comp_header(ui, store, selected);
    let view = View { store, icons };
    let Some(comp) = store.comps.get(*selected) else {
        return header;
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

    early_game(ui, &view, comp);

    let mut carriers: Vec<&BoardUnit> = comp.board.iter().filter(|u| !u.items.is_empty()).collect();
    carriers.sort_by_key(|unit| {
        (
            comp.carry.as_ref() != Some(&unit.name),
            std::cmp::Reverse(unit.items.len()),
        )
    });
    let builds = carriers.iter().map(|unit| (&unit.name, &unit.items));
    build_rows(
        ui,
        &view,
        tr("Najlepsze itemy (BiS)", "Best in slot"),
        builds.collect(),
    );
    emblems(ui, &view, comp, opener);
    if !comp.alt_builds.is_empty() {
        let builds = comp.alt_builds.iter().map(|b| (&b.name, &b.items));
        build_rows(
            ui,
            &view,
            tr("Inne dobre buildy", "Other good builds"),
            builds.collect(),
        );
    }

    let three_stars: Vec<&BoardUnit> = comp
        .board
        .iter()
        .filter(|unit| unit.stars.is_some_and(|stars| stars >= 3))
        .collect();
    if !three_stars.is_empty() {
        section(ui, tr("Rób na 3 gwiazdki", "Worth 3-starring"), |ui| {
            ui.horizontal_wrapped(|ui| {
                for unit in three_stars {
                    view.icon(ui, &unit.name, 28.0, false);
                    ui.label(&unit.name);
                }
            });
        });
    }

    if comp.board.iter().any(|unit| !unit.alternatives.is_empty()) {
        // TFTAcademy lists late game upgrades, BunnyMuffins equal substitutes.
        let title = match comp.origin {
            CompOrigin::TftAcademy => tr("Do wymiany w late game", "Swap out late game"),
            CompOrigin::BunnyMuffins => tr("Zamienniki", "Substitutes"),
        };
        section(ui, title, |ui| {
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
        });
    }

    augments(ui, &view, *selected);
    let next = alternatives(ui, &view, opener, *selected);
    comp_notes(ui, comp, false);
    ui.label(RichText::new(&comp.source).small().color(MUTED));
    if let Some(next) = next {
        *selected = next;
    }
    header
}

/// A champion with its items in each line.
fn build_rows(
    ui: &mut egui::Ui,
    view: &View<'_>,
    title: &str,
    builds: Vec<(&String, &Vec<String>)>,
) {
    if builds.is_empty() {
        return;
    }
    section(ui, title, |ui| {
        for (index, (unit, items)) in builds.into_iter().enumerate() {
            if index > 0 {
                ui.separator();
            }
            ui.horizontal(|ui| unit_items(ui, view, unit, items));
        }
    });
}

fn unit_items(ui: &mut egui::Ui, view: &View<'_>, unit: &str, items: &[String]) {
    view.icon(ui, unit, 28.0, false);
    ui.label(unit);
    for item in items {
        view.icon(ui, item, 24.0, false);
    }
}

/// What to do in the first rounds: the plan of the guide, who to play and
/// collect, what to take from the carousel and who holds the first items.
/// Without a published priority, the components of the carry's items are shown.
fn early_game(ui: &mut egui::Ui, view: &View<'_>, comp: &Comp) {
    let store = view.store;
    let (carousel, components) = if comp.carousel.is_empty() {
        (
            tr("Karuzela (komponenty carry)", "Carousel (carry components)"),
            carry_components(store, comp),
        )
    } else {
        (
            tr("Karuzela (od najważniejszego)", "Carousel (best first)"),
            comp.carousel.iter().map(String::as_str).collect(),
        )
    };
    let (keep, replace) = suggest::early_units(comp);
    // The traits belong to the whole board, so only one line names them.
    let traits: Vec<String> = suggest::active_traits(store, &comp.early)
        .into_iter()
        .map(|(name, count)| format!("{} {count}", store.local(name)))
        .collect();
    let traits = traits.join(", ");
    let (first_note, second_note) = if keep.is_empty() {
        ("", traits.as_str())
    } else {
        (traits.as_str(), "")
    };
    let rows = [
        (
            tr("Etap 2, zostają do końca", "Stage 2, stay in the comp"),
            first_note,
            keep,
        ),
        (
            tr("Etap 2, później do wymiany", "Stage 2, replaced later"),
            second_note,
            replace,
        ),
        (
            tr("Zbieraj od początku", "Collect from the start"),
            tr("Są w końcowym składzie", "They are in the final comp"),
            suggest::collect_early(store, comp),
        ),
        (
            tr("Gdy kogoś brakuje", "If someone is missing"),
            tr("Mają te same traity", "They share the traits"),
            suggest::early_substitutes(store, comp),
        ),
        (carousel, "", components),
    ];
    if comp.opening.is_none() && rows.iter().all(|(_, _, names)| names.is_empty()) {
        return;
    }
    theme::list(ui, tr("Początek gry", "Early game"), |ui| {
        let mut first = true;
        if let Some(opening) = &comp.opening {
            theme::note_row(ui, true, opening.get());
            first = false;
        }
        for (title, note, names) in rows {
            if names.is_empty() {
                continue;
            }
            theme::row(ui, std::mem::take(&mut first), title, note, |ui| {
                // Rows are filled from the right edge.
                for name in names.into_iter().rev() {
                    view.icon(ui, name, 26.0, false);
                }
            });
        }
        for unit in comp.early.iter().filter(|unit| !unit.items.is_empty()) {
            let title = format!("{} {}", tr("Pierwsze itemy:", "First items:"), unit.name);
            theme::row(ui, std::mem::take(&mut first), &title, "", |ui| {
                for item in unit.items.iter().rev() {
                    view.icon(ui, item, 26.0, false);
                }
                view.icon(ui, &unit.name, 26.0, false);
            });
        }
        if !comp.augment_kinds.is_empty() {
            let kinds: Vec<&str> = comp.augment_kinds.iter().map(|k| augment_kind(k)).collect();
            let title = tr("Jakich augmentów szukać", "Augments to look for");
            theme::row(ui, std::mem::take(&mut first), title, "", |ui| {
                ui.label(kinds.join(" > "));
            });
        }
    });
}

/// Emblems to craft or pick, the strongest first, with the reason and the
/// champion to wear it. Those in hand are marked.
fn emblems(ui: &mut egui::Ui, view: &View<'_>, comp: &Comp, opener: &Opener) {
    let store = view.store;
    let found = suggest::good_emblems(store, comp);
    if found.is_empty() {
        return;
    }
    theme::list(ui, tr("Dobre emblematy", "Good emblems"), |ui| {
        for (index, emblem) in found.iter().enumerate() {
            let step = match &emblem.why {
                Why::Step { name, to } => format!(
                    "{} {} {} > {to}",
                    tr("Z traitów:", "From the traits:"),
                    store.local(name),
                    to - 1
                ),
                _ => String::new(),
            };
            let note = match &emblem.why {
                Why::Core => tr(
                    "Kompozycja jest na nim oparta",
                    "The comp is built around it",
                ),
                Why::Guide { .. } => tr("Z poradnika", "From the guide"),
                Why::Step { .. } => step.as_str(),
                _ => tr("Kompozycja gra tym traitem", "The comp plays this trait"),
            };
            theme::row(ui, index == 0, store.local(&emblem.item), note, |ui| {
                // Rows are filled from the right edge.
                let arrow = if let Some(holder) = &emblem.holder {
                    view.icon(ui, holder, 26.0, false);
                    MUTED
                } else {
                    // Keeps the emblems in one column.
                    ui.allocate_exact_size(vec2(26.0, 26.0), Sense::hover());
                    Color32::TRANSPARENT
                };
                ui.label(RichText::new(">").color(arrow));
                view.icon(ui, &emblem.item, 26.0, false);
                if let Some(tier) = store.emblem_tier(&emblem.item) {
                    badge(ui, 18.0, Some(tier));
                }
                if opener.items.contains_key(&emblem.item) {
                    ui.label(RichText::new(tr("masz", "you have it")).color(ACCENT));
                }
                if index == 0 {
                    let label = RichText::new(tr("mój typ", "top pick")).color(STAR);
                    ui.label(label).on_hover_text(tr(
                        "Najpierw wybór poradnika. Potem liczy się próg traitu, zalecany nosiciel na planszy, liczba postaci z tym traitem i ogólny tier emblematu.",
                        "The guide's choice comes first. Then the next step of a trait, a recommended wearer on the board, how many champions share the trait and the general tier of the emblem.",
                    ));
                }
            });
        }
    });
}

fn augment_kind(kind: &str) -> &str {
    match kind {
        "ITEMS" => tr("itemy", "items"),
        "ECON" => tr("ekonomia", "econ"),
        "COMBAT" => tr("walka", "combat"),
        "HERO" => tr("bohater", "hero"),
        "EMBLEM" => tr("emblemat", "emblem"),
        other => other,
    }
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
    let width = (ui.available_width() - 10.0).min(520.0);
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
    let cost = view.store.champion_cost(&unit.name);
    let color = cost.map_or(EMPTY, cost_color);
    let painted = view
        .icons
        .zip(view.store.id_of(&unit.name))
        .is_some_and(|(icons, id)| icons.paint_polygon(painter, id, middle, &points));
    if !painted {
        painter.add(Shape::convex_polygon(
            points.clone(),
            color.gamma_multiply(0.35),
            Stroke::NONE,
        ));
        let galley = painter.layout(
            unit.name.clone(),
            FontId::proportional((radius * 0.33).clamp(8.0, 12.0)),
            Color32::WHITE,
            radius * 1.6,
        );
        painter.galley(middle - galley.size() / 2.0, galley, Color32::WHITE);
    }
    if opener.units.contains(&unit.name) {
        painter.add(Shape::closed_line(points, Stroke::new(3.0, ACCENT)));
    } else {
        theme::cost_outline(painter, &points, 2.0, cost.unwrap_or(1));
    }

    if let Some(stars) = unit.stars {
        // Drawn, because the font has no star glyph at every size.
        for star in 0..stars {
            let offset = (star as f32 - (stars as f32 - 1.0) / 2.0) * 7.0;
            let at = middle + vec2(offset, -radius * 0.68);
            painter.circle(at, 3.0, STAR, Stroke::new(1.0, Color32::BLACK));
        }
    }
    let size = radius * 0.42;
    for (slot, item) in unit.items.iter().enumerate() {
        let offset = (slot as f32 - (unit.items.len() as f32 - 1.0) / 2.0) * (size + 1.0);
        let at = middle + vec2(offset, radius * 0.55);
        view.paint(painter, item, Rect::from_center_size(at, vec2(size, size)));
    }
}

/// Augments the guides recommend for this comp, the most wanted first.
fn augments(ui: &mut egui::Ui, view: &View, selected: usize) {
    let score = |index: usize| {
        let rating = view.store.rating(index).map_or(0.0, |r| r.score);
        // What the guides ask for goes first, the general grade second.
        view.store.augment_fit(selected, index) * 10.0 + rating
    };
    let mut wanted: Vec<(f32, usize)> = (0..view.store.data.augments.len())
        .filter(|index| view.store.augment_fit(selected, *index) > 0.0)
        .map(|index| (score(index), index))
        .collect();
    if wanted.is_empty() {
        return;
    }
    wanted.sort_by(|a, b| b.0.total_cmp(&a.0));
    let title = tr("Augmenty pod tę kompozycję", "Augments for this comp");
    section(ui, title, |ui| {
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing = vec2(4.0, 4.0);
            for (_, index) in wanted.into_iter().take(24) {
                let augment = &view.store.data.augments[index];
                let name = names(augment).0;
                let (rect, response) = ui.allocate_exact_size(vec2(28.0, 28.0), Sense::hover());
                let painted = view
                    .icons
                    .is_some_and(|icons| icons.paint(ui.painter(), &augment.id, rect));
                if !painted {
                    view.paint(ui.painter(), name, rect);
                }
                let grade = view.store.rating(index).map_or("-", |r| r.grade());
                response.on_hover_text(format!("{name} ({grade})"));
            }
        });
    });
}

/// Comps to turn to when this one does not work out. Returns the clicked one.
fn alternatives(ui: &mut egui::Ui, view: &View, opener: &Opener, selected: usize) -> Option<usize> {
    let found = plan_b(view.store, opener, selected);
    if found.is_empty() {
        return None;
    }
    heading(
        ui,
        tr("Plan B (co przechodzi dalej)", "Plan B (what carries over)"),
    );
    let mut picked = None;
    for other in found {
        let Some(comp) = view.store.comps.get(other.comp) else {
            continue;
        };
        let row = card(ui, 36.0, false);
        let mut clicked = row.clicked();
        let content = UiBuilder::new()
            .max_rect(row.rect.shrink2(vec2(8.0, 0.0)))
            .layout(Layout::left_to_right(Align::Center));
        let ui = &mut ui.new_child(content);
        badge(ui, 20.0, comp.tier);
        if let Some(carry) = &comp.carry {
            clicked |= view.icon(ui, carry, 28.0, false).clicked();
        }
        ui.label(RichText::new(view.store.comp_name(other.comp)).font(bold(13.0)));
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            ui.spacing_mut().item_spacing.x = 3.0;
            for item in other.items.iter().take(3) {
                clicked |= view.icon(ui, item, 22.0, false).clicked();
            }
            for unit in other.units.iter().take(5) {
                clicked |= view.icon(ui, unit, 22.0, false).clicked();
            }
        });
        if clicked {
            picked = Some(other.comp);
        }
    }
    picked
}
