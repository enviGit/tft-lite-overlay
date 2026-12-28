//! The pinned comp in a small bar: what to buy, build and take, when to level
//! and where to turn if it does not work out.

use eframe::egui::{
    self, Align, Align2, Button, FontId, Label, Layout, Rect, RichText, Sense, Stroke, StrokeKind,
    pos2, vec2,
};

use super::{
    ACCENT, GOLD, MUTED, View, augments_tab, odds_panel,
    theme::{TEXT, badge, bold, glow, grade_badge},
};
use crate::{
    hints::Hint,
    lang::tr,
    model::Round,
    odds::Calculator,
    suggest::{Opener, buy_list, evaluate, next_components, plan_b},
};

pub const SIZE: egui::Vec2 = vec2(390.0, 216.0);
const LABEL: f32 = 50.0;
const ICON: f32 = 26.0;

#[derive(Default)]
pub struct Output {
    pub expand: bool,
    /// Another comp was picked as the plan.
    pub pick: Option<usize>,
}

fn row(ui: &mut egui::Ui, name: &str, content: impl FnOnce(&mut egui::Ui)) {
    ui.horizontal(|ui| {
        ui.set_min_height(ICON);
        ui.spacing_mut().item_spacing.x = 3.0;
        let (rect, _) = ui.allocate_exact_size(vec2(LABEL, ICON), Sense::hover());
        let at = rect.left_center();
        let font = FontId::proportional(11.5);
        ui.painter()
            .text(at, Align2::LEFT_CENTER, name, font, MUTED);
        content(ui);
    });
}

fn expand_button(ui: &mut egui::Ui) -> bool {
    ui.add(Button::new(tr("Rozwiń", "Expand")).small())
        .clicked()
}

/// The augment choice takes over the bar while it is being followed.
pub fn augments(
    ui: &mut egui::Ui,
    view: &View,
    state: &augments_tab::State,
    cards: [Option<usize>; 3],
    comp: Option<usize>,
) -> Output {
    let mut output = Output::default();
    ui.horizontal(|ui| {
        let title = RichText::new(tr("Augmenty na żywo", "Augments, live"));
        ui.label(title.font(bold(13.5)).color(GOLD));
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            output.expand = expand_button(ui);
        });
    });
    ui.add_space(4.0);
    let best = view.store.best_augment(cards, comp);
    for (slot, card) in cards.into_iter().enumerate() {
        let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), 36.0), Sense::hover());
        let middle = rect.center().y;
        let rating = card.and_then(|index| view.store.rating(index));
        let grade = rating.map(|r| (r.tier, r.grade()));
        grade_badge(ui.painter(), pos2(rect.left() + 17.0, middle), 28.0, grade);
        let augment = card.and_then(|index| view.store.data.augments.get(index));
        if let (Some(augment), Some(icons)) = (augment, view.icons) {
            let center = pos2(rect.left() + 52.0, middle);
            let icon = Rect::from_center_size(center, vec2(28.0, 28.0));
            icons.paint(ui.painter(), &augment.id, icon);
        }
        let name = augment.map_or(tr("nie rozpoznano", "not recognised"), |augment| {
            augments_tab::names(augment).0
        });
        let mut name_rect = rect;
        if let Some(index) = card {
            let best = best == Some(slot);
            if best {
                let frame = Stroke::new(1.5, GOLD);
                ui.painter()
                    .rect_stroke(rect, 5.0, frame, StrokeKind::Inside);
            }
            let mark = augments_tab::paint_mark(ui.painter(), view, rect, comp, index, best);
            name_rect.set_right(mark);
        }
        ui.painter().with_clip_rect(name_rect).text(
            pos2(rect.left() + 74.0, middle),
            Align2::LEFT_CENTER,
            name,
            FontId::proportional(14.0),
            if augment.is_some() { TEXT } else { MUTED },
        );
        glow(ui, rect, state.glow(slot));
    }
    output
}

pub fn show(
    ui: &mut egui::Ui,
    view: &View,
    opener: &Opener,
    calculator: &Calculator,
    selected: usize,
    round: Option<Round>,
    hints: &[Hint],
) -> Output {
    let mut output = Output::default();
    let store = view.store;
    let Some(comp) = store.comps.get(selected) else {
        output.expand = true;
        return output;
    };
    ui.horizontal(|ui| {
        ui.set_min_height(ICON);
        ui.spacing_mut().item_spacing.x = 6.0;
        badge(ui, 22.0, comp.tier);
        if let Some(carry) = &comp.carry {
            view.icon(ui, carry, ICON, false);
        }
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            output.expand = expand_button(ui);
            if let Some(round) = round {
                ui.label(
                    RichText::new(round.to_string())
                        .font(bold(14.0))
                        .color(GOLD),
                );
            }
            ui.with_layout(Layout::left_to_right(Align::Center), |ui| {
                let name = RichText::new(store.comp_name(selected)).font(bold(14.0));
                ui.add(Label::new(name).truncate());
            });
        });
    });

    row(ui, tr("Kup", "Buy"), |ui| {
        let missing = buy_list(store, comp, opener, round);
        if missing.is_empty() {
            ui.label(RichText::new(tr("Masz wszystkich.", "You have them all.")).color(ACCENT));
        }
        for unit in missing.iter().take(10) {
            let icon = view.icon(ui, unit, ICON, false);
            if opener.shop.contains(unit) {
                let frame = Stroke::new(2.5, GOLD);
                ui.painter()
                    .rect_stroke(icon.rect, 4.0, frame, StrokeKind::Inside);
            }
        }
    });
    row(ui, tr("Złóż", "Build"), |ui| {
        let ready = evaluate(store, opener, selected, comp).craft;
        for item in ready.iter().take(4) {
            view.icon(ui, item, ICON, false);
        }
        if ready.is_empty() {
            ui.label(RichText::new("-").color(MUTED));
        }
        ui.add_space(8.0);
        ui.label(
            RichText::new(tr("Bierz", "Take"))
                .font(FontId::proportional(11.5))
                .color(MUTED),
        );
        ui.add_space(4.0);
        for item in next_components(store, comp, opener).iter().take(4) {
            view.icon(ui, item, ICON, false);
        }
    });
    row(ui, tr("Poziom", "Level"), |ui| {
        let plan = comp
            .tempo
            .as_ref()
            .and_then(|id| store.data.tempo.iter().find(|plan| plan.id == *id));
        let Some(line) = plan.and_then(|plan| plan.main_line()) else {
            let text = if comp.style.is_empty() {
                "-"
            } else {
                &comp.style
            };
            ui.label(RichText::new(text).color(MUTED));
            return;
        };
        ui.spacing_mut().item_spacing.x = 9.0;
        let current = round.and_then(|round| line.current(round));
        for (index, step) in line.steps.iter().enumerate() {
            // Conditions such as "(40g+)" are on the tempo tab.
            let start = step.round.split(' ').next().unwrap_or_default();
            let text = RichText::new(format!("{start}: {}", step.level));
            ui.label(match current {
                Some(now) if index == now => text.font(bold(14.0)).color(GOLD),
                Some(now) if index < now => text.small().color(MUTED),
                _ => text.small().color(TEXT),
            });
        }
    });
    let question = calculator
        .question(store, comp, |unit| opener.has(unit))
        .filter(|_| calculator.knows_gold());
    row(ui, "Roll", |ui| {
        let tables = store.data.shop.as_ref();
        let answer = question
            .as_ref()
            .zip(tables)
            .and_then(|(question, tables)| Some((question, calculator.answer(tables, question)?)));
        let Some((question, answer)) = answer else {
            let text = tr("poziom i gold po F10", "level and gold after F10");
            ui.label(RichText::new(text).small().color(MUTED));
            return;
        };
        view.icon(ui, &question.unit, ICON, false);
        ui.spacing_mut().item_spacing.x = 6.0;
        if question.stars > 1 {
            ui.label(RichText::new(format!("{}*", question.stars)).color(MUTED));
        }
        let level_first = odds_panel::better_to_level(&answer);
        let color = |best: bool| if best { GOLD } else { TEXT };
        let now = RichText::new(odds_panel::percent(answer.roll)).font(bold(15.0));
        ui.label(now.color(color(!level_first)));
        // Set apart when a number was typed in.
        let by_hand = calculator.level.is_some() || calculator.gold.is_some();
        let source = if by_hand {
            tr(" (ręcznie)", " (by hand)")
        } else {
            ""
        };
        let about = format!("{} g, lvl {}{source}", question.gold, question.level);
        let about = RichText::new(about).small();
        ui.label(about.color(if by_hand { GOLD } else { MUTED }));
        if let Some((_, chance)) = answer.level_up {
            let next = question.level + 1;
            let text = format!("lvl {next}: {}", odds_panel::percent(chance));
            ui.label(RichText::new(text).small().color(color(level_first)));
        }
    });
    row(ui, "Plan B", |ui| {
        for other in plan_b(store, opener, selected) {
            let Some(comp) = store.comps.get(other.comp) else {
                continue;
            };
            let Some(carry) = &comp.carry else {
                continue;
            };
            let icon = view.icon(ui, carry, ICON, false);
            let tip = other.describe(store);
            if icon
                .on_hover_text(format!("{}\n{tip}", store.comp_name(other.comp)))
                .clicked()
            {
                output.pick = Some(other.comp);
            }
            badge(ui, 16.0, comp.tier);
            ui.add_space(8.0);
        }
    });
    super::hints::line(ui, view, hints);
    output
}
