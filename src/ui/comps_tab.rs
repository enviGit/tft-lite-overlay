//! All comps in one list: those that fit what is held first, then by rating.

use eframe::egui::{self, Align, Label, Layout, Rect, RichText, Sense, UiBuilder, vec2};

use super::{
    ACCENT, GOLD, MUTED, View, badge, card,
    splash::Side,
    theme::{bold, paint_star, paint_trend},
};
use crate::{
    lang::tr,
    suggest::{Opener, suggest},
};

const ROW: f32 = 40.0;
/// Width of the picture of the carry.
const ART: f32 = 78.0;

/// Returns the comp that was clicked.
pub fn show(ui: &mut egui::Ui, view: &View, opener: &Opener, plan: Option<usize>) -> Option<usize> {
    let store = view.store;
    let fitting: Vec<usize> = suggest(store, opener).iter().map(|s| s.comp).collect();
    let leads: Vec<usize> = fitting.iter().map(|comp| store.lead(*comp)).collect();
    let mut others = store.comp_order();
    others.retain(|comp| !leads.contains(comp));
    let mut picked = None;
    let first = tr("Pasują do tego, co masz", "They fit what you have");
    let rest = if fitting.is_empty() {
        tr("Od najlepiej ocenianych", "Best rated first")
    } else {
        tr("Pozostałe", "The rest")
    };
    for (title, comps) in [(first, fitting), (rest, others)] {
        if comps.is_empty() {
            continue;
        }
        ui.label(RichText::new(title).small().color(MUTED));
        for index in comps {
            let current = plan.is_some_and(|plan| store.lead(plan) == store.lead(index));
            if row(ui, view, opener, index, current) {
                picked = Some(index);
            }
        }
        ui.add_space(6.0);
    }
    picked
}

fn row(ui: &mut egui::Ui, view: &View, opener: &Opener, index: usize, current: bool) -> bool {
    let store = view.store;
    let Some(comp) = store.comps.get(index) else {
        return false;
    };
    let row = card(ui, ROW, current);
    let mut clicked = row.clicked();
    // Only what is in sight is worth drawing.
    if !ui.is_rect_visible(row.rect) {
        return clicked;
    }
    let mut rect = row.rect.shrink2(vec2(10.0, 0.0));
    let strip = row.rect.with_max_x(row.rect.left() + ART);
    let carry = comp.carry.as_ref();
    let painted = carry.is_some_and(|carry| {
        view.splash(ui.painter(), strip, carry, Side::Left, 0.95)
    });
    if let Some(carry) = carry.filter(|_| !painted) {
        let icon = Rect::from_center_size(strip.center(), vec2(28.0, 28.0));
        view.paint(ui.painter(), carry, icon);
    }
    rect.set_left(strip.right());
    let content = UiBuilder::new()
        .max_rect(rect)
        .layout(Layout::right_to_left(Align::Center));
    let ui = &mut ui.new_child(content);
    ui.spacing_mut().item_spacing.x = 3.0;
    for unit in comp.board.iter().rev() {
        let have = opener.has(&unit.name);
        clicked |= view.icon(ui, &unit.name, 24.0, have).clicked();
    }
    ui.add_space(6.0);
    if let Some(stat) = store.comp_stat(index) {
        let text = RichText::new(format!("{:.2}", stat.average));
        let place = tr("Średnie miejsce", "Average placement");
        ui.label(text.small().color(MUTED)).on_hover_text(place);
    }
    if let Some((better, text)) = store.comp_trend(index) {
        let (rect, response) = ui.allocate_exact_size(vec2(10.0, 12.0), Sense::hover());
        paint_trend(ui.painter(), rect.center(), better);
        response.on_hover_text(text);
    }
    ui.with_layout(Layout::left_to_right(Align::Center), |ui| {
        ui.spacing_mut().item_spacing.x = 7.0;
        badge(ui, 20.0, comp.tier);
        if store.is_favourite(index) {
            let (rect, _) = ui.allocate_exact_size(vec2(12.0, 12.0), Sense::hover());
            paint_star(ui.painter(), rect.center(), 6.0, GOLD);
        }
        let name = RichText::new(store.comp_name(index)).font(bold(13.5));
        let name = if current { name.color(ACCENT) } else { name };
        ui.add(Label::new(name).truncate());
    });
    clicked
}
