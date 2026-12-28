//! The calculator: what to look for, with how much gold, and whether to buy a
//! level first.

use eframe::egui::{self, Button, DragValue, RichText, Sense, vec2};

use super::{
    ACCENT, GOLD, MUTED, View, section,
    theme::{EMPTY, TEXT, bold},
};
use crate::{
    lang::tr,
    model::Comp,
    odds::{Answer, Calculator, LEVELS, Question},
    suggest::Opener,
};

pub fn percent(chance: f32) -> String {
    match chance * 100.0 {
        low if low > 0.0 && low < 1.0 => "<1%".into(),
        high if high > 99.0 && high < 100.0 => ">99%".into(),
        other => format!("{other:.0}%"),
    }
}

/// True when buying the level first clearly beats rolling.
pub fn better_to_level(answer: &Answer) -> bool {
    answer
        .level_up
        .is_some_and(|(_, chance)| chance > answer.roll + 0.01)
}

pub fn show(ui: &mut egui::Ui, view: &View, comp: &Comp, opener: &Opener, state: &mut Calculator) {
    let store = view.store;
    let Some(tables) = &store.data.shop else {
        return;
    };
    section(ui, tr("Kalkulator rolowania", "Roll calculator"), |ui| {
        let question = state.question(store, comp, |unit| opener.has(unit));
        // The champions of the comp, a click picks the one to look for.
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing = vec2(3.0, 3.0);
            for unit in &comp.board {
                if store.champion_cost(&unit.name).is_none_or(|cost| cost > 5) {
                    continue;
                }
                let chosen = question.as_ref().is_some_and(|q| q.unit == unit.name);
                if view.pick(ui, &unit.name, 28.0, chosen, true).clicked() && !chosen {
                    state.target = Some(unit.name.clone());
                    state.new_target();
                }
            }
        });

        purse_row(ui, state);
        let Some(question) = question else {
            let text = tr(
                "Wciśnij F10 w grze albo ustaw poziom ręcznie.",
                "Press F10 in the game or set the level by hand.",
            );
            ui.label(RichText::new(text).color(MUTED));
            return;
        };
        goal_row(ui, state, &question);
        if let Some(row) = tables.odds.get(usize::from(question.level) - 1) {
            ui.horizontal(|ui| {
                ui.label(
                    RichText::new(tr("Szanse w sklepie", "Shop odds"))
                        .small()
                        .color(MUTED),
                );
                for (cost, odds) in (1_u8..).zip(row) {
                    let text = RichText::new(format!("{:.0}%", odds * 100.0)).small();
                    ui.label(text.color(super::cost_color(cost)));
                }
            });
        }
        if !state.knows_gold() {
            let text = tr("Wpisz, ile masz golda.", "Type in how much gold you have.");
            ui.label(RichText::new(text).color(MUTED));
            return;
        }
        if let Some(answer) = state.answer(tables, &question) {
            result(ui, store.local(&question.unit), &question, &answer);
        }
    });
}

/// Level and gold, each with its source: the screen, or set by hand.
fn purse_row(ui: &mut egui::Ui, state: &mut Calculator) {
    ui.horizontal(|ui| {
        ui.label(tr("Poziom", "Level"));
        let level = state.level.or(state.screen.level);
        let text = level.map_or("-".to_owned(), |level| level.to_string());
        egui::ComboBox::from_id_salt("odds level")
            .width(48.0)
            .selected_text(text)
            .show_ui(ui, |ui| {
                for other in LEVELS {
                    if ui
                        .selectable_label(level == Some(other), other.to_string())
                        .clicked()
                    {
                        // The one from the screen is no override.
                        state.level = (state.screen.level != Some(other)).then_some(other);
                    }
                }
            });
        let screen = state.screen.level.map(u32::from);
        source(ui, &mut state.level, screen);

        ui.add_space(12.0);
        ui.label(tr("Gold", "Gold"));
        let before = state.gold.or(state.screen.gold).unwrap_or(0);
        let mut gold = before;
        ui.add(DragValue::new(&mut gold).range(0..=300).speed(0.5));
        if gold != before {
            state.gold = (state.screen.gold != Some(gold)).then_some(gold);
        }
        source(ui, &mut state.gold, state.screen.gold);
    });
}

/// Shows where a number comes from, and takes one set by hand back.
fn source<T>(ui: &mut egui::Ui, by_hand: &mut Option<T>, screen: Option<u32>) {
    if by_hand.is_none() {
        if screen.is_some() {
            let text = tr("z ekranu", "from the screen");
            ui.label(RichText::new(text).small().color(MUTED));
        }
        return;
    }
    let (rect, _) = ui.allocate_exact_size(vec2(56.0, 18.0), Sense::hover());
    ui.painter().rect_filled(rect, 4.0, GOLD);
    ui.painter().text(
        rect.center(),
        egui::Align2::CENTER_CENTER,
        tr("ręcznie", "by hand"),
        bold(11.0),
        EMPTY,
    );
    if let Some(screen) = screen {
        let text = format!("{} {screen}", tr("wróć do", "back to"));
        let hint = tr(
            "Wartość odczytana z ekranu",
            "The number read from the screen",
        );
        if ui
            .add(Button::new(text).small())
            .on_hover_text(hint)
            .clicked()
        {
            *by_hand = None;
        }
    }
}

fn goal_row(ui: &mut egui::Ui, state: &mut Calculator, question: &Question) {
    ui.horizontal(|ui| {
        ui.label(tr("Cel", "Goal"));
        for stars in 1..=3_u8 {
            let label = match stars {
                1 => tr("1 kopia", "1 copy").to_owned(),
                _ => format!("{stars}*"),
            };
            if ui
                .selectable_label(question.stars == stars, label)
                .clicked()
            {
                state.stars = Some(stars);
            }
        }
        ui.add_space(12.0);
        ui.label(tr("Masz kopii", "You have"));
        let mut owned = question.owned;
        if ui
            .add(DragValue::new(&mut owned).range(0..=9).speed(0.05))
            .changed()
        {
            state.owned = Some(owned);
        }
        ui.label(tr("inni", "others"))
            .on_hover_text(tr("Kopie u przeciwników", "Copies the opponents hold"));
        ui.add(DragValue::new(&mut state.others).range(0..=30).speed(0.05));
    });
}

fn result(ui: &mut egui::Ui, name: &str, question: &Question, answer: &Answer) {
    let missing = question.missing();
    if missing == 0 {
        ui.label(
            RichText::new(tr("Masz już wszystkie kopie.", "You have all copies.")).color(ACCENT),
        );
        return;
    }
    let level_first = better_to_level(answer);
    let line = |ui: &mut egui::Ui, best: bool, text: String, chance: f32| {
        ui.horizontal(|ui| {
            let color = if best { GOLD } else { TEXT };
            ui.label(RichText::new(percent(chance)).font(bold(20.0)).color(color));
            ui.label(RichText::new(text).color(if best { TEXT } else { MUTED }));
        });
    };
    let rolling = format!(
        "{name} ({} {missing}), {} {}",
        tr("brakuje", "missing"),
        tr("rolując teraz na poziomie", "rolling now at level"),
        question.level
    );
    line(ui, !level_first, rolling, answer.roll);
    if let Some((price, chance)) = answer.level_up {
        let text = format!(
            "{} {} ({price} g), {}",
            tr("najpierw poziom", "level first to"),
            question.level + 1,
            tr("reszta na roll", "the rest on rolls")
        );
        line(ui, level_first, text, chance);
    }
}
