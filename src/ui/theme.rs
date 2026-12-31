//! Colours, fonts and small painted parts. Everything here is a flat shape;
//! the only pictures are icons and splash art. Effects last under a second and then stop
//! repainting.

use std::{
    path::PathBuf,
    sync::Arc,
    time::{Duration, Instant},
};

use eframe::egui::{
    self, Align2, Color32, Context, CornerRadius, FontData, FontDefinitions, FontFamily, FontId,
    Painter, Pos2, Rect, Response, RichText, Sense, Shadow, Shape, Stroke, StrokeKind, TextStyle,
    pos2, vec2,
};

use crate::model::Tier;

pub const GOLD: Color32 = Color32::from_rgb(214, 178, 104);
pub const ACCENT: Color32 = Color32::from_rgb(86, 200, 216);
pub const TEXT: Color32 = Color32::from_rgb(232, 230, 220);
pub const MUTED: Color32 = Color32::from_rgb(150, 160, 178);
pub const WARN: Color32 = Color32::from_rgb(255, 190, 90);
pub const LINE: Color32 = Color32::from_rgb(52, 62, 84);
pub const EMPTY: Color32 = Color32::from_rgb(44, 52, 72);
const CLOSE: Color32 = Color32::from_rgb(196, 62, 62);
pub const TITLE_HEIGHT: f32 = 28.0;
const HOVER: Color32 = Color32::from_rgb(62, 73, 98);
pub const CARD: Color32 = Color32::from_rgb(24, 30, 44);
const CARD_HOVER: Color32 = Color32::from_rgb(34, 43, 62);
const CARD_SELECTED: Color32 = Color32::from_rgb(38, 50, 66);
const DARK: Color32 = Color32::from_rgb(14, 17, 25);

/// Effects run at 50 frames a second; more only takes time from the game.
const FRAME: Duration = Duration::from_millis(20);

pub fn background(alpha: u8) -> Color32 {
    Color32::from_rgba_unmultiplied(12, 16, 26, alpha)
}

pub fn apply(ctx: &Context) {
    ctx.set_theme(egui::Theme::Dark);
    ctx.set_fonts(system_fonts());
    ctx.all_styles_mut(|style| {
        style.animation_time = 0.0; // no repaints for animations
        style.interaction.selectable_labels = false;
        for (text, size) in [
            (TextStyle::Small, 11.0),
            (TextStyle::Body, 13.5),
            (TextStyle::Button, 13.5),
            (TextStyle::Heading, 17.0),
        ] {
            style.text_styles.insert(text, FontId::proportional(size));
        }
        style.spacing.item_spacing = vec2(8.0, 4.0);
        style.spacing.button_padding = vec2(8.0, 3.0);

        let visuals = &mut style.visuals;
        visuals.override_text_color = Some(TEXT);
        visuals.selection.bg_fill = Color32::from_rgb(70, 60, 36);
        visuals.selection.stroke = Stroke::new(1.0, GOLD);
        visuals.extreme_bg_color = DARK;
        visuals.window_fill = CARD;
        visuals.window_stroke = Stroke::new(1.0, GOLD.gamma_multiply(0.5));
        visuals.popup_shadow = Shadow::NONE;
        visuals.window_shadow = Shadow::NONE;
        visuals.text_edit_bg_color = Some(CARD);
        let radius = CornerRadius::same(6);
        visuals.menu_corner_radius = radius;
        let widgets = &mut visuals.widgets;
        widgets.noninteractive.bg_stroke = Stroke::new(1.0, LINE);
        // Controls are filled and have no outline.
        for (widget, fill) in [
            (&mut widgets.inactive, EMPTY),
            (&mut widgets.hovered, HOVER),
            (&mut widgets.active, HOVER),
            (&mut widgets.open, HOVER),
        ] {
            widget.bg_fill = fill;
            widget.weak_bg_fill = fill;
            widget.bg_stroke = Stroke::NONE;
            widget.corner_radius = radius;
        }
        // Slider rails and scroll bars need to stand out from the background.
        widgets.inactive.bg_fill = LINE;
        visuals.slider_trailing_fill = true;
    });
}

/// Segoe UI ships with Windows, so nothing is bundled. The built-in fonts stay
/// as a fallback for missing glyphs or files.
fn system_fonts() -> FontDefinitions {
    let mut fonts = FontDefinitions::default();
    let dir = PathBuf::from(std::env::var_os("WINDIR").unwrap_or_default()).join("Fonts");
    let fallback = fonts
        .families
        .get(&FontFamily::Proportional)
        .cloned()
        .unwrap_or_default();
    for (family, file) in [
        (FontFamily::Proportional, "segoeui.ttf"),
        (bold_family(), "seguisb.ttf"),
    ] {
        let mut names = fallback.clone();
        if let Ok(data) = std::fs::read(dir.join(file)) {
            fonts
                .font_data
                .insert(file.into(), Arc::new(FontData::from_owned(data)));
            names.insert(0, file.into());
        }
        fonts.families.insert(family, names);
    }
    fonts
}

fn bold_family() -> FontFamily {
    FontFamily::Name("bold".into())
}

pub fn bold(size: f32) -> FontId {
    FontId::new(size, bold_family())
}

pub fn tier_color(tier: Tier) -> Color32 {
    match tier {
        Tier::S => Color32::from_rgb(255, 118, 118),
        Tier::A => Color32::from_rgb(255, 178, 96),
        Tier::B => Color32::from_rgb(240, 216, 104),
        Tier::C => Color32::from_rgb(134, 212, 130),
        Tier::D => Color32::from_rgb(136, 172, 222),
    }
}

pub fn cost_color(cost: u8) -> Color32 {
    match cost {
        1 => Color32::from_rgb(140, 150, 166),
        2 => Color32::from_rgb(56, 178, 108),
        3 => Color32::from_rgb(66, 142, 232),
        4 => Color32::from_rgb(196, 84, 222),
        5 | 6 => Color32::from_rgb(240, 186, 62),
        // For text; frames go through all of the prism.
        _ => PRISM[0],
    }
}

/// Colours of champions above 5 gold, like prismatic frames in the game.
const PRISM: [Color32; 5] = [
    Color32::from_rgb(255, 176, 226),
    Color32::from_rgb(190, 150, 255),
    Color32::from_rgb(120, 190, 255),
    Color32::from_rgb(130, 245, 225),
    Color32::from_rgb(255, 240, 170),
];

/// A closed line in the colour of the cost.
pub fn cost_outline(painter: &Painter, points: &[Pos2], width: f32, cost: u8) {
    if cost <= 5 {
        let line = Stroke::new(width, cost_color(cost));
        painter.add(Shape::closed_line(points.to_vec(), line));
        return;
    }
    // Short pieces, each a little further through the prism.
    const PIECES: usize = 6;
    let steps = points.len() * PIECES;
    for step in 0..steps {
        let at = |step: usize| {
            let (corner, part) = (step / PIECES, step % PIECES);
            let (from, to) = (
                points[corner % points.len()],
                points[(corner + 1) % points.len()],
            );
            from + (to - from) * (part as f32 / PIECES as f32)
        };
        let place = step as f32 / steps as f32 * PRISM.len() as f32;
        let (from, to) = (
            PRISM[place as usize % PRISM.len()],
            PRISM[(place as usize + 1) % PRISM.len()],
        );
        let color = from.lerp_to_gamma(to, place.fract());
        painter.line_segment([at(step), at(step + 1)], Stroke::new(width, color));
    }
}

/// The frame of an icon in the colour of the cost.
pub fn cost_frame(painter: &Painter, rect: Rect, width: f32, cost: u8) {
    if cost <= 5 {
        let line = Stroke::new(width, cost_color(cost));
        painter.rect_stroke(rect, 4.0, line, StrokeKind::Inside);
        return;
    }
    let edge = rect.shrink(width / 2.0);
    let cut = 2.0;
    let points = [
        edge.left_top() + vec2(cut, 0.0),
        edge.right_top() + vec2(-cut, 0.0),
        edge.right_top() + vec2(0.0, cut),
        edge.right_bottom() + vec2(0.0, -cut),
        edge.right_bottom() + vec2(-cut, 0.0),
        edge.left_bottom() + vec2(cut, 0.0),
        edge.left_bottom() + vec2(0.0, -cut),
        edge.left_top() + vec2(0.0, cut),
    ];
    cost_outline(painter, &points, width, cost);
}

/// Goes from 0 to 1 within `seconds` of `since`, fast at first. Asks for the
/// next frame only until it gets there. Without a start it is already done.
pub fn progress(ctx: &Context, since: Option<Instant>, seconds: f32) -> f32 {
    let Some(since) = since else {
        return 1.0;
    };
    let left = 1.0 - (since.elapsed().as_secs_f32() / seconds).min(1.0);
    if left > 0.0 {
        ctx.request_repaint_after(FRAME);
    }
    1.0 - left.powi(3)
}

/// Two gold flashes over a top augment.
pub fn glow(ui: &egui::Ui, rect: Rect, since: Option<Instant>) {
    const SECONDS: f32 = 1.2;
    let Some(start) = since else {
        return;
    };
    if progress(ui.ctx(), since, SECONDS) >= 1.0 {
        return;
    }
    let time = (start.elapsed().as_secs_f32() / SECONDS).min(1.0);
    let light = (time * std::f32::consts::TAU).sin().abs() * (1.0 - time);
    let painter = ui.painter();
    painter.rect_filled(rect, 5.0, GOLD.gamma_multiply(light * 0.45));
    let frame = Stroke::new(3.0, GOLD.gamma_multiply(light));
    painter.rect_stroke(rect, 5.0, frame, StrokeKind::Inside);
}

fn paint_badge(painter: &Painter, center: Pos2, size: f32, tier: Option<Tier>) {
    grade_badge(painter, center, size, tier.map(|tier| (tier, tier.label())));
}

/// Filled square with the grade in the colour of its tier.
pub fn grade_badge(
    painter: &Painter,
    center: Pos2,
    size: f32,
    grade: Option<(Tier, &'static str)>,
) {
    let rect = Rect::from_center_size(center, vec2(size, size));
    let (fill, text, letter) = match grade {
        Some((tier, label)) => (tier_color(tier), DARK, label),
        None => (EMPTY, MUTED, "-"),
    };
    let scale = if letter.len() > 1 { 0.6 } else { 0.72 };
    painter.rect_filled(rect, 4.0, fill);
    painter.text(
        center,
        Align2::CENTER_CENTER,
        letter,
        bold(size * scale),
        text,
    );
}

pub fn badge(ui: &mut egui::Ui, size: f32, tier: Option<Tier>) {
    let (rect, _) = ui.allocate_exact_size(vec2(size, size), Sense::hover());
    paint_badge(ui.painter(), rect.center(), size, tier);
}

/// Tab in the title bar, on a filled capsule when selected.
pub fn tab(ui: &mut egui::Ui, text: &str, selected: bool) -> Response {
    let color = if selected { TEXT } else { MUTED };
    let galley = ui
        .painter()
        .layout_no_wrap(text.to_owned(), bold(14.0), color);
    let size = vec2(galley.size().x + 14.0, TITLE_HEIGHT);
    let (rect, response) = ui.allocate_exact_size(size, Sense::click());
    let text_color = if response.hovered() { TEXT } else { color };
    if selected {
        let capsule = rect.shrink2(vec2(0.0, 2.0));
        ui.painter().rect_filled(capsule, 7.0, EMPTY);
    }
    let at = rect.center() - galley.size() / 2.0;
    ui.painter()
        .galley_with_override_text_color(at, galley, text_color);
    response
}

/// Settings that belong together: a quiet title over a rounded card.
pub fn group(ui: &mut egui::Ui, title: &str, rows: impl FnOnce(&mut egui::Ui)) {
    let width = card_width(ui);
    let (rect, _) = ui.allocate_exact_size(vec2(width, 22.0), Sense::hover());
    let at = pos2(rect.left() + 12.0, rect.center().y);
    ui.painter()
        .text(at, Align2::LEFT_CENTER, title, bold(12.0), MUTED);
    rows_card(ui, width, rows);
    ui.add_space(12.0);
}

/// One line of a group: name on the left, controls on the right, added from
/// the right edge. All but the first line of a group have a line above.
pub fn row(
    ui: &mut egui::Ui,
    first: bool,
    title: &str,
    note: &str,
    controls: impl FnOnce(&mut egui::Ui),
) -> Response {
    let height = if note.is_empty() { 36.0 } else { 42.0 };
    let size = vec2(ui.available_width(), height);
    let (rect, response) = ui.allocate_exact_size(size, Sense::hover());
    let left = rect.left() + 12.0;
    let painter = ui.painter();
    if !first {
        let line = [pos2(left, rect.top()), pos2(rect.right(), rect.top())];
        painter.line_segment(line, Stroke::new(1.0, LINE));
    }
    let shift = if note.is_empty() { 0.0 } else { 8.0 };
    let at = pos2(left, rect.center().y - shift);
    let font = FontId::proportional(13.5);
    painter.text(at, Align2::LEFT_CENTER, title, font, TEXT);
    let at = pos2(left, rect.center().y + shift);
    let font = FontId::proportional(11.0);
    painter.text(at, Align2::LEFT_CENTER, note, font, MUTED);
    let content = egui::UiBuilder::new()
        .max_rect(rect.shrink2(vec2(12.0, 0.0)))
        .layout(egui::Layout::right_to_left(egui::Align::Center));
    controls(&mut ui.new_child(content));
    response
}

/// A switch for something that is on or off. Returns true when it changed.
pub fn toggle(ui: &mut egui::Ui, on: &mut bool) -> bool {
    let (rect, response) = ui.allocate_exact_size(vec2(36.0, 20.0), Sense::click());
    if response.clicked() {
        *on = !*on;
    }
    let (fill, x) = if *on {
        (GOLD, rect.right() - 10.0)
    } else {
        (LINE, rect.left() + 10.0)
    };
    ui.painter().rect_filled(rect, 10.0, fill);
    let knob = pos2(x, rect.center().y);
    ui.painter().circle_filled(knob, 8.0, Color32::WHITE);
    response.clicked()
}

/// Choices side by side in one capsule. Returns the one that was clicked.
pub fn segments(ui: &mut egui::Ui, width: f32, names: &[&str], chosen: usize) -> Option<usize> {
    let part = vec2(width, 24.0);
    let size = vec2(part.x * names.len() as f32, part.y);
    let (rect, response) = ui.allocate_exact_size(size, Sense::click());
    ui.painter().rect_filled(rect, 6.0, DARK);
    let mut left = rect.left();
    for (index, name) in names.iter().enumerate() {
        let part = Rect::from_min_size(pos2(left, rect.top()), part);
        left = part.right();
        let color = if index == chosen {
            ui.painter().rect_filled(part.shrink(2.0), 5.0, EMPTY);
            TEXT
        } else {
            MUTED
        };
        let font = FontId::proportional(12.5);
        ui.painter()
            .text(part.center(), Align2::CENTER_CENTER, name, font, color);
    }
    let at = response
        .interact_pointer_pos()
        .filter(|_| response.clicked())?;
    let index = ((at.x - rect.left()) / part.x) as usize;
    (index < names.len() && index != chosen).then_some(index)
}

/// Frame of a small button with a drawn picture; returns its colour too.
fn icon_button(ui: &mut egui::Ui, width: f32, on: bool) -> (Response, Color32) {
    let (rect, response) = ui.allocate_exact_size(vec2(width, 24.0), Sense::click());
    let (fill, color) = match (on, response.hovered()) {
        (true, _) => (EMPTY, GOLD),
        (false, true) => (HOVER, TEXT),
        (false, false) => (CARD, MUTED),
    };
    ui.painter().rect_filled(rect, 6.0, fill);
    (response, color)
}

/// A gear, for Options.
pub fn gear_button(ui: &mut egui::Ui, on: bool) -> Response {
    let (response, color) = icon_button(ui, 24.0, on);
    let (painter, center) = (ui.painter(), response.rect.center());
    for tooth in 0..8_u8 {
        let angle = f32::from(tooth) * std::f32::consts::FRAC_PI_4;
        let out = vec2(angle.cos(), angle.sin());
        painter.line_segment(
            [center + out * 4.5, center + out * 7.5],
            Stroke::new(2.6, color),
        );
    }
    painter.circle_stroke(center, 4.2, Stroke::new(2.4, color));
    response
}

/// One person for Ranked, two for Double Up. A click changes the mode.
pub fn mode_button(ui: &mut egui::Ui, double: bool) -> Response {
    let (response, _) = icon_button(ui, 32.0, false);
    let center = response.rect.center();
    let person = |x: f32, color: Color32| {
        let painter = ui.painter();
        painter.circle_filled(center + vec2(x, -4.0), 3.2, color);
        // Shoulders: the upper half of a circle.
        let shoulders = (0..=8_u8).map(|step| {
            let angle = std::f32::consts::PI * (1.0 + f32::from(step) / 8.0);
            center + vec2(x, 7.0) + vec2(angle.cos() * 5.6, angle.sin() * 6.4)
        });
        painter.add(Shape::convex_polygon(
            shoulders.collect(),
            color,
            Stroke::NONE,
        ));
    };
    if double {
        person(-5.5, ACCENT);
        person(5.5, GOLD);
    } else {
        person(0.0, GOLD);
    }
    response
}

/// Three hexes: the board of the game.
pub fn board_button(ui: &mut egui::Ui) -> Response {
    let (response, color) = icon_button(ui, 26.0, false);
    let center = response.rect.center();
    for at in [vec2(-4.6, -4.0), vec2(4.6, -4.0), vec2(0.0, 4.0)] {
        let corners = (0..6_u8).map(|corner| {
            let angle = std::f32::consts::FRAC_PI_3 * (f32::from(corner) + 0.5);
            center + at + vec2(angle.cos(), angle.sin()) * 4.3
        });
        ui.painter().add(Shape::convex_polygon(
            corners.collect(),
            color,
            Stroke::NONE,
        ));
    }
    response
}

/// An arrow that folds the start screen down to the advice, or back.
pub fn fold_button(ui: &mut egui::Ui, folded: bool) -> Response {
    let (response, color) = icon_button(ui, 24.0, false);
    let center = response.rect.center();
    let side = if folded { -1.0 } else { 1.0 };
    let points = [
        center + vec2(-5.0, 2.5 * side),
        center + vec2(0.0, -2.5 * side),
        center + vec2(5.0, 2.5 * side),
    ];
    ui.painter().line(points.to_vec(), Stroke::new(2.0, color));
    response
}

/// A drawn cross that turns red under the pointer.
pub fn close_button(ui: &mut egui::Ui) -> Response {
    let (rect, response) = ui.allocate_exact_size(vec2(24.0, 24.0), Sense::click());
    let (fill, color) = if response.hovered() {
        (CLOSE, Color32::WHITE)
    } else {
        (CARD, MUTED)
    };
    let painter = ui.painter();
    painter.rect_filled(rect, 6.0, fill);
    let (center, arm) = (rect.center(), 4.0);
    for side in [-1.0, 1.0] {
        let end = vec2(arm, arm * side);
        painter.line_segment([center - end, center + end], Stroke::new(1.8, color));
    }
    response
}

/// Five-pointed star, drawn because not every font has one.
pub fn paint_star(painter: &Painter, center: Pos2, radius: f32, color: Color32) {
    let point = |step: u8, radius: f32| {
        let angle = f32::from(step) * std::f32::consts::PI / 5.0;
        center + vec2(angle.sin(), -angle.cos()) * radius
    };
    let inner = radius * 0.45;
    let middle = (0..5).map(|tip| point(tip * 2 + 1, inner)).collect();
    painter.add(Shape::convex_polygon(middle, color, Stroke::NONE));
    for tip in 0..5 {
        let corners = vec![
            point(tip * 2 + 9, inner),
            point(tip * 2, radius),
            point(tip * 2 + 1, inner),
        ];
        painter.add(Shape::convex_polygon(corners, color, Stroke::NONE));
    }
}

/// Marks a favourite: gold when it is one.
/// A small arrow: better or worse than in the patch before.
pub fn paint_trend(painter: &Painter, center: Pos2, better: bool) {
    let (up, color) = if better {
        (-1.0, Color32::from_rgb(104, 208, 132))
    } else {
        (1.0, Color32::from_rgb(236, 108, 108))
    };
    let points = vec![
        center + vec2(0.0, 4.0 * up),
        center + vec2(4.5, -3.0 * up),
        center + vec2(-4.5, -3.0 * up),
    ];
    painter.add(egui::Shape::convex_polygon(points, color, Stroke::NONE));
}

pub fn star_button(ui: &mut egui::Ui, on: bool) -> Response {
    let (rect, response) = ui.allocate_exact_size(vec2(22.0, 22.0), Sense::click());
    let color = match (on, response.hovered()) {
        (true, _) => GOLD,
        (false, true) => MUTED,
        (false, false) => LINE,
    };
    paint_star(ui.painter(), rect.center(), 9.0, color);
    response
}

/// Title of a part of a tab.
pub fn heading(ui: &mut egui::Ui, text: &str) {
    ui.add_space(5.0);
    ui.label(RichText::new(text).font(bold(14.5)).color(TEXT));
}

/// A title over a rounded card with what belongs to it.
pub fn section(ui: &mut egui::Ui, title: &str, content: impl FnOnce(&mut egui::Ui)) {
    heading(ui, title);
    let width = card_width(ui);
    egui::Frame::new()
        .fill(CARD)
        .corner_radius(CornerRadius::same(10))
        .inner_margin(egui::Margin::symmetric(12, 7))
        .show(ui, |ui| {
            ui.set_width(width - 24.0);
            ui.spacing_mut().item_spacing.y = 5.0;
            content(ui);
        });
}

/// Like `section`, for lines made with `row`.
pub fn list(ui: &mut egui::Ui, title: &str, rows: impl FnOnce(&mut egui::Ui)) {
    heading(ui, title);
    rows_card(ui, card_width(ui), rows);
}

/// Leaves room for the scroll bar.
fn card_width(ui: &egui::Ui) -> f32 {
    let right = ui.max_rect().right().min(ui.clip_rect().right()) - 10.0;
    (right - ui.cursor().left()).max(200.0)
}

fn rows_card(ui: &mut egui::Ui, width: f32, rows: impl FnOnce(&mut egui::Ui)) {
    egui::Frame::new()
        .fill(CARD)
        .corner_radius(CornerRadius::same(10))
        .show(ui, |ui| {
            ui.set_width(width);
            ui.spacing_mut().item_spacing.y = 0.0;
            rows(ui);
        });
}

/// Paragraphs with a thin line between them.
pub fn paragraphs<'a>(ui: &mut egui::Ui, texts: impl Iterator<Item = &'a str>) {
    for (index, text) in texts.enumerate() {
        if index > 0 {
            ui.separator();
        }
        ui.label(text);
    }
}

/// Clickable card as wide as the window, clear of the scroll bar.
pub fn card(ui: &mut egui::Ui, height: f32, selected: bool) -> Response {
    card_with_gap(ui, height, selected, 10.0)
}

/// Clickable card that ends `gap` points before the right edge.
pub fn card_with_gap(ui: &mut egui::Ui, height: f32, selected: bool, gap: f32) -> Response {
    let right = ui.max_rect().right().min(ui.clip_rect().right()) - gap;
    let width = (right - ui.cursor().left()).max(60.0);
    let (rect, response) = ui.allocate_exact_size(vec2(width, height), Sense::click());
    let fill = if selected {
        CARD_SELECTED
    } else if response.hovered() {
        CARD_HOVER
    } else {
        CARD
    };
    ui.painter().rect_filled(rect, 8.0, fill);
    if selected {
        ui.painter()
            .rect_stroke(rect, 8.0, Stroke::new(1.0, GOLD), StrokeKind::Inside);
    }
    response
}
