//! The start screen: what to do right now. Before there is a plan it helps to
//! choose one, during an augment choice it shows only the cards.

use eframe::egui::{
    self, Align, Align2, FontId, Label, Layout, Rect, RichText, Sense, Stroke, StrokeKind,
    UiBuilder, pos2, vec2,
};

use super::{
    ACCENT, GOLD, MUTED, Tab, View, augments_tab, badge, hints,
    odds_panel::percent,
    start_tab::{check_mark, explain, item_row},
    theme::{self, CARD, EMPTY, TEXT, bold, card_with_gap, glow, grade_badge},
};
use crate::{
    coach::{self, Advice},
    hints::Hint,
    lang::tr,
    model::{Comp, Round},
    odds::Calculator,
    suggest::{Opener, Reason, Suggestion, Why, buy_list, next_components, plan_b, suggest},
};

const ICON: f32 = 28.0;
/// Comps to choose from; the full list is one click away.
const CHOICES: usize = 3;
/// Lines of advice under the first one.
const MORE: usize = 3;
const LABEL: f32 = 54.0;

/// What the last scan and the player's clicks say about the game.
pub struct Game<'a> {
    pub opener: &'a mut Opener,
    pub calculator: &'a Calculator,
    pub augments: &'a augments_tab::State,
    /// None while the last scan is out of date: then there is no advice.
    pub round: Option<Round>,
    /// The last round that was read, however old.
    pub stage: Option<Round>,
    pub hints: &'a [Hint],
}

#[derive(Default)]
pub struct Output {
    /// This comp is the plan now.
    pub pick: Option<usize>,
    /// Choose again.
    pub forget: bool,
    /// Another page was asked for.
    pub open: Option<Tab>,
}

/// `folded` leaves only the advice.
pub fn show(
    ui: &mut egui::Ui,
    view: &View,
    game: Game,
    plan: Option<usize>,
    folded: bool,
) -> Output {
    let plan = plan.and_then(|index| Some((index, view.store.comps.get(index)?)));
    match (game.augments.scanned, plan) {
        (Some(cards), plan) if game.augments.live => {
            augments(ui, view, game.augments, cards, plan.map(|(index, _)| index));
            Output::default()
        }
        (_, Some((index, comp))) => playing(ui, view, game, index, comp, folded),
        (_, None) => choosing(ui, view, game),
    }
}

fn small(text: &str) -> RichText {
    RichText::new(text).small().color(MUTED)
}

// ---------------------------------------------------------------- no plan yet

fn choosing(ui: &mut egui::Ui, view: &View, game: Game) -> Output {
    let mut output = Output::default();
    let store = view.store;
    let key = store.settings.keys.state.label();
    let before = tr(
        "Kliknij, co wypadło, albo wciśnij",
        "Click what dropped, or press",
    );
    ui.label(small(&format!("{before} {key}.")));
    item_row(ui, view, game.opener, 32.0, |item, held| {
        item.is_component() || (held && item.kind().is_some())
    });
    ui.add_space(6.0);

    let found = suggest(store, game.opener);
    let title = if found.is_empty() {
        tr("Najmocniejsze teraz", "Strongest right now")
    } else {
        tr("Najlepiej pasują", "Your best options")
    };
    ui.label(RichText::new(title).font(bold(14.5)));
    if found.is_empty() {
        for index in store.comp_order().into_iter().take(CHOICES) {
            let Some(comp) = store.comps.get(index) else {
                continue;
            };
            let average = store.comp_stat(index).map(|stat| {
                let place = tr("średnie miejsce", "average placement");
                format!("{place} {:.2}", stat.average)
            });
            let units: Vec<&str> = comp.board.iter().map(|unit| unit.name.as_str()).collect();
            let about = average.unwrap_or_else(|| comp.style.clone());
            if choice(ui, view, index, &about, &units[..units.len().min(3)], &[]) {
                output.pick = Some(index);
            }
        }
    }
    for suggestion in found.iter().take(CHOICES) {
        let (have, buy) = (&suggestion.units, &suggestion.buy);
        let ready = suggestion.craft.iter().chain(have).map(String::as_str);
        let ready: Vec<&str> = ready.take(3 - buy.len().min(2)).collect();
        let buy: Vec<&str> = buy.iter().take(2).map(String::as_str).collect();
        if choice(
            ui,
            view,
            suggestion.comp,
            &why(view, suggestion),
            &ready,
            &buy,
        ) {
            output.pick = Some(suggestion.comp);
        }
    }
    ui.add_space(2.0);
    ui.horizontal(|ui| {
        if ui.button(tr("Wszystkie kompozycje", "All comps")).clicked() {
            output.open = Some(Tab::Comps);
        }
        let more = tr("Dodaj postacie i itemy", "Add champions and items");
        if ui.button(more).clicked() {
            output.open = Some(Tab::Held);
        }
    });
    output
}

/// The strongest reason for a comp in a few words.
fn why(view: &View, suggestion: &Suggestion) -> String {
    if let Some(reason) = suggestion.reasons.first() {
        return short(view, reason);
    }
    let count = |number: usize, text: &str| (number > 0).then(|| format!("{text}: {number}"));
    let parts = [
        count(
            suggestion.craft.len(),
            tr("itemy do złożenia", "items ready"),
        ),
        count(
            suggestion.units.len(),
            tr("masz postaci", "champions you have"),
        ),
        count(suggestion.buy.len(), tr("w sklepie", "in the shop")),
    ];
    let parts: Vec<String> = parts.into_iter().flatten().collect();
    if parts.is_empty() {
        tr(
            "dobry początek z tych komponentów",
            "a good start from these components",
        )
        .into()
    } else {
        parts.join(", ")
    }
}

/// Like `explain`, for a line that has little room.
fn short(view: &View, reason: &Reason) -> String {
    let store = view.store;
    let target = match &reason.why {
        Why::Guide { unit }
        | Why::Stats { unit, .. }
        | Why::Copy { unit }
        | Why::Reroll { unit } => unit,
        Why::Trait { name } => name,
        Why::Encounter { .. } => return explain(store, reason),
    };
    let to = tr("dla:", "for");
    format!("{} {to} {}", store.local(&reason.item), store.local(target))
}

/// A comp to choose: who carries it, why, and what is already there.
fn choice(
    ui: &mut egui::Ui,
    view: &View,
    index: usize,
    about: &str,
    ready: &[&str],
    buy: &[&str],
) -> bool {
    let store = view.store;
    let Some(comp) = store.comps.get(index) else {
        return false;
    };
    let row = card_with_gap(ui, 54.0, false, 0.0);
    let mut clicked = row.clicked();
    let rect = row.rect.shrink2(vec2(9.0, 7.0));
    let content = UiBuilder::new()
        .max_rect(rect)
        .layout(Layout::right_to_left(Align::Center));
    let ui = &mut ui.new_child(content);
    ui.spacing_mut().item_spacing.x = 3.0;
    for name in buy {
        let icon = view.icon(ui, name, 26.0, false);
        frame(ui, icon.rect, GOLD);
        clicked |= icon.clicked();
    }
    for name in ready.iter().rev() {
        clicked |= view.icon(ui, name, 26.0, false).clicked();
    }
    ui.add_space(4.0);
    ui.with_layout(Layout::left_to_right(Align::Center), |ui| {
        ui.spacing_mut().item_spacing.x = 8.0;
        if let Some(carry) = &comp.carry {
            clicked |= view.icon(ui, carry, 38.0, false).clicked();
        }
        badge(ui, 20.0, comp.tier);
        ui.vertical(|ui| {
            ui.add_space(3.0);
            ui.spacing_mut().item_spacing.y = 1.0;
            let name = RichText::new(store.comp_name(index)).font(bold(13.5));
            ui.add(Label::new(name).truncate());
            ui.add(Label::new(small(about)).truncate())
                .on_hover_text(about);
        });
    });
    clicked
}

fn frame(ui: &egui::Ui, rect: Rect, color: egui::Color32) {
    let line = Stroke::new(2.0, color);
    ui.painter()
        .rect_stroke(rect, 4.0, line, StrokeKind::Inside);
}

// --------------------------------------------------------------- with a plan

fn playing(
    ui: &mut egui::Ui,
    view: &View,
    game: Game,
    index: usize,
    comp: &Comp,
    folded: bool,
) -> Output {
    let mut output = Output::default();
    let store = view.store;
    if !folded {
        ui.horizontal(|ui| {
            ui.set_min_height(26.0);
            badge(ui, 20.0, comp.tier);
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if ui.button(tr("Zmień", "Change")).clicked() {
                    output.forget = true;
                }
                if ui.button(tr("Poradnik", "Guide")).clicked() {
                    output.open = Some(Tab::Board);
                }
                ui.with_layout(Layout::left_to_right(Align::Center), |ui| {
                    let name = RichText::new(store.comp_name(index)).font(bold(15.0));
                    ui.add(Label::new(name).truncate());
                });
            });
        });
    }

    let advice = match game.round {
        Some(round) => coach::advise(
            store,
            index,
            game.opener,
            game.calculator,
            Some(round),
            game.hints,
        ),
        None => Vec::new(),
    };
    let lines: Vec<Line> = advice
        .iter()
        .map(|advice| say(view, advice, game.round))
        .collect();
    match lines.split_first() {
        Some((first, rest)) => {
            headline(ui, view, first);
            for line in rest.iter().take(MORE) {
                advice_row(ui, view, line);
            }
        }
        None => headline(ui, view, &quiet(view, game.round)),
    }
    if folded {
        return output;
    }

    ui.add_space(6.0);
    champions(ui, view, game.opener, comp, game.stage);
    row(ui, tr("Bierz", "Take"), |ui| {
        let next = next_components(store, comp, game.opener);
        if next.is_empty() {
            ui.label(small(tr("masz wszystkie", "you have them all")));
        }
        for item in next.iter().take(6) {
            view.icon(ui, item, ICON, false);
        }
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            if ui.button(tr("Popraw odczyt", "What I have")).clicked() {
                output.open = Some(Tab::Held);
            }
        });
    });
    row(ui, tr("Poziom", "Level"), |ui| {
        levels(ui, view, comp, game.stage)
    });
    row(ui, "Plan B", |ui| {
        for other in plan_b(store, game.opener, index) {
            let Some((comp, carry)) = store
                .comps
                .get(other.comp)
                .and_then(|comp| Some((comp, comp.carry.as_ref()?)))
            else {
                continue;
            };
            let tip = format!("{}\n{}", store.comp_name(other.comp), other.describe(store));
            let icon = view.icon(ui, carry, ICON, false);
            if icon.on_hover_text(tip).clicked() {
                output.pick = Some(other.comp);
            }
            badge(ui, 16.0, comp.tier);
            ui.add_space(8.0);
        }
    });
    output
}

fn row(ui: &mut egui::Ui, name: &str, content: impl FnOnce(&mut egui::Ui)) {
    ui.horizontal(|ui| {
        ui.set_min_height(ICON);
        ui.spacing_mut().item_spacing.x = 3.0;
        let (rect, _) = ui.allocate_exact_size(vec2(LABEL, ICON), Sense::hover());
        let font = FontId::proportional(11.5);
        let at = rect.left_center();
        ui.painter()
            .text(at, Align2::LEFT_CENTER, name, font, MUTED);
        content(ui);
    });
}

/// The champions of the plan. On stages 1 and 2 these are the early ones. A
/// click corrects what the scan got wrong.
fn champions(
    ui: &mut egui::Ui,
    view: &View,
    opener: &mut Opener,
    comp: &Comp,
    round: Option<Round>,
) {
    let early = round.is_some_and(|round| round.stage <= 2) && !comp.early.is_empty();
    let missing = buy_list(view.store, comp, opener, round);
    let mut names: Vec<String> = if early {
        comp.early.iter().map(|unit| unit.name.clone()).collect()
    } else {
        comp.board.iter().map(|unit| unit.name.clone()).collect()
    };
    let mut seen = std::collections::BTreeSet::new();
    names.retain(|name| seen.insert(name.clone()));
    names.sort_by_key(|name| view.store.champion_cost(name));
    let title = if early {
        tr("Skład na początek", "Early board")
    } else {
        tr("Skład końcowy", "Final board")
    };
    let count = format!("{title}  {}/{}", names.len() - missing.len(), names.len());
    ui.label(small(&count));
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing = vec2(4.0, 4.0);
        for name in &names {
            let icon = view.icon(ui, name, 36.0, false);
            let rect = icon.rect;
            if !missing.contains(name) {
                check_mark(ui.painter(), rect);
            } else if opener.shop.contains(name) {
                frame(ui, rect, GOLD);
            } else if !icon.hovered() {
                let shade = egui::Color32::from_black_alpha(130);
                ui.painter().rect_filled(rect, 4.0, shade);
            }
            if icon.clicked() {
                opener.toggle(name);
            }
        }
    });
}

fn levels(ui: &mut egui::Ui, view: &View, comp: &Comp, round: Option<Round>) {
    let line = coach::tempo(view.store, comp).and_then(|plan| plan.main_line());
    let Some(line) = line else {
        let text = if comp.style.is_empty() {
            "-"
        } else {
            &comp.style
        };
        ui.label(small(text));
        return;
    };
    ui.spacing_mut().item_spacing.x = 10.0;
    let current = round.and_then(|round| line.current(round));
    for (index, step) in line.steps.iter().enumerate() {
        // Conditions such as "(40g+)" are in the guide.
        let start = step.round.split(' ').next().unwrap_or_default();
        let text = RichText::new(format!("{start}: {}", step.level));
        ui.label(match current {
            Some(now) if index == now => text.font(bold(14.0)).color(GOLD),
            Some(now) if index < now => text.small().color(MUTED),
            _ => text.small().color(TEXT),
        });
    }
}

// -------------------------------------------------------------------- advice

/// A picture in front of the advice.
enum Mark {
    /// A champion or an item.
    Icon(String),
    /// A number or a sign on a gold coin.
    Coin(String),
}

struct Line {
    mark: Mark,
    title: String,
    detail: String,
    /// More champions or items it is about.
    also: Vec<String>,
}

/// With nothing to say, says why.
fn quiet(view: &View, round: Option<Round>) -> Line {
    let key = view.store.settings.keys.state.label();
    let (title, detail) = if round.is_none() {
        (
            format!("{} {key}", tr("Wciśnij w grze", "In the game, press")),
            tr(
                "Odczytam sklep, itemy, poziom i gold.",
                "It reads the shop, items, level and gold.",
            ),
        )
    } else {
        (
            tr("Nic pilnego", "Nothing urgent").to_owned(),
            tr(
                "Poziom i ekonomia zgodne z planem.",
                "Your level and gold are on plan.",
            ),
        )
    };
    Line {
        mark: Mark::Coin(if round.is_none() {
            key.into()
        } else {
            "OK".into()
        }),
        title,
        detail: detail.into(),
        also: Vec::new(),
    }
}

fn say(view: &View, advice: &Advice, round: Option<Round>) -> Line {
    let store = view.store;
    let coin = Mark::Coin;
    match advice {
        Advice::Hint(hint) => {
            let (champion, title, detail) = hints::words(view, hint);
            Line {
                mark: Mark::Icon(champion.into()),
                title,
                detail,
                also: hints::buy(hint).to_vec(),
            }
        }
        Advice::Buy(units) => {
            let names: Vec<&str> = units.iter().map(|unit| store.local(unit)).collect();
            Line {
                mark: Mark::Icon(units[0].clone()),
                title: format!("{} {}", tr("Kup:", "Buy"), names.join(", ")),
                detail: tr("Są teraz w sklepie.", "In the shop now.").into(),
                also: units[1..].to_vec(),
            }
        }
        Advice::Build { item, holder } => Line {
            mark: Mark::Icon(item.clone()),
            title: format!("{} {}", tr("Złóż:", "Build"), store.local(item)),
            detail: holder.as_ref().map_or(String::new(), |unit| {
                format!("{} {}", tr("dla:", "for"), store.local(unit))
            }),
            also: holder.iter().cloned().collect(),
        },
        Advice::Level { to, price, missing } if *missing == 0 => Line {
            mark: coin(to.to_string()),
            title: format!("{} {to}", tr("Wbij poziom", "Level up to")),
            detail: {
                let round = round.map_or(String::new(), |round| round.to_string());
                let plan = tr("tak mówi plan na", "the plan for");
                format!("{price} g, {plan} {round}")
            },
            also: Vec::new(),
        },
        Advice::Level { to, missing, .. } => Line {
            mark: coin(to.to_string()),
            title: format!("{} {to}", tr("Zbieraj na poziom", "Save for level")),
            detail: format!("{} {missing} g", tr("brakuje", "short by")),
            also: Vec::new(),
        },
        Advice::Roll {
            unit,
            stars,
            chance,
            spend,
            keep,
        } => Line {
            mark: Mark::Icon(unit.clone()),
            title: {
                let goal = if *stars > 1 {
                    format!(" {stars}*")
                } else {
                    String::new()
                };
                format!("{} {}{goal}", tr("Roluj:", "Roll for"), store.local(unit))
            },
            detail: {
                let with = if *keep > 0 {
                    let above = tr("g ponad", "g above");
                    format!("{} {spend} {above} {keep}", tr("za", "with the"))
                } else {
                    format!("{} {spend} g", tr("za", "with"))
                };
                format!("{} {} {with}", percent(*chance), tr("szans", "chance"))
            },
            also: Vec::new(),
        },
        Advice::Save { missing } => Line {
            mark: coin("50".into()),
            title: tr("Oszczędzaj do 50 g", "Save up to 50 g").into(),
            detail: {
                let more = tr("Pełne odsetki za", "Full interest in");
                format!("{more} {missing} g")
            },
            also: Vec::new(),
        },
    }
}

fn paint_mark(ui: &egui::Ui, view: &View, mark: &Mark, rect: Rect) {
    match mark {
        Mark::Icon(name) => view.paint(ui.painter(), name, rect),
        Mark::Coin(text) => {
            let radius = rect.height() / 2.0;
            ui.painter().circle_filled(rect.center(), radius, GOLD);
            let size = if text.len() > 2 { 0.62 } else { 0.95 };
            ui.painter().text(
                rect.center(),
                Align2::CENTER_CENTER,
                text,
                bold(radius * size),
                EMPTY,
            );
        }
    }
}

/// Icons from the right edge inwards. Returns where they start.
fn paint_also(ui: &egui::Ui, view: &View, names: &[String], rect: Rect, size: f32) -> f32 {
    let mut right = rect.right() - 8.0;
    for name in names.iter().take(3).rev() {
        let center = pos2(right - size / 2.0, rect.center().y);
        view.paint(
            ui.painter(),
            name,
            Rect::from_center_size(center, vec2(size, size)),
        );
        right -= size + 4.0;
    }
    right
}

/// The one thing to do first, large enough to read at a glance.
fn headline(ui: &mut egui::Ui, view: &View, line: &Line) {
    let size = vec2(ui.available_width(), 62.0);
    let (rect, response) = ui.allocate_exact_size(size, Sense::hover());
    ui.painter().rect_filled(rect, 8.0, CARD);
    frame(ui, rect, GOLD.gamma_multiply(0.7));
    let icon = Rect::from_center_size(pos2(rect.left() + 32.0, rect.center().y), vec2(44.0, 44.0));
    paint_mark(ui, view, &line.mark, icon);
    let right = paint_also(ui, view, &line.also, rect, 34.0);
    let text = ui.painter().with_clip_rect(rect.with_max_x(right));
    let at = pos2(rect.left() + 64.0, rect.center().y);
    let up = at - vec2(0.0, 10.0);
    // Long names get smaller letters before they are cut off.
    let room = right - at.x;
    let wide = |size: f32| {
        let galley = text.layout_no_wrap(line.title.clone(), bold(size), TEXT);
        galley.size().x > room
    };
    let font = if wide(17.0) { 14.0 } else { 17.0 };
    text.text(up, Align2::LEFT_CENTER, &line.title, bold(font), TEXT);
    let down = at + vec2(0.0, 12.0);
    let font = FontId::proportional(12.5);
    text.text(down, Align2::LEFT_CENTER, &line.detail, font, MUTED);
    response.on_hover_text(format!("{}\n{}", line.title, line.detail));
}

/// Everything else, one line each.
fn advice_row(ui: &mut egui::Ui, view: &View, line: &Line) {
    let size = vec2(ui.available_width(), 28.0);
    let (rect, response) = ui.allocate_exact_size(size, Sense::hover());
    let middle = rect.center().y;
    let icon = Rect::from_center_size(pos2(rect.left() + 32.0, middle), vec2(24.0, 24.0));
    paint_mark(ui, view, &line.mark, icon);
    let right = paint_also(ui, view, &line.also, rect, 22.0);
    let text = ui.painter().with_clip_rect(rect.with_max_x(right));
    let at = pos2(rect.left() + 64.0, middle);
    let title = text.text(at, Align2::LEFT_CENTER, &line.title, bold(13.0), TEXT);
    text.text(
        pos2(title.right() + 8.0, middle),
        Align2::LEFT_CENTER,
        &line.detail,
        FontId::proportional(11.5),
        MUTED,
    );
    response.on_hover_text(format!("{}\n{}", line.title, line.detail));
}

// ------------------------------------------------------------------ augments

/// The three cards on offer. Follows rerolls until the choice closes.
fn augments(
    ui: &mut egui::Ui,
    view: &View,
    state: &augments_tab::State,
    cards: [Option<usize>; 3],
    comp: Option<usize>,
) {
    let title = RichText::new(tr("Wybierz augment", "Pick an augment"));
    ui.label(title.font(bold(15.0)));
    let best = view.store.best_augment(cards, comp);
    for (slot, card) in cards.into_iter().enumerate() {
        let size = vec2(ui.available_width(), 46.0);
        let (rect, _) = ui.allocate_exact_size(size, Sense::hover());
        ui.painter().rect_filled(rect, 8.0, CARD);
        let middle = rect.center().y;
        let rating = card.and_then(|index| view.store.rating(index));
        let grade = rating.map(|r| (r.tier, r.grade()));
        grade_badge(ui.painter(), pos2(rect.left() + 25.0, middle), 32.0, grade);
        let augment = card.and_then(|index| view.store.data.augments.get(index));
        if let (Some(augment), Some(icons)) = (augment, view.icons) {
            let center = pos2(rect.left() + 64.0, middle);
            let icon = Rect::from_center_size(center, vec2(32.0, 32.0));
            icons.paint(ui.painter(), &augment.id, icon);
        }
        let name = augment.map_or(tr("nie rozpoznano", "not recognised"), |augment| {
            augments_tab::names(augment).0
        });
        let mut room = rect;
        if let Some(index) = card {
            let best = best == Some(slot);
            if best {
                frame(ui, rect, GOLD);
            }
            let mark = augments_tab::paint_mark(ui.painter(), view, rect, comp, index, best);
            room.set_right(mark);
        }
        let color = if augment.is_some() { TEXT } else { MUTED };
        ui.painter().with_clip_rect(room).text(
            pos2(rect.left() + 88.0, middle),
            Align2::LEFT_CENTER,
            name,
            theme::bold(14.0),
            color,
        );
        glow(ui, rect, state.glow(slot));
    }
    let text = if comp.is_some() {
        tr(
            "Ocena uwzględnia Twój plan. Rerolle odświeżają się same.",
            "Rated for your plan. Rerolls show up on their own.",
        )
    } else {
        tr(
            "Rerolle odświeżają się same.",
            "Rerolls show up on their own.",
        )
    };
    ui.label(RichText::new(text).small().color(ACCENT));
}
