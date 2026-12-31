//! The roll-down trainer: five shop cards, two keys and a clock. Redraws only
//! while the clock runs.

use std::time::Duration;

use eframe::egui::{
    self, Align, Align2, Button, DragValue, FontId, Key, Layout, Rect, RichText, Sense, Stroke,
    StrokeKind, pos2, vec2,
};

use super::{
    GOLD, MUTED, View,
    odds_panel::percent,
    splash::Side,
    theme::{self, ACCENT, CARD, EMPTY, TEXT, WARN, bold, cost_color, section},
};
use crate::{
    lang::tr,
    model::Comp,
    odds::XP_STEP,
    store::Store,
    trainer::{Drill, REROLL, Random, SECONDS, SLOTS, Setup, stars, usual_setup},
};

const TICK: Duration = Duration::from_millis(200);
const LEVELS: std::ops::RangeInclusive<u8> = 4..=10;

#[derive(Default)]
pub struct State {
    /// The comp that the numbers are for.
    comp: String,
    setup: Option<Setup>,
    drill: Option<Drill>,
}

pub fn show(ui: &mut egui::Ui, view: &View, comp: &Comp, state: &mut State) {
    let store = view.store;
    if state.comp != comp.source {
        *state = State {
            comp: comp.source.clone(),
            setup: Some(usual_setup(store, comp)),
            drill: None,
        };
    }
    let (roll, xp) = ui.input(|i| (i.key_pressed(Key::D), i.key_pressed(Key::F)));
    if let Some(drill) = &mut state.drill {
        if roll {
            drill.roll(store);
        }
        if xp {
            drill.buy_xp(store);
        }
        drill.check_end();
        if drill.is_running() {
            ui.ctx().request_repaint_after(TICK);
        }
    }
    match &mut state.drill {
        Some(drill) if drill.is_over() => {
            if result(ui, view, drill) {
                state.drill = None;
            }
        }
        Some(drill) => table(ui, view, drill),
        None => {
            if intro(ui, state) || roll {
                let setup = state.setup.unwrap_or_else(|| usual_setup(store, comp));
                state.drill = Drill::new(store, comp, setup, Random::from_clock());
                if let Some(drill) = &mut state.drill {
                    drill.roll(store);
                    ui.ctx().request_repaint_after(TICK);
                }
            }
        }
    }
}

/// Returns true when the roll-down should start.
fn intro(ui: &mut egui::Ui, state: &mut State) -> bool {
    let mut start = false;
    let title = tr("Trening rolowania", "Practise your roll-down");
    section(ui, title, |ui| {
        ui.label(tr(
            "Sklepy losowane z prawdziwych szans i puli, 30 sekund na zegarze. Kupuj to, czego chce kompozycja, i nie przeroluj niczego.",
            "Shops with the real odds and pool, 30 seconds on the clock. Buy what the comp wants and roll past nothing.",
        ));
        if let Some(setup) = &mut state.setup {
            ui.horizontal(|ui| {
                ui.label(tr("Poziom", "Level"));
                ui.add(DragValue::new(&mut setup.level).range(LEVELS).speed(0.05));
                ui.add_space(12.0);
                ui.label("Gold");
                ui.add(DragValue::new(&mut setup.gold).range(10..=200).speed(0.5));
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    let text = RichText::new(format!("{} (D)", tr("Start", "Start")));
                    let button = Button::new(text.font(bold(14.0)).color(GOLD));
                    start = ui.add_sized(vec2(110.0, 28.0), button).clicked();
                });
            });
        }
        let keys = tr(
            "D roluje, F kupuje XP, klik kupuje postać. Klawisze działają, gdy okno nakładki jest aktywne.",
            "D rolls, F buys XP, a click buys a champion. The keys work while the overlay window is active.",
        );
        ui.label(RichText::new(keys).small().color(MUTED));
    });
    start
}

/// The clock, the shop and what is still missing.
fn table(ui: &mut egui::Ui, view: &View, drill: &mut Drill) {
    let store = view.store;
    let left = SECONDS - drill.time();
    let width = (ui.available_width() - 10.0).max(300.0);
    let (rect, _) = ui.allocate_exact_size(vec2(width, 6.0), Sense::hover());
    ui.painter().rect_filled(rect, 3.0, EMPTY);
    let mut bar = rect;
    bar.set_width(width * left / SECONDS);
    let color = if left < 8.0 { WARN } else { GOLD };
    ui.painter().rect_filled(bar, 3.0, color);

    ui.horizontal(|ui| {
        ui.set_min_height(30.0);
        let big = |text: String| RichText::new(text).font(bold(16.0));
        ui.label(big(format!("{} {}", tr("Poziom", "Level"), drill.level)));
        if let Some(needed) = drill.xp_needed(store) {
            let text = format!("{}/{needed} XP", drill.xp);
            ui.label(RichText::new(text).small().color(MUTED));
        }
        ui.add_space(10.0);
        ui.label(big(format!("{} g", drill.gold)).color(GOLD));
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            ui.add_space(10.0); // clear of the scroll bar, like the cards
            ui.label(big(format!("{left:.0} s")).color(color));
        });
    });

    shop(ui, view, drill, width);
    ui.add_space(4.0);
    ui.horizontal(|ui| {
        let button = |text: String| Button::new(RichText::new(text).font(bold(13.5)));
        let size = vec2((width - 16.0) / 3.0, 30.0);
        let text = format!("{} (D)  {REROLL} g", tr("Roluj", "Roll"));
        let roll = ui.add_enabled_ui(drill.gold >= REROLL, |ui| {
            ui.add_sized(size, button(text)).clicked()
        });
        if roll.inner {
            drill.roll(store);
        }
        let text = format!("XP (F)  {XP_STEP} g");
        let can = drill.gold >= XP_STEP && drill.xp_needed(store).is_some();
        let xp = ui.add_enabled_ui(can, |ui| ui.add_sized(size, button(text)).clicked());
        if xp.inner {
            drill.buy_xp(store);
        }
        let text = tr("Zakończ", "Finish").to_owned();
        if ui.add_sized(size, button(text)).clicked() {
            drill.finish();
        }
    });
    ui.add_space(6.0);
    goals(ui, view, drill);
}

fn shop(ui: &mut egui::Ui, view: &View, drill: &mut Drill, width: f32) {
    let champions = &view.store.data.champions;
    const GAP: f32 = 6.0;
    const NAME: f32 = 20.0;
    let size = vec2(
        (width - GAP * (SLOTS as f32 - 1.0)) / SLOTS as f32,
        62.0 + NAME,
    );
    let mut bought = None;
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = GAP;
        for (slot, champion) in drill.shop.iter().enumerate() {
            let (rect, response) = ui.allocate_exact_size(size, Sense::click());
            let painter = ui.painter();
            painter.rect_filled(rect, 8.0, CARD);
            let Some(champion) = champion.and_then(|index| champions.get(index)) else {
                continue;
            };
            let picture = rect.with_max_y(rect.bottom() - NAME);
            if !view.splash(painter, picture, &champion.name, Side::Full, 1.0) {
                let icon = Rect::from_center_size(picture.center(), vec2(40.0, 40.0));
                view.paint(painter, &champion.name, icon);
            }
            let color = cost_color(champion.cost);
            let bar = rect.with_min_y(picture.bottom());
            painter.rect_filled(bar, 5.0, color.gamma_multiply(0.45));
            let middle = bar.center().y;
            let clipped = painter.with_clip_rect(bar.with_max_x(bar.right() - 16.0));
            clipped.text(
                pos2(bar.left() + 6.0, middle),
                Align2::LEFT_CENTER,
                &champion.name,
                bold(12.0),
                TEXT,
            );
            painter.text(
                pos2(bar.right() - 6.0, middle),
                Align2::RIGHT_CENTER,
                champion.cost,
                bold(12.0),
                TEXT,
            );
            let poor = drill.gold < u32::from(champion.cost);
            let line = if response.hovered() && !poor {
                Stroke::new(2.0, TEXT)
            } else {
                Stroke::new(1.5, color)
            };
            painter.rect_stroke(rect, 8.0, line, StrokeKind::Inside);
            if poor {
                painter.rect_filled(rect, 8.0, egui::Color32::from_black_alpha(140));
            }
            // On the press, like in the game: a release may come too late.
            let pressed =
                response.is_pointer_button_down_on() && ui.input(|i| i.pointer.primary_pressed());
            if pressed {
                bought = Some(slot);
            }
        }
    });
    if let Some(slot) = bought {
        drill.buy(slot);
    }
}

/// The champions of the comp with the copies so far.
fn goals(ui: &mut egui::Ui, view: &View, drill: &Drill) {
    let champions = &view.store.data.champions;
    section(ui, tr("Kompozycja", "The comp"), |ui| {
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing = vec2(6.0, 6.0);
            for goal in &drill.goals {
                let Some(champion) = champions.get(goal.champion) else {
                    continue;
                };
                let owned = drill.owned.get(&goal.champion).copied().unwrap_or(0);
                let (rect, _) = ui.allocate_exact_size(vec2(42.0, 54.0), Sense::hover());
                let icon = Rect::from_min_size(rect.min + vec2(3.0, 0.0), vec2(36.0, 36.0));
                view.paint(ui.painter(), &champion.name, icon);
                theme::cost_frame(ui.painter(), icon, 1.5, champion.cost);
                let done = owned >= goal.wanted;
                if owned == 0 {
                    let shade = egui::Color32::from_black_alpha(130);
                    ui.painter().rect_filled(icon, 4.0, shade);
                }
                let text = format!("{owned}/{}", goal.wanted);
                let color = if done { ACCENT } else { MUTED };
                let at = pos2(rect.center().x, rect.bottom() - 8.0);
                let font = FontId::proportional(12.0);
                ui.painter()
                    .text(at, Align2::CENTER_CENTER, text, font, color);
            }
        });
    });
}

/// Returns true for another try.
fn result(ui: &mut egui::Ui, view: &View, drill: &Drill) -> bool {
    let store: &Store = view.store;
    let mut again = false;
    let target = &drill.target;
    let name = format!("{} {}*", store.local(&target.unit), target.stars);
    let verdict = drill.verdict(store);
    let (title, color) = match verdict {
        Some((true, _)) => (format!("{}: {name}", tr("Trafione", "Hit")), ACCENT),
        _ => (format!("{}: {name}", tr("Bez trafienia", "Missed")), WARN),
    };
    let width = (ui.available_width() - 10.0).max(300.0);
    let (rect, _) = ui.allocate_exact_size(vec2(width, 72.0), Sense::hover());
    ui.painter().rect_filled(rect, 8.0, CARD);
    let art = rect.with_min_x(rect.left() + width * 0.5);
    view.splash(ui.painter(), art, &target.unit, Side::Right, 0.9);
    let at = pos2(rect.left() + 14.0, rect.center().y);
    let up = at - vec2(0.0, 11.0);
    ui.painter()
        .text(up, Align2::LEFT_CENTER, title, bold(18.0), color);
    if let Some((_, chance)) = verdict {
        let text = format!(
            "{} {}",
            percent(chance),
            tr(
                "szans z tym goldem, bez przegapiania i bez innych zakupów",
                "chance with this gold, missing nothing and buying nothing else"
            )
        );
        let font = FontId::proportional(12.0);
        ui.painter()
            .text(at + vec2(0.0, 13.0), Align2::LEFT_CENTER, text, font, TEXT);
    }

    theme::list(ui, tr("Jak poszło", "How it went"), |ui| {
        let note = tr("przerolowane mimo golda", "rolled past with gold in hand");
        let missed = drill.missed_copies();
        let title = format!("{}: {missed}", tr("Przegapione", "Missed copies"));
        theme::row(ui, true, &title, note, |ui| {
            for (champion, copies) in drill.missed.iter().take(7) {
                if let Some(champion) = store.data.champions.get(*champion) {
                    ui.label(RichText::new(format!("x{copies}")).small().color(MUTED));
                    view.icon(ui, &champion.name, 26.0, false);
                }
            }
        });
        let value = |ui: &mut egui::Ui, text: String| {
            ui.label(RichText::new(text).font(bold(14.0)));
        };
        let title = tr("Zakupy spoza kompozycji", "Bought outside the comp");
        theme::row(ui, false, title, "", |ui| {
            value(ui, drill.wrong.to_string());
        });
        let title = tr("Rolki", "Rolls");
        theme::row(ui, false, title, "", |ui| {
            let pace = drill.time() / drill.rolls.max(1) as f32;
            let text = tr("s na rolkę", "s each");
            value(ui, format!("{}  ({pace:.1} {text})", drill.rolls));
        });
        let upgraded = drill.goals.iter().filter(|goal| {
            let owned = drill.owned.get(&goal.champion).copied().unwrap_or(0);
            stars(owned) > stars(goal.start) && stars(owned) >= 2
        });
        let title = tr("Ulepszone postacie", "Upgraded champions");
        let upgraded: Vec<_> = upgraded
            .filter_map(|goal| store.data.champions.get(goal.champion))
            .collect();
        theme::row(ui, false, title, "", |ui| {
            for champion in &upgraded {
                view.icon(ui, &champion.name, 26.0, false);
            }
            if upgraded.is_empty() {
                value(ui, tr("brak", "none").to_owned());
            }
        });
    });
    ui.add_space(8.0);
    let text = RichText::new(tr("Jeszcze raz", "Again")).font(bold(14.0));
    if ui
        .add_sized(vec2(130.0, 30.0), Button::new(text.color(GOLD)))
        .clicked()
    {
        again = true;
    }
    again
}
