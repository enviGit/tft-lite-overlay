//! The start screen: what to do right now. Before there is a plan it helps to
//! choose one, during an augment choice it shows only the cards.

use eframe::egui::{
    self, Align, Align2, Button, FontId, Label, Layout, Rect, RichText, ScrollArea, Sense, Stroke,
    StrokeKind, UiBuilder, pos2, vec2,
};

use super::{
    ACCENT, GOLD, MUTED, Tab, View, augments_tab, badge, board_button, hints,
    odds_panel::percent,
    splash::Side,
    start_tab::{self, check_mark, explain, item_row},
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
/// Comps to choose from, and how many after asking for more.
const CHOICES: usize = 3;
const ALL_CHOICES: usize = 10;
/// The longer list scrolls, so that the window stays off the board.
const LIST_HEIGHT: f32 = 330.0;
const REASON: f32 = 17.0;
/// Width of the picture of the carry.
const ART: f32 = 92.0;
/// Lines of advice under the first one.
const MORE: usize = 3;
const LABEL: f32 = 54.0;

/// What is unfolded while there is no plan. One thing at a time, or the window
/// would cover the game.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Unfolded {
    #[default]
    Nothing,
    Held,
    Encounters,
    Comps,
}

/// What the last scan and the player's clicks say about the game.
pub struct Game<'a> {
    pub opener: &'a mut Opener,
    pub unfolded: &'a mut Unfolded,
    pub calculator: &'a Calculator,
    pub augments: &'a augments_tab::State,
    /// The last one that was read.
    pub round: Option<Round>,
    /// The last scan is still true; without one there is no advice.
    pub fresh: bool,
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
    /// Show the plan on the board of the game, or no longer.
    pub draw: bool,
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
    ui.add_space(2.0);
    ui.horizontal(|ui| {
        let held = tr("Postacie i itemy", "Champions and items");
        unfold(ui, game.unfolded, Unfolded::Held, held, false);
        let encounter = game.opener.encounter.as_ref();
        let encounter = encounter.and_then(|id| store.encounter(id));
        let name = encounter.map_or("Encounter", |encounter| encounter.name.as_str());
        let picked = encounter.is_some();
        unfold(ui, game.unfolded, Unfolded::Encounters, name, picked);
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            let clear = Button::new(tr("Wyczyść", "Clear"));
            if ui.add_enabled(!game.opener.is_empty(), clear).clicked() {
                *game.opener = Opener::default();
            }
        });
    });
    match *game.unfolded {
        Unfolded::Held => {
            start_tab::special_items(ui, view, game.opener);
            start_tab::champions(ui, view, game.opener);
        }
        Unfolded::Encounters => {
            if start_tab::encounters(ui, store, game.opener) {
                *game.unfolded = Unfolded::Nothing;
            }
        }
        Unfolded::Nothing | Unfolded::Comps => {}
    }
    ui.add_space(6.0);

    let found = suggest(store, game.opener);
    let title = if found.is_empty() {
        tr("Najmocniejsze teraz", "Strongest right now")
    } else {
        tr("Najlepiej pasują", "Your best options")
    };
    ui.label(RichText::new(title).font(bold(14.5)));
    let more = *game.unfolded == Unfolded::Comps;
    let options = if found.is_empty() {
        strongest(view)
    } else {
        found.iter().map(|found| option(view, found)).collect()
    };
    if more {
        ScrollArea::vertical()
            .max_height(LIST_HEIGHT)
            .show(ui, |ui| {
                for option in options.iter().take(ALL_CHOICES) {
                    if choice(ui, view, option, true) {
                        output.pick = Some(option.comp);
                    }
                }
            });
    } else {
        for option in options.iter().take(CHOICES) {
            if choice(ui, view, option, false) {
                output.pick = Some(option.comp);
            }
        }
    }
    ui.add_space(2.0);
    ui.horizontal(|ui| {
        if options.len() > CHOICES {
            let text = if more {
                tr("Pokaż mniej", "Show fewer")
            } else {
                tr("Więcej i dlaczego", "More, and why")
            };
            if ui.button(text).clicked() {
                *game.unfolded = if more {
                    Unfolded::Nothing
                } else {
                    Unfolded::Comps
                };
            }
        }
        if ui.button(tr("Wszystkie kompozycje", "All comps")).clicked() {
            output.open = Some(Tab::Comps);
        }
    });
    output
}

/// A button that unfolds a part of the screen, or folds it again.
fn unfold(ui: &mut egui::Ui, state: &mut Unfolded, part: Unfolded, text: &str, picked: bool) {
    let open = *state == part;
    let color = if open || picked { GOLD } else { TEXT };
    if ui.button(RichText::new(text).color(color)).clicked() {
        *state = if open { Unfolded::Nothing } else { part };
    }
}

/// A comp on offer.
struct Choice {
    comp: usize,
    /// Why, the strongest reason first.
    reasons: Vec<String>,
    /// Champions the player has and items that can be made now.
    ready: Vec<String>,
    /// Champions in the shop.
    buy: Vec<String>,
}

/// The best rated comps, for a game that has not started yet.
fn strongest(view: &View) -> Vec<Choice> {
    let store = view.store;
    let comps = store.comp_order().into_iter().take(ALL_CHOICES);
    comps
        .filter_map(|index| {
            let comp = store.comps.get(index)?;
            let average = store.comp_stat(index).map(|stat| {
                let place = tr("średnie miejsce", "average placement");
                format!("{place} {:.2}", stat.average)
            });
            Some(Choice {
                comp: index,
                reasons: vec![average.unwrap_or_else(|| comp.style.clone())],
                ready: comp.board.iter().map(|unit| unit.name.clone()).collect(),
                buy: Vec::new(),
            })
        })
        .collect()
}

fn option(view: &View, found: &Suggestion) -> Choice {
    Choice {
        comp: found.comp,
        reasons: why(view, found),
        ready: found.craft.iter().chain(&found.units).cloned().collect(),
        buy: found.buy.clone(),
    }
}

/// All reasons for a comp in a few words each, the strongest first.
fn why(view: &View, suggestion: &Suggestion) -> Vec<String> {
    let reasons = suggestion.reasons.iter();
    let mut lines: Vec<String> = reasons.map(|reason| short(view, reason)).collect();
    let store = view.store;
    let named = |text: &str, names: &[String]| {
        let names: Vec<&str> = names.iter().map(|name| store.local(name)).collect();
        (!names.is_empty()).then(|| format!("{text}: {}", names.join(", ")))
    };
    let counted = [
        named(tr("złożysz", "you can build"), &suggestion.craft),
        named(tr("masz", "you have"), &suggestion.units),
        named(tr("w sklepie", "in the shop"), &suggestion.buy),
    ];
    lines.extend(counted.into_iter().flatten());
    if lines.is_empty() {
        let text = tr(
            "dobry początek z tych komponentów",
            "a good start from these components",
        );
        lines.push(text.into());
    }
    lines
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

/// A comp to choose: who carries it, why, and what is already there. `all`
/// lists every reason; otherwise the rest is in the tooltip.
fn choice(ui: &mut egui::Ui, view: &View, option: &Choice, all: bool) -> bool {
    let store = view.store;
    let Some(comp) = store.comps.get(option.comp) else {
        return false;
    };
    let below = if all {
        option.reasons.get(1..).unwrap_or_default()
    } else {
        &[]
    };
    let gap = if all { 10.0 } else { 0.0 }; // for the scroll bar
    let height = 54.0 + below.len() as f32 * REASON;
    let row = card_with_gap(ui, height, false, gap);
    let mut clicked = row.clicked();
    let mut rect = row.rect.shrink2(vec2(9.0, 7.0));
    let strip = Rect::from_min_size(row.rect.min, vec2(ART, 54.0));
    let carry = comp.carry.as_ref();
    let painted =
        carry.is_some_and(|carry| view.splash(ui.painter(), strip, carry, Side::Left, 0.95));
    if let Some(carry) = carry.filter(|_| !painted) {
        let icon = Rect::from_center_size(strip.center(), vec2(38.0, 38.0));
        view.paint(ui.painter(), carry, icon);
    }
    rect.set_left(strip.right() - 6.0);
    for (line, reason) in below.iter().enumerate() {
        let at = pos2(rect.left() + 28.0, rect.top() + 45.0 + line as f32 * REASON);
        let font = FontId::proportional(11.0);
        ui.painter()
            .with_clip_rect(rect.intersect(ui.clip_rect()))
            .text(at, Align2::LEFT_CENTER, reason, font, MUTED);
    }
    rect.set_height(40.0);
    let content = UiBuilder::new()
        .max_rect(rect)
        .layout(Layout::right_to_left(Align::Center));
    {
        let ui = &mut ui.new_child(content);
        ui.spacing_mut().item_spacing.x = 3.0;
        let buy = option.buy.len().min(2);
        for name in &option.buy[..buy] {
            let icon = view.icon(ui, name, 26.0, false);
            frame(ui, icon.rect, GOLD);
            clicked |= icon.clicked();
        }
        for name in option.ready.iter().take(3 - buy).rev() {
            clicked |= view.icon(ui, name, 26.0, false).clicked();
        }
        ui.add_space(4.0);
        ui.with_layout(Layout::left_to_right(Align::Center), |ui| {
            ui.spacing_mut().item_spacing.x = 8.0;
            badge(ui, 20.0, comp.tier);
            ui.vertical(|ui| {
                ui.add_space(3.0);
                ui.spacing_mut().item_spacing.y = 1.0;
                let name = RichText::new(store.comp_name(option.comp)).font(bold(13.5));
                ui.add(Label::new(name).truncate());
                if let Some(first) = option.reasons.first() {
                    ui.add(Label::new(small(first)).truncate());
                }
            });
        });
    }
    if !all {
        row.on_hover_text(option.reasons.join("\n"));
    }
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
    let advice = if game.fresh {
        coach::advise(
            store,
            index,
            game.opener,
            game.calculator,
            game.round,
            game.hints,
        )
    } else {
        Vec::new()
    };
    let lines: Vec<Line> = advice
        .iter()
        .map(|advice| say(view, advice, game.round))
        .collect();
    let silence = quiet(view, game.fresh);
    let (first, rest) = lines.split_first().unwrap_or((&silence, &[]));

    // One card: the plan on top, what to do first under it.
    let bar = if folded { 0.0 } else { 34.0 };
    let size = vec2(ui.available_width(), 62.0 + bar);
    let (rect, _) = ui.allocate_exact_size(size, Sense::hover());
    ui.painter().rect_filled(rect, 8.0, CARD);
    if let Some(carry) = &comp.carry {
        let art = rect.with_min_x(rect.left() + size.x * 0.36);
        view.splash(ui.painter(), art, carry, Side::Right, 0.62);
    }
    frame(ui, rect, GOLD.gamma_multiply(0.7));
    if !folded {
        let line = Rect::from_min_size(rect.min + vec2(10.0, 7.0), vec2(size.x - 18.0, 26.0));
        let line = UiBuilder::new()
            .max_rect(line)
            .layout(Layout::left_to_right(Align::Center));
        // A scope would move the cursor back into the card.
        {
            let ui = &mut ui.new_child(line);
            badge(ui, 20.0, comp.tier);
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                ui.spacing_mut().item_spacing.x = 5.0;
                output.forget = ui.button(tr("Zmień", "Change")).clicked();
                if ui.button(tr("Poradnik", "Guide")).clicked() {
                    output.open = Some(Tab::Board);
                }
                output.draw = board_button(ui, store).clicked();
                ui.with_layout(Layout::left_to_right(Align::Center), |ui| {
                    let name = RichText::new(store.comp_name(index)).font(bold(15.0));
                    ui.add(Label::new(name).truncate());
                });
            });
        }
    }
    headline(ui, view, first, rect.with_min_y(rect.top() + bar));
    for line in rest.iter().take(MORE) {
        advice_row(ui, view, line);
    }
    if folded {
        return output;
    }

    ui.add_space(6.0);
    champions(ui, view, game.opener, comp, game.round);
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
        levels(ui, view, comp, game.round)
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
fn quiet(view: &View, fresh: bool) -> Line {
    let key = view.store.settings.keys.state.label();
    let (title, detail) = if !fresh {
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
        mark: Mark::Coin(if !fresh { key.into() } else { "OK".into() }),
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
fn headline(ui: &mut egui::Ui, view: &View, line: &Line, rect: Rect) {
    let id = ui.scope_id().with("headline");
    let response = ui.interact(rect, id, Sense::hover());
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
