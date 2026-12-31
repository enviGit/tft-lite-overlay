//! Ranks comps by what the player starts with: items, units and traits.

use std::collections::{BTreeMap, BTreeSet};

use crate::{
    lang::tr,
    model::{BoardUnit, Comp, Encounter, Favour, Item, ItemKind, Round, Tier, Trait, UnitItems},
    store::Store,
};

const EARLY_ITEM: f32 = 3.0;
const CARRY_ITEM: f32 = 2.5;
const OTHER_ITEM: f32 = 1.5;
const SHOP_UNIT: f32 = 0.2;
/// An artifact or radiant item in a build of the guide itself.
const GUIDE_ITEM: f32 = 3.5;
/// One that no build in the guide has, but that suits a champion of the comp.
const SUITS_CARRY: f32 = 2.5;
const SUITS_OTHER: f32 = 1.5;
const EMBLEM: f32 = 2.5;
/// The first duplicator that works on a champion the comp takes to 3 stars.
const DUPLICATOR: f32 = 2.5;
/// The opening encounter, for a comp it suits as well as possible.
const ENCOUNTER: f32 = 2.0;
/// Tips the scales for a comp the player likes, no more than that.
const FAVOURITE: f32 = 1.0;

#[derive(Debug, Clone, Default)]
pub struct Opener {
    /// Item name to the number held: components, finished and special items.
    pub items: BTreeMap<String, u8>,
    /// Names of the items that were clicked by hand.
    pub by_hand: BTreeSet<String>,
    /// Champions clicked by hand.
    pub units: BTreeSet<String>,
    /// Champions on the board, worked out from the traits.
    pub board: BTreeSet<String>,
    /// Champions on sale at the last scan.
    pub shop: BTreeSet<String>,
    pub traits: BTreeSet<String>,
    /// Traits on the panel that could not be read.
    pub unread: usize,
    /// Id of the encounter of this game, picked by hand.
    pub encounter: Option<String>,
}

impl Opener {
    pub fn is_empty(&self) -> bool {
        self.items.is_empty()
            && self.units.is_empty()
            && self.board.is_empty()
            && self.shop.is_empty()
            && self.traits.is_empty()
            && self.encounter.is_none()
    }

    pub fn has(&self, unit: &str) -> bool {
        self.units.contains(unit) || self.board.contains(unit)
    }

    /// Forgets the last game. `scanned` is the state after its last scan:
    /// whatever was clicked since then already belongs to the new game.
    pub fn start_over(&mut self, scanned: &Self) {
        let mut fresh = Self::default();
        for (name, held) in &self.items {
            let before = scanned.items.get(name).copied().unwrap_or(0);
            if *held > before {
                fresh.items.insert(name.clone(), held - before);
            }
        }
        fresh.by_hand = fresh.items.keys().cloned().collect();
        fresh.units = self.units.difference(&scanned.units).cloned().collect();
        if self.encounter != scanned.encounter {
            fresh.encounter = self.encounter.take();
        }
        *self = fresh;
    }

    /// Changes how many of an item are held, by hand.
    pub fn set_item(&mut self, name: &str, held: u8) {
        if held > 0 {
            self.items.insert(name.to_owned(), held);
            self.by_hand.insert(name.to_owned());
        } else {
            self.items.remove(name);
            self.by_hand.remove(name);
        }
    }

    /// Takes over the items a scan saw on the bench and, with `board_seen`, on
    /// champions. Items change during a game, so the scan is right even when
    /// fewer are left. What was clicked by hand stays, and without a look at
    /// the board so does everything a champion could be wearing.
    pub fn update_items(
        &mut self,
        store: &Store,
        mut seen: BTreeMap<String, u8>,
        board_seen: bool,
    ) {
        if seen.is_empty() && !board_seen {
            return;
        }
        for (name, held) in &self.items {
            let worn = store
                .item(name)
                .and_then(|item| item.kind())
                .is_some_and(ItemKind::is_worn);
            if worn && (!board_seen || self.by_hand.contains(name)) {
                let count = seen.entry(name.clone()).or_insert(0);
                *count = (*count).max(*held);
            }
        }
        self.items = seen;
        self.by_hand.retain(|name| self.items.contains_key(name));
    }

    /// Adds a champion, or removes it wherever it came from.
    pub fn toggle(&mut self, unit: &str) {
        let held = self.has(unit);
        self.units.remove(unit);
        self.board.remove(unit);
        if !held {
            self.units.insert(unit.to_owned());
        }
    }
}

/// The rounds went back to the start, so this is another game. Stage 3 and up
/// is left alone: there a lower number is more likely a misread digit.
pub fn is_new_game(before: Option<Round>, now: Option<Round>) -> bool {
    matches!((before, now), (Some(before), Some(now)) if now.stage <= 2 && now.stage < before.stage)
}

/// Why a held item speaks for a comp.
#[derive(Debug, Clone, PartialEq)]
pub enum Why {
    /// The guide gives the item to this champion.
    Guide { unit: String },
    /// The item suits this champion, though the guide builds another.
    Suits { unit: String },
    /// The guide is built around the item.
    Core,
    /// An emblem of a trait the comp plays.
    Trait { name: String },
    /// An emblem that takes a trait of the final board to its next step.
    Step { name: String, to: usize },
    /// A duplicator for a champion the comp takes to 3 stars.
    Reroll { unit: String },
    /// A full duplicator for the expensive champion the comp is built around.
    Copy { unit: String },
    /// The opening encounter suits the comp; `None` when the guide says so.
    /// With the number of recommended augments of the offered tier.
    Encounter {
        favour: Option<Favour>,
        augments: usize,
    },
}

#[derive(Debug, Clone)]
pub struct Reason {
    pub item: String,
    pub why: Why,
    worth: f32,
}

#[derive(Debug)]
pub struct Suggestion {
    /// Index into `store.comps`.
    pub comp: usize,
    pub score: f32,
    /// Wanted items that the held components make now.
    pub craft: Vec<String>,
    pub units: Vec<String>,
    /// Champions of this comp to buy from the shop now.
    pub buy: Vec<String>,
    /// Special items that point to this comp, most telling first.
    pub reasons: Vec<Reason>,
}

pub fn suggest(store: &Store, opener: &Opener) -> Vec<Suggestion> {
    if opener.is_empty() {
        return Vec::new();
    }
    let mut suggestions: Vec<Suggestion> = store
        .comps
        .iter()
        .enumerate()
        .map(|(index, comp)| evaluate(store, opener, index, comp))
        .filter(|suggestion| suggestion.score > 0.0)
        .map(|mut suggestion| {
            // Strength only separates comps that fit about equally well.
            suggestion.score += store.strength(suggestion.comp);
            if store.is_favourite(suggestion.comp) {
                suggestion.score += FAVOURITE;
            }
            suggestion
        })
        .collect();
    // Of variants that fit equally well the best rated goes first.
    let variant = |suggestion: &Suggestion| store.lead(suggestion.comp) != suggestion.comp;
    suggestions.sort_by(|a, b| {
        let better = b.score.total_cmp(&a.score);
        better.then(variant(a).cmp(&variant(b)))
    });
    let mut shown = BTreeSet::new();
    suggestions.retain(|suggestion| shown.insert(store.lead(suggestion.comp)));
    suggestions
}

/// How well one comp fits what is held. A score of 0 means not at all.
pub fn evaluate(store: &Store, opener: &Opener, index: usize, comp: &Comp) -> Suggestion {
    let (score, craft, units) = fit(store, comp, opener);
    let buy: Vec<String> = opener
        .shop
        .iter()
        .filter(|unit| plays(comp, unit).is_some())
        .cloned()
        .collect();
    let reasons = reasons(store, comp, opener);
    let special: f32 = reasons.iter().map(|reason| reason.worth).sum();
    Suggestion {
        comp: index,
        // Being able to buy a champion counts far less than having it.
        score: score + special + buy.len() as f32 * SHOP_UNIT,
        craft,
        units,
        buy,
        reasons,
    }
}

/// Another comp to turn to, with what carries over to it.
#[derive(Debug)]
pub struct Alternative {
    pub comp: usize,
    pub units: Vec<String>,
    pub items: Vec<String>,
}

impl Alternative {
    pub fn describe(&self, store: &Store) -> String {
        let names: Vec<&str> = self
            .units
            .iter()
            .chain(&self.items)
            .map(|name| store.local(name))
            .collect();
        format!("{}: {}", tr("Zostaje", "Carries over"), names.join(", "))
    }
}

/// Up to three comps around other carries that keep the most of what is held.
/// With nothing held, those that share the most with the current comp.
pub fn plan_b(store: &Store, opener: &Opener, current: usize) -> Vec<Alternative> {
    let Some(now) = store.comps.get(current) else {
        return Vec::new();
    };
    let shared_units = |comp: &Comp| -> Vec<String> {
        comp.board
            .iter()
            .filter(|unit| now.board.iter().any(|other| other.name == unit.name))
            .map(|unit| unit.name.clone())
            .collect()
    };
    let wanted: BTreeSet<&str> = wanted_items(now)
        .into_iter()
        .map(|(item, _)| item)
        .collect();
    let mut found: Vec<(f32, Alternative)> = store
        .comps
        .iter()
        .enumerate()
        .filter(|(index, comp)| {
            store.lead(*index) != store.lead(current)
                && comp.carry.is_some()
                && comp.carry != now.carry
        })
        .filter_map(|(index, comp)| {
            let shared = shared_units(comp);
            let (score, units, items) = if opener.is_empty() {
                let items: BTreeSet<&str> = wanted_items(comp)
                    .into_iter()
                    .map(|(item, _)| item)
                    .filter(|item| wanted.contains(item))
                    .collect();
                let score = shared.len() as f32 + items.len() as f32 * 0.7;
                let items: Vec<String> = items.into_iter().map(str::to_owned).collect();
                (score, shared, items)
            } else {
                let fit = evaluate(store, opener, index, comp);
                let special = fit
                    .reasons
                    .into_iter()
                    .filter(|reason| !matches!(reason.why, Why::Encounter { .. }))
                    .map(|reason| reason.item);
                let items: Vec<String> = fit.craft.into_iter().chain(special).collect();
                // A closer comp also needs fewer new champions.
                let near = shared.len() as f32 * 0.2;
                (fit.score + near, fit.units, items)
            };
            let kept = !units.is_empty() || !items.is_empty();
            kept.then(|| {
                let alternative = Alternative {
                    comp: index,
                    units,
                    items,
                };
                (score + store.strength(index), alternative)
            })
        })
        .collect();
    found.sort_by(|a, b| b.0.total_cmp(&a.0));
    let mut carries = BTreeSet::new();
    let mut leads = BTreeSet::new();
    found
        .into_iter()
        .map(|(_, alternative)| alternative)
        .filter(|alternative| leads.insert(store.lead(alternative.comp)))
        .filter(|alternative| carries.insert(store.comps[alternative.comp].carry.clone()))
        .take(3)
        .collect()
}

/// What sets two variants of a comp apart, in words.
pub fn differences(store: &Store, a: &Comp, b: &Comp) -> String {
    let find = |comp: &Comp, name: &str| {
        let unit = comp.board.iter().find(|unit| unit.name == name)?;
        let items: BTreeSet<String> = unit.items.iter().cloned().collect();
        Some(items)
    };
    let mut champions: Vec<&str> = Vec::new();
    let mut items: Vec<&str> = Vec::new();
    for unit in &a.board {
        match find(b, &unit.name) {
            None => champions.push(store.local(&unit.name)),
            other if find(a, &unit.name) != other => {
                items.push(store.local(&unit.name));
            }
            _ => {}
        }
    }
    let new = b.board.iter().filter(|unit| find(a, &unit.name).is_none());
    champions.extend(new.map(|unit| store.local(&unit.name)));
    let mut parts = Vec::new();
    if !items.is_empty() {
        parts.push(format!("{}: {}", tr("itemy", "items"), items.join(", ")));
    }
    if !champions.is_empty() {
        let text = tr("postacie", "champions");
        parts.push(format!("{text}: {}", champions.join(", ")));
    }
    if parts.is_empty() {
        parts.push(tr("ustawienie", "positions").into());
    }
    format!("{} {}", tr("Inne", "Different"), parts.join("; "))
}

/// The stage 2 board, split into champions that are also in the final comp and
/// those that only bridge the gap.
pub fn early_units(comp: &Comp) -> (Vec<&str>, Vec<&str>) {
    let names = comp.early.iter().map(|unit| unit.name.as_str());
    names.partition(|name| comp.board.iter().any(|unit| unit.name == *name))
}

/// Champions of the final comp, besides the early board, that are worth
/// collecting from the first rounds on: cheap ones and 3-star targets.
pub fn collect_early<'a>(store: &Store, comp: &'a Comp) -> Vec<&'a str> {
    let wanted = comp.board.iter().filter(|unit| {
        let mut champions = store.data.champions.iter();
        let champion = champions.find(|champion| champion.name == unit.name);
        champion.is_some_and(|champion| {
            let target = unit.stars.is_some_and(|stars| stars >= 3);
            champion.unlock.is_none()
                && (champion.cost <= 2 || champion.cost == 3 && target)
                && comp.early.iter().all(|early| early.name != unit.name)
        })
    });
    wanted.map(|unit| unit.name.as_str()).collect()
}

/// Cheap champions that keep the traits of the early board going when one of
/// it does not show up, the best first. Worked out from the traits.
pub fn early_substitutes<'a>(store: &'a Store, comp: &Comp) -> Vec<&'a str> {
    let on_board = |name: &str| comp.early.iter().any(|unit| unit.name == name);
    let champions = &store.data.champions;
    let board: Vec<_> = champions.iter().filter(|c| on_board(&c.name)).collect();
    // How much a trait gains: 2 when it is active, 1 when one is missing.
    let gain = |name: &String| {
        let count = board.iter().filter(|c| c.traits.contains(name)).count();
        let known = store.data.traits.iter().find(|known| known.name == *name);
        let first = known.and_then(|known| known.thresholds.first());
        first.map_or(0, |needed| {
            let needed = usize::from(*needed).max(2);
            usize::from(count >= needed) * 2 + usize::from(count > 0 && count + 1 == needed)
        })
    };
    let collected = collect_early(store, comp);
    let mut found: Vec<(usize, u8, &str)> = champions
        .iter()
        .filter(|c| c.cost <= 2 && c.unlock.is_none())
        .filter(|c| !on_board(&c.name) && !collected.contains(&c.name.as_str()))
        .map(|c| (c.traits.iter().map(gain).sum(), c.cost, c.name.as_str()))
        .filter(|(gain, _, _)| *gain >= 2)
        .collect();
    found.sort_by_key(|(gain, cost, name)| (std::cmp::Reverse(*gain), *cost, *name));
    found.into_iter().take(4).map(|(_, _, name)| name).collect()
}

/// Traits that these champions switch on, the biggest first.
pub fn active_traits<'a>(store: &'a Store, units: &[UnitItems]) -> Vec<(&'a str, usize)> {
    let names: BTreeSet<&str> = units.iter().map(|unit| unit.name.as_str()).collect();
    let champions = store.data.champions.iter();
    let champions: Vec<_> = champions
        .filter(|champion| names.contains(champion.name.as_str()))
        .collect();
    let mut active: Vec<(&str, usize)> = store
        .data
        .traits
        .iter()
        .filter_map(|known| {
            let count = champions
                .iter()
                .filter(|champion| champion.traits.contains(&known.name))
                .count();
            let needed = usize::from(*known.thresholds.first()?);
            // Traits of a single champion say nothing about the board.
            (count >= needed.max(2)).then_some((known.name.as_str(), count))
        })
        .collect();
    active.sort_by_key(|(name, count)| (std::cmp::Reverse(*count), *name));
    active
}

/// Champions still to find, those on sale first, then the cheapest. On stages
/// 1 and 2 it is the early board, if the guide has one, and then whoever is
/// worth collecting for later.
pub fn buy_list(store: &Store, comp: &Comp, opener: &Opener, round: Option<Round>) -> Vec<String> {
    let early = round.is_some_and(|round| round.stage <= 2) && !comp.early.is_empty();
    let names: BTreeSet<&String> = if early {
        comp.early.iter().map(|unit| &unit.name).collect()
    } else {
        comp.board.iter().map(|unit| &unit.name).collect()
    };
    let later = early.then(|| collect_early(store, comp));
    let later = later.into_iter().flatten().map(str::to_owned);
    let mut missing: Vec<String> = names
        .into_iter()
        .cloned()
        .chain(later)
        .filter(|name| !opener.has(name))
        .collect();
    let on_early_board = |name: &String| comp.early.iter().any(|unit| unit.name == *name);
    missing.sort_by_key(|name| {
        (
            !opener.shop.contains(name),
            early && !on_early_board(name),
            store.champion_cost(name),
        )
    });
    missing
}

/// Components to look for next: the guide's carousel order, or whatever the
/// first items are made of. Those already held are left out.
pub fn next_components(store: &Store, comp: &Comp, opener: &Opener) -> Vec<String> {
    let mut wanted: Vec<String> = comp.carousel.clone();
    if wanted.is_empty() {
        for (item, _) in wanted_items(comp) {
            wanted.extend(store.recipe(item).into_iter().flatten().cloned());
        }
    }
    let mut seen = BTreeSet::new();
    wanted.retain(|name| !opener.items.contains_key(name) && seen.insert(name.clone()));
    wanted
}

fn reasons(store: &Store, comp: &Comp, opener: &Opener) -> Vec<Reason> {
    let mut reasons: Vec<Reason> = opener
        .items
        .iter()
        .filter_map(|(name, held)| {
            let (why, worth) = match store.item(name)?.kind()? {
                ItemKind::Component => return None,
                ItemKind::Finished => finished_item(store, comp, name)?,
                ItemKind::Artifact | ItemKind::Radiant => special_item(store, comp, name)?,
                ItemKind::Emblem => emblem(store, comp, name)?,
                ItemKind::Duplicator => duplicator(store, comp, name, *held)?,
            };
            Some(Reason {
                item: name.clone(),
                why,
                worth,
            })
        })
        .collect();
    let encounter = opener.encounter.as_ref();
    if let Some(encounter) = encounter.and_then(|id| store.encounter(id))
        && let Some((why, fit)) = encounter_fit(store, comp, encounter)
    {
        reasons.push(Reason {
            item: encounter.name.clone(),
            why,
            worth: ENCOUNTER * fit,
        });
    }
    reasons.sort_by(|a, b| b.worth.total_cmp(&a.worth));
    reasons
}

/// How well an encounter suits a comp, 0.0 - 1.0. There are no statistics for
/// this, so it follows from what the encounter gives and what the comp needs.
fn encounter_fit(store: &Store, comp: &Comp, encounter: &Encounter) -> Option<(Why, f32)> {
    let named = |note: &crate::lang::Text| note.get().contains(&encounter.name);
    if comp.opening.iter().chain(&comp.notes).any(named) {
        let why = Why::Encounter {
            favour: None,
            augments: 0,
        };
        return Some((why, 1.0));
    }
    let favour = encounter.favours?;
    let mut augments = 0;
    let reroll = |cost: Option<u8>| match reroll_cost(comp) {
        Some(found) if cost.is_none_or(|cost| cost == found) => 1.0,
        _ => 0.0,
    };
    let fit = match favour {
        Favour::GoldAugments | Favour::PrismaticAugments => {
            augments = comp
                .augments
                .iter()
                .filter_map(|id| store.data.augments.iter().find(|a| a.id == *id))
                .filter(|augment| augment.rarity.as_deref() == favour.rarity())
                .count();
            // Of 8 recommended ones most guides name 4-5 gold, 2 prismatic.
            let usual = if favour == Favour::GoldAugments { 4 } else { 2 };
            augments.saturating_sub(usual) as f32 / 2.0
        }
        Favour::Reroll1 => reroll(Some(1)),
        Favour::Reroll2 => reroll(Some(2)),
        Favour::Reroll3 => reroll(Some(3)),
        Favour::Reroll => reroll(None),
        Favour::Levels => match (comp.style.as_str(), comp.tempo.as_deref()) {
            ("Fast 9", _) => 1.0,
            (_, Some("fast")) => 0.7,
            _ => 0.0,
        },
        Favour::Emblems => {
            let builds = comp.alt_builds.iter().chain(&comp.early);
            let mut items = comp
                .board
                .iter()
                .flat_map(|unit| &unit.items)
                .chain(builds.flat_map(|unit| &unit.items));
            let core = comp.main_item.iter().any(|item| item.ends_with(" Emblem"));
            f32::from(u8::from(
                core || items.any(|item| item.ends_with(" Emblem")),
            ))
        }
        Favour::Items => {
            let holders = comp.board.iter().filter(|unit| unit.items.len() >= 3);
            holders.count().saturating_sub(2) as f32 / 2.0
        }
    };
    (fit > 0.0).then(|| {
        let why = Why::Encounter {
            favour: Some(favour),
            augments,
        };
        (why, fit.min(1.0))
    })
}

/// Cost of the champions a comp rerolls for.
fn reroll_cost(comp: &Comp) -> Option<u8> {
    let cost = if comp.style.contains("Reroll") {
        comp.style.chars().next()
    } else {
        comp.tempo.as_ref()?.strip_prefix("reroll")?.chars().next()
    };
    cost?.to_digit(10).map(|cost| cost as u8)
}

/// A finished item cannot be taken apart, so it speaks for comps that use it:
/// those whose guide does, then those with a champion that it suits.
fn finished_item(store: &Store, comp: &Comp, item: &str) -> Option<(Why, f32)> {
    if let Some(unit) = guide_holder(comp, item) {
        let early = comp
            .early
            .iter()
            .any(|unit| unit.items.iter().any(|i| i == item));
        let worth = if early {
            EARLY_ITEM
        } else if comp.carry.as_ref() == Some(&unit) {
            CARRY_ITEM
        } else {
            OTHER_ITEM
        };
        return Some((Why::Guide { unit }, worth));
    }
    // Good enough, but not what the guide would build.
    let (why, worth) = suited_holder(store, comp, item)?;
    Some((why, worth / 2.0))
}

/// The champion of the comp that the item suits, the carry before others.
fn suited_holder(store: &Store, comp: &Comp, item: &str) -> Option<(Why, f32)> {
    let suits = |name: &str| {
        let mut forms = store.data.champions.iter().filter(|c| c.name == name);
        forms.any(|champion| champion.good_items.iter().any(|good| good == item))
    };
    let carry = comp.carry.iter().map(|name| (name, SUITS_CARRY));
    let others = comp.board.iter().map(|unit| (&unit.name, SUITS_OTHER));
    let (unit, worth) = carry.chain(others).find(|(name, _)| suits(name))?;
    Some((Why::Suits { unit: unit.clone() }, worth))
}

/// Who in the comp wants an artifact or radiant item. A build in the guide
/// decides; without one it is the holder of the plain version of a radiant
/// item, or a champion that the item suits, whichever is worth more.
fn special_item(store: &Store, comp: &Comp, item: &str) -> Option<(Why, f32)> {
    let carry = |unit: &str| comp.carry.as_deref() == Some(unit);
    if let Some(unit) = guide_holder(comp, item) {
        return Some((Why::Guide { unit }, GUIDE_ITEM));
    }
    let plain = item.strip_prefix("Radiant ");
    let plain = plain.and_then(|plain| guide_holder(comp, plain));
    let plain = plain.map(|unit| {
        let worth = if carry(&unit) { CARRY_ITEM } else { OTHER_ITEM };
        (Why::Guide { unit }, worth)
    });
    match (plain, suited_holder(store, comp, item)) {
        (Some(plain), Some(suited)) if suited.1 > plain.1 => Some(suited),
        (plain, suited) => plain.or(suited),
    }
}

/// The carry if it can hold the item, otherwise the first champion that does.
fn guide_holder(comp: &Comp, item: &str) -> Option<String> {
    let has = |items: &[String]| items.iter().any(|name| name.eq_ignore_ascii_case(item));
    let mut holders: Vec<&String> = comp
        .board
        .iter()
        .filter(|unit| has(&unit.items))
        .map(|unit| &unit.name)
        .collect();
    let builds = comp.alt_builds.iter().chain(&comp.early);
    holders.extend(
        builds
            .filter(|build| has(&build.items))
            .map(|build| &build.name),
    );
    holders
        .iter()
        .find(|unit| comp.carry.as_ref() == Some(**unit))
        .or(holders.first())
        .map(|unit| (*unit).clone())
}

/// An emblem worth having in a comp, and who should wear it.
#[derive(Debug)]
pub struct GoodEmblem {
    pub item: String,
    pub why: Why,
    pub holder: Option<String>,
}

/// Emblems worth having in a comp, the strongest first. The guide has the
/// first word. After it counts whether the emblem takes a trait to its next
/// step, whether somebody on the board is known to wear it well, how many
/// champions already have the trait and how good the emblem is in general.
pub fn good_emblems(store: &Store, comp: &Comp) -> Vec<GoodEmblem> {
    let items = store.data.items.iter();
    let mut found: Vec<(i32, GoodEmblem)> = items
        .filter(|item| item.kind() == Some(ItemKind::Emblem))
        .filter_map(|item| {
            let (why, _) = emblem(store, comp, &item.name)?;
            let count = trait_count(store, comp, &item.name).map_or(0, |(_, count)| count);
            let holder = match &why {
                Why::Guide { unit } => Some(unit.clone()),
                _ => guide_holder(comp, &item.name).or_else(|| wearer(store, comp, item)),
            };
            let worth = match &why {
                Why::Core => 200,
                Why::Guide { .. } => 100,
                Why::Step { to, .. } if *to > 2 => 8,
                Why::Step { .. } => 4,
                // One more of a trait changes nothing without the right wearer.
                _ if holder.is_none() => return None,
                _ => 0,
            };
            // A weak emblem stays behind the others even when it fits.
            let general = match store.emblem_tier(&item.name) {
                Some(Tier::S) => 6,
                Some(Tier::A) => 4,
                Some(Tier::B) => 2,
                Some(Tier::C | Tier::D) => -8,
                None => 0,
            };
            let fit = 8 * i32::from(holder.is_some()) + 3 * count.min(4) as i32;
            let worth = worth + fit + general;
            let item = item.name.clone();
            Some((worth, GoodEmblem { item, why, holder }))
        })
        .collect();
    found.sort_by_key(|(worth, _)| std::cmp::Reverse(*worth));
    found.into_iter().take(4).map(|(_, found)| found).collect()
}

/// Who on the final board is known to do well with an emblem: the carry if
/// possible. Nobody can wear one of a trait they have.
fn wearer(store: &Store, comp: &Comp, item: &Item) -> Option<String> {
    let known = trait_of(store, &item.name)?;
    let suits = |unit: &&BoardUnit| {
        let mut forms = store.data.champions.iter().filter(|c| c.name == unit.name);
        forms.any(|c| c.good_items.contains(&item.name) && !c.traits.contains(&known.name))
    };
    let suited: Vec<&BoardUnit> = comp.board.iter().filter(suits).collect();
    let carry = suited.iter().find(|u| comp.carry.as_ref() == Some(&u.name));
    carry.or(suited.first()).map(|unit| unit.name.clone())
}

fn trait_of<'a>(store: &'a Store, item: &str) -> Option<&'a Trait> {
    let wanted = item.strip_suffix(" Emblem")?;
    let mut traits = store.data.traits.iter();
    traits.find(|known| known.name.eq_ignore_ascii_case(wanted))
}

/// The trait of an emblem and how many on the final board have it.
fn trait_count<'a>(store: &'a Store, comp: &Comp, item: &str) -> Option<(&'a Trait, usize)> {
    let known = trait_of(store, item)?;
    let on_board = |name: &String| comp.board.iter().any(|unit| unit.name == *name);
    let champions = store.data.champions.iter();
    let champions = champions.filter(|c| c.traits.contains(&known.name) && on_board(&c.name));
    let worn = comp.board.iter().flat_map(|unit| &unit.items);
    let count = champions.count() + worn.filter(|worn| *worn == item).count();
    Some((known, count))
}

/// The trait of an emblem and the step that one more of it reaches.
fn next_step(store: &Store, comp: &Comp, item: &str) -> Option<(String, usize)> {
    let (known, count) = trait_count(store, comp, item)?;
    let next = count + 1;
    let step = known
        .thresholds
        .iter()
        .any(|step| usize::from(*step) == next);
    (count > 0 && step && !known.varies).then(|| (known.name.clone(), next))
}

fn emblem(store: &Store, comp: &Comp, item: &str) -> Option<(Why, f32)> {
    if comp.main_item.as_deref() == Some(item) {
        return Some((Why::Core, GUIDE_ITEM));
    }
    if let Some(unit) = guide_holder(comp, item) {
        return Some((Why::Guide { unit }, GUIDE_ITEM));
    }
    if let Some((name, to)) = next_step(store, comp, item) {
        // Two champions with a trait of their own are no plan yet.
        let worth = if to > 2 { EMBLEM } else { EMBLEM / 2.0 };
        return Some((Why::Step { name, to }, worth));
    }
    let wanted = item.strip_suffix(" Emblem")?;
    let position = comp
        .traits
        .iter()
        .position(|name| name.eq_ignore_ascii_case(wanted))?;
    // Traits are listed by how many champions share them, the main one first.
    let worth = if position < 2 { EMBLEM } else { EMBLEM / 2.0 };
    let name = comp.traits[position].clone();
    Some((Why::Trait { name }, worth))
}

fn duplicator(store: &Store, comp: &Comp, item: &str, held: u8) -> Option<(Why, f32)> {
    let more = f32::from(held.saturating_sub(1).min(2));
    let bonus = 1.0 + 0.4 * more;
    // Tiny ones copy 1-costs, lesser ones up to 3-costs, the others anything.
    let (highest, worth) = if item.starts_with("Tiny") {
        (1, DUPLICATOR / 2.0)
    } else if item.starts_with("Lesser") {
        (3, DUPLICATOR)
    } else {
        // Wasted on cheap champions, so it speaks only for 4 and 5-cost comps.
        let unit = expensive_carry(store, comp)?;
        return Some((Why::Copy { unit }, DUPLICATOR * bonus));
    };
    let target = comp
        .board
        .iter()
        .filter(|unit| unit.stars.is_some_and(|stars| stars >= 3))
        .filter_map(|unit| Some((unit, store.champion_cost(&unit.name)?)))
        .filter(|(_, cost)| *cost <= highest)
        // Copies are worth the most on the carry, then on expensive champions.
        .max_by_key(|(unit, cost)| (comp.carry.as_ref() == Some(&unit.name), *cost))?;
    let unit = target.0.name.clone();
    Some((Why::Reroll { unit }, worth * bonus))
}

/// The 4 or 5-cost champion a comp is built around, if it is such a comp.
fn expensive_carry(store: &Store, comp: &Comp) -> Option<String> {
    let expensive = |unit: &str| store.champion_cost(unit).is_some_and(|cost| cost >= 4);
    if comp.style.contains("Reroll") {
        return None;
    }
    match &comp.carry {
        Some(carry) => expensive(carry).then(|| carry.clone()),
        // Without a named carry it is the one that gets the most items.
        None => comp
            .board
            .iter()
            .filter(|unit| !unit.items.is_empty() && expensive(&unit.name))
            .max_by_key(|unit| unit.items.len())
            .map(|unit| unit.name.clone()),
    }
}

fn fit(store: &Store, comp: &Comp, opener: &Opener) -> (f32, Vec<String>, Vec<String>) {
    let mut held = opener.items.clone();
    let mut take = |name: &str| match held.get_mut(name) {
        Some(count) if *count > 0 => {
            *count -= 1;
            true
        }
        _ => false,
    };
    let mut score = 0.0;
    let mut craft = Vec::new();

    let wanted = wanted_items(comp);
    // Items already made first, so no components are spent on another copy.
    let mut missing = Vec::new();
    for (item, weight) in wanted {
        // Its worth is counted in `reasons`; here it only needs no components.
        if !take(item) {
            missing.push((item, weight));
        }
    }
    for (item, weight) in missing {
        let Some([a, b]) = store.recipe(item) else {
            continue;
        };
        if take(a) {
            if take(b) {
                score += weight;
                craft.push(item.to_owned());
            } else {
                // Half of an item is still a start.
                score += weight / 4.0;
            }
        } else if take(b) {
            score += weight / 4.0;
        }
    }
    for wanted in &comp.carousel {
        if take(wanted) {
            score += 1.0;
        }
    }

    let mut units = Vec::new();
    for unit in opener.units.union(&opener.board) {
        if let Some(worth) = plays(comp, unit) {
            score += worth;
            units.push(unit.clone());
        }
    }
    let shared = comp
        .traits
        .iter()
        .filter(|name| opener.traits.contains(*name))
        .count();
    score += shared as f32 * 0.5;
    (score, craft, units)
}

/// What having `unit` is worth, if the comp plays it at all.
fn plays(comp: &Comp, unit: &str) -> Option<f32> {
    if comp.early.iter().any(|early| early.name == unit) {
        Some(1.5)
    } else if comp.board.iter().any(|late| late.name == unit) {
        Some(1.0)
    } else {
        None
    }
}

/// Items worth building, most important first. An early item that is also in
/// the final build counts once.
fn wanted_items(comp: &Comp) -> Vec<(&str, f32)> {
    let mut wanted: Vec<(&str, f32)> = comp
        .early
        .iter()
        .flat_map(|unit| &unit.items)
        .map(|item| (item.as_str(), EARLY_ITEM))
        .collect();
    let mut early: Vec<&str> = wanted.iter().map(|(item, _)| *item).collect();
    let mut late = Vec::new();
    for unit in &comp.board {
        let weight = if comp.carry.as_ref() == Some(&unit.name) {
            CARRY_ITEM
        } else {
            OTHER_ITEM
        };
        for item in &unit.items {
            match early.iter().position(|name| name == item) {
                Some(position) => {
                    early.swap_remove(position);
                }
                None => late.push((item.as_str(), weight)),
            }
        }
    }
    late.sort_by(|a, b| b.1.total_cmp(&a.1));
    wanted.extend(late);
    wanted
}

#[cfg(test)]
mod tests {
    use super::*;

    fn opener(items: &[(&str, u8)], units: &[&str]) -> Opener {
        Opener {
            items: items
                .iter()
                .map(|(name, count)| ((*name).to_owned(), *count))
                .collect(),
            units: units.iter().map(|name| (*name).to_owned()).collect(),
            ..Opener::default()
        }
    }

    #[test]
    fn nothing_held_suggests_nothing() {
        assert!(suggest(&Store::for_tests(), &Opener::default()).is_empty());
    }

    #[test]
    fn finished_items_beat_loose_components() {
        let store = Store::for_tests();
        // Two swords make a Deathblade, the first item of Qiyana.
        let found = suggest(&store, &opener(&[("B.F. Sword", 2)], &["Qiyana"]));
        let best = &found[0];
        assert_eq!(store.comps[best.comp].name, "Qiyana Evelynn Reroll");
        assert_eq!(best.craft, ["Deathblade"]);
        assert_eq!(best.units, ["Qiyana"]);
    }

    #[test]
    fn the_shop_is_something_to_buy_not_something_held() {
        let store = Store::for_tests();
        let mut opener = opener(&[], &[]);
        opener.shop.insert("Qiyana".into());
        let found = suggest(&store, &opener);
        assert_eq!(found[0].buy, ["Qiyana"]);
        assert!(found[0].units.is_empty());
        opener.board.insert("Qiyana".into());
        assert_eq!(suggest(&store, &opener)[0].units, ["Qiyana"]);
        // A click takes away a champion that was worked out wrongly.
        opener.toggle("Qiyana");
        assert!(!opener.has("Qiyana"));
        opener.toggle("Qiyana");
        assert!(opener.units.contains("Qiyana"));
    }

    #[test]
    fn a_component_is_spent_only_once() {
        let store = Store::for_tests();
        for found in suggest(&store, &opener(&[("B.F. Sword", 1)], &[])) {
            assert!(found.craft.is_empty());
        }
    }

    #[test]
    fn a_finished_item_counts_like_its_components() {
        let store = Store::for_tests();
        let found = suggest(&store, &opener(&[("Deathblade", 1)], &["Qiyana"]));
        assert!(found[0].craft.is_empty());
        assert!(matches!(found[0].reasons[0].why, Why::Guide { .. }));
        assert_eq!(store.comps[found[0].comp].name, "Qiyana Evelynn Reroll");
    }

    fn reason(found: &[Suggestion], comp: usize) -> Option<&Reason> {
        let suggestion = found.iter().find(|s| s.comp == comp)?;
        suggestion.reasons.first()
    }

    #[test]
    fn an_artifact_points_to_the_comp_of_its_best_champion() {
        let mut store = Store::for_tests();
        let carry = store.comps[0].carry.clone().unwrap();
        for champion in &mut store.data.champions {
            champion.good_items.clear();
            if champion.name == carry {
                champion.good_items.push("Dawncore".into());
            }
        }
        let artifact = opener(&[("Dawncore", 1)], &[]);
        let found = suggest(&store, &artifact);
        let why = Why::Suits {
            unit: carry.clone(),
        };
        assert_eq!(reason(&found, 0).unwrap().why, why);
        for suggestion in &found {
            let comp = &store.comps[suggestion.comp];
            assert!(comp.board.iter().any(|unit| unit.name == carry));
        }
        // A build in the guide says more.
        store.comps[0].alt_builds.push(UnitItems {
            name: carry.clone(),
            items: vec!["Dawncore".into()],
        });
        let found = suggest(&store, &artifact);
        assert_eq!(found[0].comp, 0);
        assert_eq!(found[0].reasons[0].why, Why::Guide { unit: carry });
    }

    #[test]
    fn a_radiant_item_follows_its_plain_version() {
        let mut store = Store::for_tests();
        for champion in &mut store.data.champions {
            champion.good_items.clear();
        }
        let radiant = opener(&[("Radiant Deathblade", 1)], &[]);
        let found = suggest(&store, &radiant);
        assert!(!found.is_empty());
        for suggestion in &found {
            let comp = &store.comps[suggestion.comp];
            assert!(guide_holder(comp, "Deathblade").is_some());
        }
        // That it suits everybody does not outweigh the guide.
        let comp = found[0].comp;
        let unit = guide_holder(&store.comps[comp], "Deathblade").unwrap();
        for champion in &mut store.data.champions {
            champion.good_items.push("Radiant Deathblade".into());
        }
        let found = suggest(&store, &radiant);
        assert_eq!(reason(&found, comp).unwrap().why, Why::Guide { unit });
    }

    #[test]
    fn emblems_and_duplicators_point_to_traits_and_rerolls() {
        let mut store = Store::for_tests();
        store.comps[0].traits = vec!["K/DA".into()];
        let found = suggest(&store, &opener(&[("K/DA Emblem", 1)], &[]));
        let name = "K/DA".to_owned();
        assert_eq!(reason(&found, 0).unwrap().why, Why::Trait { name });

        for comp in &mut store.comps {
            for unit in &mut comp.board {
                unit.stars = None;
            }
        }
        let lesser = opener(&[("Lesser Champion Duplicator", 2)], &[]);
        assert!(suggest(&store, &lesser).is_empty());
        let costs: Vec<Option<u8>> = store.comps[0]
            .board
            .iter()
            .map(|unit| store.champion_cost(&unit.name))
            .collect();
        for (unit, cost) in store.comps[0].board.iter_mut().zip(costs) {
            unit.stars = cost.is_some_and(|cost| cost >= 2).then_some(3);
        }
        let found = suggest(&store, &lesser);
        assert_eq!(found.len(), 1);
        let Why::Reroll { unit } = &found[0].reasons[0].why else {
            panic!("no reroll target");
        };
        assert!(store.champion_cost(unit).is_some_and(|cost| cost <= 3));
        // A tiny one copies only 1-costs.
        let tiny = opener(&[("Tiny Champion Duplicator", 1)], &[]);
        assert!(suggest(&store, &tiny).is_empty());
    }

    #[test]
    fn a_full_duplicator_suggests_only_expensive_carries() {
        let mut store = Store::for_tests();
        let named = |cost: u8| {
            let champion = store.data.champions.iter().find(|c| c.cost == cost);
            champion.unwrap().name.clone()
        };
        let (cheap, expensive) = (named(3), named(4));
        store.comps.truncate(3);
        for (comp, carry) in store.comps.iter_mut().zip([&cheap, &expensive, &expensive]) {
            comp.carry = Some(carry.clone());
            comp.style = String::new();
        }
        store.comps[2].style = "2-Cost Reroll".into();
        let found = suggest(&store, &opener(&[("Champion Duplicator", 1)], &[]));
        assert_eq!(found.len(), 1);
        assert_eq!(found[0].comp, 1);
        assert_eq!(found[0].reasons[0].why, Why::Copy { unit: expensive });
    }

    #[test]
    fn variants_tell_what_sets_them_apart() {
        crate::lang::Lang::En.activate();
        let store = Store::for_tests();
        let a = &store.comps[0];
        let mut b = a.clone();
        assert_eq!(differences(&store, a, &b), "Different positions");
        let carrier = b.board.iter().position(|unit| !unit.items.is_empty());
        let carrier = carrier.unwrap();
        b.board[carrier].items.reverse();
        assert_eq!(differences(&store, a, &b), "Different positions");
        b.board[carrier].items.pop();
        let text = differences(&store, a, &b);
        assert!(text.contains(&b.board[carrier].name), "{text}");
        b.board[carrier].name = "Somebody else".into();
        assert!(differences(&store, a, &b).contains("Somebody else"));
    }

    #[test]
    fn plan_b_changes_the_carry_and_keeps_something() {
        let store = Store::for_tests();
        for opener in [Opener::default(), opener(&[("B.F. Sword", 2)], &["Qiyana"])] {
            for (index, comp) in store.comps.iter().enumerate() {
                let found = plan_b(&store, &opener, index);
                assert!(found.len() <= 3);
                for other in found {
                    assert_ne!(store.comps[other.comp].carry, comp.carry);
                    assert!(!other.units.is_empty() || !other.items.is_empty());
                }
            }
        }
        let shared =
            (0..store.comps.len()).any(|i| !plan_b(&store, &Opener::default(), i).is_empty());
        assert!(shared);
    }

    #[test]
    fn the_shop_comes_first_and_held_champions_are_left_out() {
        let mut store = Store::for_tests();
        let names: Vec<String> = {
            let board = &store.comps[0].board;
            board.iter().map(|unit| unit.name.clone()).collect()
        };
        let mut opener = opener(&[], &[&names[0]]);
        opener.shop.insert(names[1].clone());
        let missing = buy_list(&store, &store.comps[0], &opener, None);
        assert_eq!(missing[0], names[1]);
        assert!(!missing.contains(&names[0]));
        // Early on the early board counts.
        store.comps[0].early = vec![UnitItems {
            name: "Jax".into(),
            items: Vec::new(),
        }];
        let round = |stage| Some(Round { stage, round: 5 });
        let first = buy_list(&store, &store.comps[0], &opener, round(2));
        assert!(first.contains(&"Jax".to_owned()));
        // Then those that stay until the end; nobody expensive.
        assert!(first.len() > 1);
        assert!(
            first
                .iter()
                .all(|name| store.champion_cost(name) <= Some(3))
        );
        assert_ne!(
            buy_list(&store, &store.comps[0], &opener, round(3)),
            ["Jax"]
        );
    }

    #[test]
    fn the_early_board_tells_who_stays() {
        let mut store = Store::for_tests();
        let champion = |of: &str, not: &[String]| {
            let mut all = store.data.champions.iter();
            let fits = |c: &&crate::model::Champion| c.traits.iter().any(|t| t == of);
            let found = all.find(|c| fits(c) && !not.contains(&c.name));
            found.unwrap().name.clone()
        };
        let mut names = vec![champion("Heartsteel", &[])];
        names.push(champion("Heartsteel", &names));
        let unit = |name: &String| UnitItems {
            name: name.clone(),
            items: Vec::new(),
        };
        let early: Vec<UnitItems> = names.iter().map(unit).collect();
        let comp = &mut store.comps[0];
        comp.early = early;
        comp.board.truncate(1);
        comp.board[0].name = names[0].clone();
        let (stay, go) = early_units(&store.comps[0]);
        assert_eq!((stay, go), (vec![&*names[0]], vec![&*names[1]]));
        let active = active_traits(&store, &store.comps[0].early);
        assert!(active.iter().all(|(_, count)| *count == 2));
        assert!(active.contains(&("Heartsteel", 2)), "{active:?}");
        // Someone else with the trait can take the place of either.
        let others = early_substitutes(&store, &store.comps[0]);
        assert!(!others.is_empty());
        for name in others {
            assert!(!names.iter().any(|known| known == name));
            assert!(store.champion_cost(name) <= Some(2));
        }
        // One champion alone switches on nothing worth telling.
        assert!(active_traits(&store, &store.comps[0].early[..1]).is_empty());
    }

    #[test]
    fn good_emblems_come_from_the_guide_and_from_missing_traits() {
        let mut store = Store::for_tests();
        let names = |store: &Store| -> Vec<String> {
            let found = good_emblems(store, &store.comps[0]);
            found.into_iter().map(|reason| reason.item).collect()
        };
        // Four Renegades on the board, the next step is five.
        let found = good_emblems(&store, &store.comps[0]);
        assert_eq!(found[0].item, "Renegade Emblem");
        let name = "Renegade".to_owned();
        assert_eq!(found[0].why, Why::Step { name, to: 5 });
        // A weak emblem goes behind the others.
        store
            .synced
            .emblems
            .insert("Renegade Emblem".into(), Tier::C.score());
        assert_ne!(names(&store)[0], "Renegade Emblem");
        store.synced.emblems.clear();

        // Nobody wears an emblem of a trait they have.
        for champion in &mut store.data.champions {
            champion.good_items = vec!["Prodigy Emblem".into(), "Bodyguard Emblem".into()];
        }
        let found = good_emblems(&store, &store.comps[0]);
        for emblem in &found {
            let Some(holder) = &emblem.holder else {
                continue;
            };
            let known = trait_of(&store, &emblem.item).unwrap();
            let mut champions = store.data.champions.iter();
            assert!(champions.any(|c| c.name == *holder && !c.traits.contains(&known.name)));
        }
        assert!(found.iter().any(|emblem| emblem.holder.is_some()));
        // Three of True Damage need two more, so an emblem changes nothing.
        assert!(!names(&store).contains(&"True Damage Emblem".to_owned()));

        // The guide has the last word.
        store.comps[0].main_item = Some("True Damage Emblem".into());
        store.comps[0].alt_builds = vec![UnitItems {
            name: "Qiyana".into(),
            items: vec!["K/DA Emblem".into()],
        }];
        let first = ["True Damage Emblem", "K/DA Emblem", "Renegade Emblem"];
        assert_eq!(names(&store)[..3], first);
        let found = good_emblems(&store, &store.comps[0]);
        assert_eq!(found[1].holder.as_deref(), Some("Qiyana"));
        let held = opener(&[("True Damage Emblem", 1)], &[]);
        let found = suggest(&store, &held);
        assert_eq!(reason(&found, 0).unwrap().why, Why::Core);
    }

    #[test]
    fn cheap_champions_of_the_comp_are_collected_from_the_start() {
        let mut store = Store::for_tests();
        let comp = store
            .comps
            .iter()
            .position(|c| c.name.starts_with("Qiyana"));
        let comp = comp.unwrap();
        // Evelynn is a 3-star target too, but has to be unlocked first.
        assert_eq!(
            collect_early(&store, &store.comps[comp]),
            ["Qiyana", "Gragas", "Kennen"]
        );
        store.comps[comp].early = vec![UnitItems {
            name: "Qiyana".into(),
            items: Vec::new(),
        }];
        assert_eq!(
            collect_early(&store, &store.comps[comp]),
            ["Gragas", "Kennen"]
        );
    }

    #[test]
    fn components_in_hand_are_not_asked_for() {
        let store = Store::for_tests();
        let comp = &store.comps[0];
        let wanted = next_components(&store, comp, &Opener::default());
        assert!(!wanted.is_empty());
        let held = opener(&[(&wanted[0], 1)], &[]);
        assert_eq!(next_components(&store, comp, &held), wanted[1..]);
    }

    #[test]
    fn an_encounter_points_to_the_comps_it_suits() {
        let mut store = Store::for_tests();
        let gold: Vec<String> = store
            .data
            .augments
            .iter()
            .filter(|augment| augment.rarity.as_deref() == Some("Gold"))
            .take(6)
            .map(|augment| augment.id.clone())
            .collect();
        store.comps.truncate(3);
        for (comp, style) in
            store
                .comps
                .iter_mut()
                .zip(["2-Cost Reroll", "Fast 9", "4-Cost Fast 8"])
        {
            comp.style = style.into();
            comp.tempo = (!style.contains("Reroll")).then(|| "fast".into());
            comp.notes.clear();
        }
        store.comps[1].augments = gold;
        let fits = |store: &Store, id: &str| -> Vec<usize> {
            let opener = Opener {
                encounter: Some(id.into()),
                ..Opener::default()
            };
            suggest(store, &opener).iter().map(|s| s.comp).collect()
        };
        assert_eq!(fits(&store, "DA_19_2CostStart"), [0]);
        assert!(fits(&store, "DA_19_3CostStart").is_empty());
        assert_eq!(fits(&store, "DA_19_RerollSubscription"), [0]);
        assert_eq!(fits(&store, "DA_19_GoldenGala"), [1]);
        assert_eq!(fits(&store, "DA_19_CheaperLevels").len(), 2);
        assert!(fits(&store, "DA_19_ScoutingParty").is_empty());
        // The guide has the last word.
        store.comps[2]
            .notes
            .push(crate::lang::Text::english("Good on Scouting Party.".into()));
        assert_eq!(fits(&store, "DA_19_ScoutingParty"), [2]);
        assert!(store.data.encounters.len() > 20);
    }

    #[test]
    fn a_new_game_keeps_only_what_was_clicked_for_it() {
        let round = |stage, round| Some(Round { stage, round });
        assert!(is_new_game(round(5, 6), round(1, 2)));
        assert!(is_new_game(round(3, 1), round(2, 1)));
        assert!(!is_new_game(round(2, 1), round(2, 5)));
        assert!(!is_new_game(round(5, 1), round(3, 5)));
        assert!(!is_new_game(None, round(2, 1)));
        assert!(!is_new_game(round(5, 1), None));

        let mut scanned = opener(&[("Dawncore", 1), ("Chain Vest", 1)], &["Jax"]);
        scanned.encounter = Some("old".into());
        let mut now = scanned.clone();
        now.start_over(&scanned);
        assert!(now.is_empty());

        let mut now = scanned.clone();
        now.items.insert("Chain Vest".into(), 2);
        now.units.insert("Mel".into());
        now.encounter = Some("new".into());
        now.start_over(&scanned);
        assert_eq!(now.items, [("Chain Vest".to_owned(), 1)].into());
        assert_eq!(now.units, ["Mel".to_owned()].into());
        assert_eq!(now.encounter.as_deref(), Some("new"));
    }

    #[test]
    fn a_look_at_the_board_replaces_items_that_were_reforged() {
        let store = Store::for_tests();
        let scan = |items: &[(&str, u8)]| opener(items, &[]).items;
        let mut held = opener(&[("Deathblade", 1), ("B.F. Sword", 1)], &[]);
        held.set_item("Dawncore", 1);
        held.update_items(&store, scan(&[("Last Whisper", 1)]), true);
        assert_eq!(held.items, scan(&[("Dawncore", 1), ("Last Whisper", 1)]));
        // On another board nothing is known about worn items.
        held.update_items(&store, scan(&[("Chain Vest", 1)]), false);
        assert_eq!(held.items.len(), 3);
        held.set_item("Dawncore", 0);
        held.update_items(&store, BTreeMap::new(), true);
        assert!(held.items.is_empty());
    }

    #[test]
    fn a_worn_artifact_stays_known_after_the_next_scan() {
        let store = Store::for_tests();
        let mut opener = opener(&[("Dawncore", 1), ("B.F. Sword", 2)], &[]);
        opener.update_items(&store, BTreeMap::new(), false);
        assert_eq!(opener.items.len(), 2);
        opener.update_items(&store, [("Chain Vest".to_owned(), 1)].into(), false);
        let names: Vec<&String> = opener.items.keys().collect();
        assert_eq!(names, ["Chain Vest", "Dawncore"]);
    }
}
