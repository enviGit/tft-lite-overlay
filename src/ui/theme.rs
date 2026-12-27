//! Colours, fonts and small painted parts. Everything here is a flat shape:
//! no blur, no gradients, no animations.

use std::{path::PathBuf, sync::Arc};

use eframe::egui::{
    self, Align2, Color32, Context, CornerRadius, FontData, FontDefinitions, FontFamily, FontId,
    Painter, Pos2, Rect, Response, RichText, Sense, Shadow, Stroke, StrokeKind, TextStyle, pos2,
    vec2,
};

use crate::model::Tier;

pub const GOLD: Color32 = Color32::from_rgb(214, 178, 104);
pub const ACCENT: Color32 = Color32::from_rgb(86, 200, 216);
pub const TEXT: Color32 = Color32::from_rgb(232, 230, 220);
pub const MUTED: Color32 = Color32::from_rgb(150, 160, 178);
pub const WARN: Color32 = Color32::from_rgb(255, 190, 90);
pub const LINE: Color32 = Color32::from_rgb(52, 62, 84);
pub const EMPTY: Color32 = Color32::from_rgb(44, 52, 72);
const CARD: Color32 = Color32::from_rgb(24, 30, 44);
const CARD_HOVER: Color32 = Color32::from_rgb(34, 43, 62);
const CARD_SELECTED: Color32 = Color32::from_rgb(38, 50, 66);
const DARK: Color32 = Color32::from_rgb(14, 17, 25);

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
        let radius = CornerRadius::same(4);
        visuals.menu_corner_radius = radius;
        let widgets = &mut visuals.widgets;
        widgets.noninteractive.bg_stroke = Stroke::new(1.0, LINE);
        for (widget, fill, line) in [
            (&mut widgets.inactive, CARD, LINE),
            (&mut widgets.hovered, CARD_HOVER, GOLD),
            (&mut widgets.active, CARD_SELECTED, GOLD),
            (&mut widgets.open, CARD_HOVER, GOLD),
        ] {
            widget.bg_fill = fill;
            widget.weak_bg_fill = fill;
            widget.bg_stroke = Stroke::new(1.0, line);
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
        _ => Color32::from_rgb(240, 186, 62),
    }
}

/// Filled square with the tier letter.
pub fn paint_badge(painter: &Painter, center: Pos2, size: f32, tier: Option<Tier>) {
    let rect = Rect::from_center_size(center, vec2(size, size));
    let (fill, text, letter) = match tier {
        Some(tier) => (tier_color(tier), DARK, tier.label()),
        None => (EMPTY, MUTED, "-"),
    };
    painter.rect_filled(rect, 4.0, fill);
    painter.text(
        center,
        Align2::CENTER_CENTER,
        letter,
        bold(size * 0.72),
        text,
    );
}

pub fn badge(ui: &mut egui::Ui, size: f32, tier: Option<Tier>) {
    let (rect, _) = ui.allocate_exact_size(vec2(size, size), Sense::hover());
    paint_badge(ui.painter(), rect.center(), size, tier);
}

/// Tab with a gold underline when selected.
pub fn tab(ui: &mut egui::Ui, text: &str, selected: bool) -> Response {
    let color = if selected { GOLD } else { MUTED };
    let galley = ui
        .painter()
        .layout_no_wrap(text.to_owned(), bold(14.0), color);
    let size = galley.size() + vec2(12.0, 10.0);
    let (rect, response) = ui.allocate_exact_size(size, Sense::click());
    let text_color = if response.hovered() { TEXT } else { color };
    ui.painter()
        .galley_with_override_text_color(rect.min + vec2(6.0, 4.0), galley, text_color);
    if selected {
        ui.painter().line_segment(
            [
                pos2(rect.left() + 6.0, rect.bottom() - 1.0),
                pos2(rect.right() - 6.0, rect.bottom() - 1.0),
            ],
            Stroke::new(2.0, GOLD),
        );
    }
    response
}

/// Section title followed by a thin line.
pub fn heading(ui: &mut egui::Ui, text: &str) {
    ui.add_space(6.0);
    let label = ui.label(RichText::new(text).font(bold(13.5)).color(GOLD));
    let y = label.rect.center().y + 1.0;
    let right = ui.max_rect().right().min(ui.clip_rect().right()) - 12.0;
    if label.rect.right() + 8.0 < right {
        ui.painter().line_segment(
            [pos2(label.rect.right() + 8.0, y), pos2(right, y)],
            Stroke::new(1.0, LINE),
        );
    }
}

/// Clickable card as wide as the window, clear of the scroll bar.
pub fn card(ui: &mut egui::Ui, height: f32, selected: bool) -> Response {
    let right = ui.max_rect().right().min(ui.clip_rect().right()) - 10.0;
    let width = (right - ui.cursor().left()).max(60.0);
    let (rect, response) = ui.allocate_exact_size(vec2(width, height), Sense::click());
    let fill = if selected {
        CARD_SELECTED
    } else if response.hovered() {
        CARD_HOVER
    } else {
        CARD
    };
    ui.painter().rect_filled(rect, 5.0, fill);
    if selected {
        ui.painter()
            .rect_stroke(rect, 5.0, Stroke::new(1.0, GOLD), StrokeKind::Inside);
    }
    response
}
