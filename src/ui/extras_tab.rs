//! Good to know about the set: who has to be unlocked and how, what payouts
//! give, how many copies there are, and a few easter eggs.

use eframe::egui::{self, Align, Layout, RichText, UiBuilder, vec2};

use super::{
    ACCENT, GOLD, MUTED, View, card, cost_color,
    odds_panel::percent,
    section,
    theme::{TEXT, bold, segments},
};
use crate::{
    lang::{is_english, tr},
    model::{Champion, Drop, Payout, Unlock},
};

/// Width of one choice; four of them fill the narrowest window.
const SEGMENT: f32 = 122.0;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Page {
    #[default]
    Unlocks,
    Payouts,
    Pool,
    Eggs,
}

#[derive(Default)]
pub struct State {
    page: Page,
    /// Index of the payout on show.
    payout: usize,
}

/// `comp` is the comp the player chose; its champions go first.
pub fn show(ui: &mut egui::Ui, view: &View, state: &mut State, comp: Option<usize>) {
    let pages = [Page::Unlocks, Page::Payouts, Page::Pool, Page::Eggs];
    let names = [
        tr("Odblokowania", "Unlocks"),
        tr("Wypłaty", "Payouts"),
        tr("Pula postaci", "Champion pool"),
        tr("Sekrety i triki", "Secrets and tricks"),
    ];
    let current = pages.iter().position(|page| *page == state.page);
    if let Some(index) = segments(ui, SEGMENT, &names, current.unwrap_or(0)) {
        state.page = pages[index];
    }
    ui.add_space(6.0);
    match state.page {
        Page::Unlocks => unlocks(ui, view, comp),
        Page::Payouts => payouts(ui, view, &mut state.payout),
        Page::Pool => pool(ui, view),
        Page::Eggs => eggs(ui, view),
    }
}

fn unlocks(ui: &mut egui::Ui, view: &View, comp: Option<usize>) {
    let comp = comp.and_then(|comp| view.store.comps.get(comp));
    let wanted = |champion: &Champion| {
        comp.is_some_and(|comp| comp.board.iter().any(|unit| unit.name == champion.name))
    };
    let mut locked: Vec<(&Champion, &Unlock)> = view
        .store
        .data
        .champions
        .iter()
        .filter_map(|champion| Some((champion, champion.unlock.as_ref()?)))
        .collect();
    locked.sort_by_key(|(champion, _)| (!wanted(champion), champion.cost));
    let intro = tr(
        "Tych postaci nie ma w sklepie, dopóki nie spełnisz warunku.",
        "These champions are not in the shop until the condition is met.",
    );
    ui.label(RichText::new(intro).small().color(MUTED));
    for (champion, unlock) in locked {
        let row = card(ui, 42.0, wanted(champion));
        let content = UiBuilder::new()
            .max_rect(row.rect.shrink2(vec2(8.0, 4.0)))
            .layout(Layout::left_to_right(Align::Center));
        let ui = &mut ui.new_child(content);
        view.icon(ui, &champion.name, 32.0, false);
        ui.vertical(|ui| {
            ui.spacing_mut().item_spacing.y = 1.0;
            ui.horizontal(|ui| {
                let name = RichText::new(view.store.local(&champion.name));
                ui.label(name.font(bold(13.0)).color(cost_color(champion.cost)));
                if let Some(level) = unlock.level {
                    let text = format!("{} {level}+", tr("poziom", "level"));
                    ui.label(RichText::new(text).small().color(GOLD));
                }
            });
            let text = match &unlock.text_pl {
                Some(polish) if !is_english() => polish,
                _ => &unlock.text,
            };
            let text = egui::Label::new(RichText::new(text).small().color(TEXT)).truncate();
            ui.add(text);
        });
    }
}

fn payouts(ui: &mut egui::Ui, view: &View, chosen: &mut usize) {
    let data = &view.store.data;
    // Traits and champions in one row, orbs and augments below.
    let mut start = 0;
    for row in [&data.payouts, &data.rewards] {
        let names: Vec<&str> = row.iter().map(|payout| about(payout).0).collect();
        if names.is_empty() {
            continue;
        }
        let width = SEGMENT * 4.0 / names.len() as f32;
        let current = chosen.checked_sub(start).unwrap_or(usize::MAX);
        if let Some(index) = segments(ui, width, &names, current) {
            *chosen = start + index;
        }
        start += names.len();
    }
    ui.add_space(4.0);
    let Some(payout) = data.payouts.iter().chain(&data.rewards).nth(*chosen) else {
        return;
    };
    let (_, counter, note) = about(payout);
    ui.label(RichText::new(note).small().color(MUTED));
    ui.add_space(2.0);
    for step in &payout.steps {
        let (title, needed) = match step.hand.as_deref() {
            Some(hand) => {
                let (title, needed) = about_hand(hand);
                (title.to_owned(), needed)
            }
            None => (format!("{} {counter}", thousands(step.from)), ""),
        };
        section(ui, &title, |ui| {
            if !needed.is_empty() {
                ui.label(RichText::new(needed).small().color(MUTED));
            }
            for option in &step.options {
                ui.horizontal_wrapped(|ui| {
                    ui.spacing_mut().item_spacing = vec2(4.0, 2.0);
                    // A sure reward needs no number.
                    if option.chance < 1.0 {
                        let chance = match option.chance {
                            0.0 => "-".to_owned(),
                            chance => percent(chance),
                        };
                        let chance = RichText::new(chance).font(bold(12.5));
                        ui.add_sized(vec2(38.0, 22.0), egui::Label::new(chance.color(ACCENT)));
                    } else {
                        ui.add_space(12.0);
                    }
                    for (place, drop) in option.loot.iter().enumerate() {
                        if place > 0 {
                            ui.label(RichText::new("+").small().color(MUTED));
                        }
                        loot(ui, view, drop);
                    }
                });
            }
        });
    }
}

/// Name, what is collected, and how the reward is decided.
fn about(payout: &Payout) -> (&str, &'static str, &'static str) {
    match payout.key.as_str() {
        "trueDamage" => (
            "True Damage",
            "Bling",
            tr(
                "Co 4 rundy możesz wypłacić. Z progu losuje się jedna nagroda, szanse są równe.",
                "Cash out every 4 rounds. One reward of the step is rolled, all equally likely.",
            ),
        ),
        "hyperpop" => (
            "Hyperpop",
            "Hype",
            tr(
                "Każdy próg daje swoją nagrodę. Postać lub emblemat bywa losowy.",
                "Each step gives its reward. The champion or emblem may be random.",
            ),
        ),
        "eightBit" => (
            "Miss Fortune",
            tr("punktów", "points"),
            tr(
                "Każdy rekord płaci raz, od razu całą nagrodę.",
                "Each high score pays once, the whole reward at once.",
            ),
        ),
        "seraphine" => (
            "Seraphine",
            tr("postać na 3*", "3-star champions"),
            tr(
                "Nagrody za ulepszanie postaci na 3*, gdy Seraphine jest w drużynie.",
                "Rewards for 3-starring champions with Seraphine on the team.",
            ),
        ),
        "twistedFate" => (
            "Twisted Fate",
            "",
            tr(
                "Na początku walki liczy się 5 postaci w sklepie, o ile sklep odświeżył się w tej rundzie. Nie trzeba ich kupować.",
                "At combat start the 5 champions in the shop count, if it was refreshed this round. No need to buy them.",
            ),
        ),
        "orbs" => (
            tr("Kule z łupem", "Loot orbs"),
            "",
            tr(
                "Co wypada z kul po walce z potworami i z augmentów. Z kuli losuje się jedna nagroda.",
                "What orbs from monsters and augments hold. Each orb rolls one reward.",
            ),
        ),
        "goldenEgg" => (
            tr("Złote jajo", "Golden Egg"),
            "",
            tr(
                "Augment The Golden Egg. Każda wygrana walka przyspiesza wyklucie o dodatkową rundę.",
                "The Golden Egg augment. Each combat you win speeds up the hatching by an extra round.",
            ),
        ),
        "augments" => (
            tr("Inne augmenty", "Other augments"),
            "",
            tr(
                "Augmenty, które nie mówią, co dokładnie dają.",
                "Augments that do not say what exactly they give.",
            ),
        ),
        other => (other, "", ""),
    }
}

pub fn hand_name(hand: &str) -> &'static str {
    about_hand(hand).0
}

/// Name of a step and what it takes: a hand of Twisted Fate with what has to
/// be in the shop, an orb, or an augment.
fn about_hand(hand: &str) -> (&'static str, &'static str) {
    match hand {
        "pair" => (
            tr(
                "Mniej niż 3 o tym samym koszcie",
                "Fewer than 3 of one cost",
            ),
            tr(
                "Twisted Fate na 3* daje 100 golda.",
                "A 3-star Twisted Fate gives 100 gold.",
            ),
        ),
        "three" => (
            tr("3 o tym samym koszcie", "3 of one cost"),
            tr(
                "Np. trzy różne postacie za 4 golda",
                "For example three different 4-cost champions",
            ),
        ),
        "four" => (
            tr("4 o tym samym koszcie", "4 of one cost"),
            tr(
                "Nie muszą być tą samą postacią",
                "They need not be the same champion",
            ),
        ),
        "five" => (
            tr("5 o tym samym koszcie", "5 of one cost"),
            tr(
                "Cały sklep, pierwszy raz w grze",
                "The whole shop, the first time in a game",
            ),
        ),
        "five_again" => (
            tr("5 o tym samym koszcie, kolejny raz", "5 of one cost again"),
            tr(
                "Każdy następny raz w tej grze",
                "Every later time in the game",
            ),
        ),
        "fire" => (
            "Fire Started",
            tr(
                "Evelynn, Ahri, Kai'Sa i Akali z K/DA naraz",
                "Evelynn, Ahri, Kai'Sa and K/DA Akali together",
            ),
        ),
        "royal" => (
            "Royal Flush",
            tr(
                "5 różnych z: Ashe, Viego, Qiyana, Wukong, Elise, Baron Nashor, Swain, Mel",
                "5 different ones of: Ashe, Viego, Qiyana, Wukong, Elise, Baron Nashor, Swain, Mel",
            ),
        ),
        "sevens" => (
            "Lucky 7s",
            tr(
                "3 obok siebie z: Baron Nashor, Sona, Smeech, Rakan (mogą się powtarzać)",
                "3 in a row of: Baron Nashor, Sona, Smeech, Rakan (repeats count)",
            ),
        ),
        "jhins" => ("FOUR!", tr("Dokładnie 4 Jhinów", "Exactly 4 Jhins")),
        "graves" => (
            "Partner in Crime",
            tr("Co najmniej 4 Gravesów", "4 or more Graves"),
        ),
        "SilverOrb_Stage12" => (tr("Srebrna, etapy 1-2", "Silver, stages 1-2"), ""),
        "SilverOrb_Stage3+" => (tr("Srebrna, od etapu 3", "Silver, stage 3 on"), ""),
        "BlueOrb_Stage123" => (tr("Niebieska, etapy 1-3", "Blue, stages 1-3"), ""),
        "BlueOrb_Stage4+" => (tr("Niebieska, od etapu 4", "Blue, stage 4 on"), ""),
        "GoldOrb_Stage23" => (tr("Złota, etapy 2-3", "Gold, stages 2-3"), ""),
        "GoldOrb_Stage4+" => (tr("Złota, od etapu 4", "Gold, stage 4 on"), ""),
        "egg" => (tr("Po 11 rundach", "After 11 rounds"), ""),
        "chaos" => (
            "Call To Chaos",
            tr(
                "Jedna z tych nagród. Gra nie podaje szans.",
                "One of these. The game does not say how likely each is.",
            ),
        ),
        "expedition" => (
            "Expedition",
            tr(
                "Po oddaniu postaci wartych 33 golda",
                "After losing champions worth 33 gold",
            ),
        ),
        "warpath" => (
            "Warpath",
            tr(
                "Po zadaniu 80 obrażeń graczom",
                "After dealing 80 damage to players",
            ),
        ),
        _ => ("?", ""),
    }
}

fn thousands(number: u32) -> String {
    match (number / 1000, number % 1000) {
        (0, rest) => rest.to_string(),
        (many, 0) if many >= 1000 => format!("{} 000 000", many / 1000),
        (many, rest) if many >= 10 => format!("{many} {rest:03}"),
        _ => number.to_string(),
    }
}

fn loot(ui: &mut egui::Ui, view: &View, drop: &Drop) {
    let count = drop.count;
    // Things with a picture of their own.
    if let Some(name) = drop.id.as_deref().and_then(|id| view.store.name_of(id)) {
        if count > 1 {
            ui.label(RichText::new(format!("{count}x")).small());
        }
        view.icon(ui, name, 22.0, false);
        return;
    }
    let cost = drop.cost.unwrap_or(0);
    let (text, color) = match drop.kind.as_deref().unwrap_or_default() {
        "gold" => (format!("{count} g"), GOLD),
        "xp" => (format!("{count} XP"), TEXT),
        "champion" if cost > 0 => {
            let what = tr("losowa postać za", "random champion, cost");
            (format!("{} {what} {cost}", times(count)), cost_color(cost))
        }
        kind => {
            let what = match kind {
                "champion" => tr("losowa postać", "random champion"),
                "reroll" => tr("darmowy reroll", "free reroll"),
                "component" => tr("losowy komponent", "random component"),
                "item" => tr("losowy gotowy item", "random finished item"),
                "emblem" => tr("losowy emblemat", "random emblem"),
                "spatula_or_pan" => tr("łyżka lub patelnia", "Spatula or Frying Pan"),
                "artifact" => tr("losowy artefakt", "random artifact"),
                "radiant" => tr("losowy radiant", "random radiant item"),
                "tactician" => tr(
                    "losowa korona, tarcza lub peleryna",
                    "random crown, shield or cape",
                ),
                "component_anvil" => tr("kowadło komponentów", "component anvil"),
                "item_anvil" => tr("kowadło gotowych itemów", "finished item anvil"),
                "all_radiant" => tr(
                    "wszystkie itemy zmieniają się w radianty",
                    "all items turn radiant",
                ),
                "artifact_anvil" => tr("kowadło artefaktów", "artifact anvil"),
                other => other,
            };
            (format!("{} {what}", times(count)), TEXT)
        }
    };
    ui.label(RichText::new(text.trim()).size(12.5).color(color));
}

fn times(count: u32) -> String {
    if count > 1 {
        format!("{count}x")
    } else {
        String::new()
    }
}

fn pool(ui: &mut egui::Ui, view: &View) {
    let Some(shop) = &view.store.data.shop else {
        return;
    };
    let intro = tr(
        "Wspólna pula dla wszystkich graczy. Na 2* potrzeba 3 kopii, na 3* dziewięciu.",
        "Shared by all players. 2 stars take 3 copies, 3 stars take nine.",
    );
    ui.label(RichText::new(intro).small().color(MUTED));
    section(ui, tr("Kopie", "Copies"), |ui| {
        egui::Grid::new("pool").spacing([22.0, 5.0]).show(ui, |ui| {
            for title in [
                tr("Koszt", "Cost"),
                tr("Kopii każdej postaci", "Copies of each"),
                tr("Postaci", "Champions"),
                tr("Razem", "Together"),
                tr("Ile razy starczy na 3*", "Enough for 3 stars"),
            ] {
                ui.label(RichText::new(title).small().color(MUTED));
            }
            ui.end_row();
            for (cost, (copies, champions)) in (1_u8..).zip(shop.copies.iter().zip(shop.champions))
            {
                let number = |number: u32| RichText::new(number.to_string()).font(bold(15.0));
                ui.label(number(cost.into()).color(cost_color(cost)));
                ui.label(number(*copies));
                ui.label(number(champions).color(MUTED));
                ui.label(number(copies * champions).color(MUTED));
                ui.label(number(copies / 9));
                ui.end_row();
            }
        });
    });
    section(ui, tr("Szanse w sklepie", "Shop odds"), |ui| {
        egui::Grid::new("odds").spacing([22.0, 4.0]).show(ui, |ui| {
            ui.label(RichText::new(tr("Poziom", "Level")).small().color(MUTED));
            for cost in 1..=5_u8 {
                ui.label(
                    RichText::new(cost.to_string())
                        .font(bold(13.0))
                        .color(cost_color(cost)),
                );
            }
            ui.end_row();
            for (level, row) in (1..).zip(&shop.odds) {
                ui.label(RichText::new(level.to_string()).font(bold(13.0)));
                for odds in row {
                    let text = RichText::new(format!("{:.0}%", odds * 100.0));
                    ui.label(text.color(if *odds > 0.0 { TEXT } else { MUTED }));
                }
                ui.end_row();
            }
        });
        let note = tr(
            "Na poziom 11 prowadzi tylko zwój za 4 postacie Gu Feng.",
            "Only a scroll for 4 Gu Feng champions leads to level 11.",
        );
        ui.label(RichText::new(note).small().color(MUTED));
    });
}

fn eggs(ui: &mut egui::Ui, view: &View) {
    let crowns = ["Tacticians Crown", "Tactician's Cape", "Tacticians Shield"];
    let eggs: [(&str, &[&str], &str); 5] = [
        (
            tr("Trzy korony", "Three crowns"),
            &crowns,
            tr(
                "Załóż koronę, pelerynę i tarczę na jedną postać. Złoto leci bez końca, dopóki ta postać żyje, także poza walką.",
                "Put the crown, the cape and the shield on one champion. It makes gold without end until it dies, outside of combat too.",
            ),
        ),
        (
            tr("Iskra w iskrze", "Spark in the Spark"),
            &["Ionic Spark", "Ionic Spark Emblem"],
            tr(
                "Miej aktywne 10 Ionic Spark i zbuduj item Ionic Spark na każdej z tych postaci. Prezenty od fanów lecą wtedy co sekundę zamiast co 4 sekundy.",
                "Have 10 Ionic Spark active and build the Ionic Spark item on every one of them. Fans then send gifts every second instead of every 4.",
            ),
        ),
        (
            tr("Rękawice rosną z etapem", "Gloves grow with the stage"),
            &["Thief's Gloves"],
            tr(
                "Itemy z rękawic złodzieja losują się z pięciu pul. Najwyższa pula: 0% do etapu 3, 10% w etapie 4, 40% w etapie 5 i 60% w etapie 6.",
                "Thief's Gloves roll their items from five pools. The top one: 0% up to stage 3, 10% in stage 4, 40% in stage 5 and 60% in stage 6.",
            ),
        ),
        (
            tr("Odblokowany, ale niekupiony", "Unlocked but not bought"),
            &[],
            tr(
                "Odblokowana postać, której nie masz ani jednej kopii, pojawia się w sklepie coraz rzadziej, nawet do 20% zwykłej szansy. Kup jedną, jeśli chcesz ją zbierać.",
                "An unlocked champion shows up less and less while you own no copy of it, down to 20% of the usual odds. Buy one if you want to collect it.",
            ),
        ),
        (
            tr("Orkiestra Barona", "Baron's orchestra"),
            &[],
            tr(
                "Instrumenty Barona Nashora mają własną pulę: bęben 30 sztuk, akordeon 25, wiolonczela 18, trąbka 10, Riff Herald 9.",
                "Baron Nashor's instruments have a pool of their own: 30 drums, 25 accordions, 18 cellos, 10 trumpets and 9 Riff Heralds.",
            ),
        ),
    ];
    for (title, items, text) in eggs {
        section(ui, title, |ui| {
            if !items.is_empty() {
                ui.horizontal(|ui| {
                    for item in items {
                        view.icon(ui, item, 30.0, false);
                    }
                });
            }
            ui.label(text);
        });
    }
}
