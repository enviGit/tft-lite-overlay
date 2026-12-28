//! Ranks comps by what the player starts with: items, units and traits.

use std::collections::{BTreeMap, BTreeSet};

use crate::{
    lang::tr,
    model::{Comp, Encounter, Favour, ItemKind, Round},
    store::Store,
};

const EARLY_ITEM: f32 = 3.0;
const CARRY_ITEM: f32 = 2.5;
const OTHER_ITEM: f32 = 1.5;
const SHOP_UNIT: f32 = 0.2;
/// An artifact or radiant item in a build of the guide itself.
const GUIDE_ITEM: f32 = 3.5;
const EMBLEM: f32 = 2.5;
/// The first duplicator that works on a champion the comp takes to 3 stars.
const DUPLICATOR: f32 = 2.5;
/// The opening encounter, for a comp it suits as well as possible.
const ENCOUNTER: f32 = 2.0;

#[derive(Debug, Clone, Default)]
pub struct Opener {
    /// Item name to the number held: components, finished and special items.
    pub items: BTreeMap<String, u8>,
    /// Champions clicked by hand.
    pub units: BTreeSet<String>,
    /// Champions on the board, worked out from the traits.
    pub board: BTreeSet<String>,
    /// Champions on sale at the last scan.
    pub shop: BTreeSet<String>,
    pub traits: BTreeSet<String>,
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
        fresh.units = self.units.difference(&scanned.units).cloned().collect();
        if self.encounter != scanned.encounter {
            fresh.encounter = self.encounter.take();
        }
        *self = fresh;
    }

    /// Takes over what a scan saw on the bench. Finished items stay known,
    /// because they leave the bench once a champion wears them. A scan that saw
    /// nothing keeps what was clicked by hand.
    pub fn update_items(&mut self, store: &Store, mut seen: BTreeMap<String, u8>) {
        if seen.is_empty() {
            return;
        }
        if let Some(built) = self.built_since(store, &seen) {
            *self.items.entry(built).or_insert(0) += 1;
        }
        for (name, held) in &self.items {
            let worn = store
                .item(name)
                .and_then(|item| item.kind())
                .is_some_and(ItemKind::is_worn);
            if worn {
                let count = seen.entry(name.clone()).or_insert(0);
                *count = (*count).max(*held);
            }
        }
        self.items = seen;
    }

    /// Two components that are gone were made into an item right on a champion.
    /// With more of them gone it is not clear which went together.
    fn built_since(&self, store: &Store, seen: &BTreeMap<String, u8>) -> Option<String> {
        let mut gone = Vec::new();
        for (name, held) in &self.items {
            if store.item(name)?.is_component() {
                let left = seen.get(name).copied().unwrap_or(0);
                gone.extend((left..*held).map(|_| name));
            }
        }
        let [a, b] = gone[..] else {
            return None;
        };
        let item = store.data.items.iter().find(|item| {
            store.recipe(&item.name).is_some_and(|[x, y]| {
                (x == a && y == b) || (x == b && y == a)
            })
        })?;
        // Dropped on the bench instead, where the scan has already seen it.
        let before = self.items.get(&item.name).copied().unwrap_or(0);
        let now = seen.get(&item.name).copied().unwrap_or(0);
        (now <= before).then(|| item.name.clone())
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
    /// The champion does better than usual with it; average placement.
    Stats { unit: String, average: f32 },
    /// An emblem of a trait the comp plays.
    Trait { name: String },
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
            suggestion
        })
        .collect();
    suggestions.sort_by(|a, b| b.score.total_cmp(&a.score));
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
            *index != current && comp.carry.is_some() && comp.carry != now.carry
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
    found
        .into_iter()
        .map(|(_, alternative)| alternative)
        .filter(|alternative| carries.insert(store.comps[alternative.comp].carry.clone()))
        .take(3)
        .collect()
}

/// Champions still to find, those on sale first, then the cheapest. On stages
/// 1 and 2 it is the early board, if the guide has one.
pub fn buy_list(store: &Store, comp: &Comp, opener: &Opener, round: Option<Round>) -> Vec<String> {
    let early = round.is_some_and(|round| round.stage <= 2) && !comp.early.is_empty();
    let names: BTreeSet<&String> = if early {
        comp.early.iter().map(|unit| &unit.name).collect()
    } else {
        comp.board.iter().map(|unit| &unit.name).collect()
    };
    let mut missing: Vec<String> = names
        .into_iter()
        .filter(|name| !opener.has(name))
        .cloned()
        .collect();
    missing.sort_by_key(|name| (!opener.shop.contains(name), store.champion_cost(name)));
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
                ItemKind::Emblem => emblem(comp, name)?,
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
    if comp.notes.iter().any(named) {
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
            f32::from(u8::from(items.any(|item| item.ends_with(" Emblem"))))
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
/// those whose guide does, then those with a champion that does well with it.
fn finished_item(store: &Store, comp: &Comp, item: &str) -> Option<(Why, f32)> {
    if let Some(unit) = guide_holder(comp, item) {
        let early = comp.early.iter().any(|unit| unit.items.iter().any(|i| i == item));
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
    let (why, worth) = measured_holder(store, comp, item)?;
    Some((why, worth / 2.0))
}

/// The champion of the comp with the best results with this item.
fn measured_holder(store: &Store, comp: &Comp, item: &str) -> Option<(Why, f32)> {
    store
        .synced
        .item_fits
        .get(item)
        .into_iter()
        .flatten()
        .filter(|fit| comp.board.iter().any(|unit| unit.name == fit.unit))
        .map(|fit| {
            // An item is worth more on the champion the comp is built around.
            let carry = comp.carry.as_deref() == Some(fit.unit.as_str());
            let share = if carry { 1.0 } else { 0.6 };
            (fit, (1.0 + 3.0 * fit.gain).min(3.5) * share)
        })
        .max_by(|a, b| a.1.total_cmp(&b.1))
        .map(|(fit, worth)| {
            let why = Why::Stats {
                unit: fit.unit.clone(),
                average: fit.average,
            };
            (why, worth)
        })
}

/// Who in the comp wants an artifact or radiant item: the guide decides, then
/// the results of the champions, then the plain version of a radiant item.
fn special_item(store: &Store, comp: &Comp, item: &str) -> Option<(Why, f32)> {
    let carry = |unit: &str| comp.carry.as_deref() == Some(unit);
    if let Some(unit) = guide_holder(comp, item) {
        return Some((Why::Guide { unit }, GUIDE_ITEM));
    }
    if let Some(found) = measured_holder(store, comp, item) {
        return Some(found);
    }
    let unit = guide_holder(comp, item.strip_prefix("Radiant ")?)?;
    let worth = if carry(&unit) { CARRY_ITEM } else { OTHER_ITEM };
    Some((Why::Guide { unit }, worth))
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

fn emblem(comp: &Comp, item: &str) -> Option<(Why, f32)> {
    if let Some(unit) = guide_holder(comp, item) {
        return Some((Why::Guide { unit }, GUIDE_ITEM));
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
    use crate::model::{ItemFit, UnitItems};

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
        store.synced.item_fits.insert(
            "Dawncore".into(),
            vec![ItemFit {
                unit: carry.clone(),
                games: 3000,
                average: 3.8,
                gain: 0.7,
            }],
        );
        let artifact = opener(&[("Dawncore", 1)], &[]);
        let found = suggest(&store, &artifact);
        let why = Why::Stats {
            unit: carry.clone(),
            average: 3.8,
        };
        assert_eq!(reason(&found, 0).unwrap().why, why);
        for suggestion in &found {
            let comp = &store.comps[suggestion.comp];
            assert!(comp.board.iter().any(|unit| unit.name == carry));
        }
        // A build in the guide outweighs the statistics.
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
        let store = Store::for_tests();
        let found = suggest(&store, &opener(&[("Radiant Deathblade", 1)], &[]));
        assert!(!found.is_empty());
        for suggestion in &found {
            let comp = &store.comps[suggestion.comp];
            assert!(guide_holder(comp, "Deathblade").is_some());
        }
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
        assert_eq!(
            buy_list(&store, &store.comps[0], &opener, round(2)),
            ["Jax"]
        );
        assert_ne!(
            buy_list(&store, &store.comps[0], &opener, round(3)),
            ["Jax"]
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
    fn items_made_right_on_a_champion_are_noticed() {
        let store = Store::for_tests();
        let scan = |items: &[(&str, u8)]| opener(items, &[]).items;
        // Two swords are gone: a Deathblade.
        let mut held = opener(&[("B.F. Sword", 2), ("Chain Vest", 1)], &[]);
        held.update_items(&store, scan(&[("Chain Vest", 1)]));
        assert_eq!(held.items, scan(&[("Chain Vest", 1), ("Deathblade", 1)]));
        // It stays known, and is not counted again from the bench.
        held.update_items(&store, scan(&[("Chain Vest", 2)]));
        assert_eq!(held.items, scan(&[("Chain Vest", 2), ("Deathblade", 1)]));
        let mut held = opener(&[("B.F. Sword", 2)], &[]);
        held.update_items(&store, scan(&[("Deathblade", 1)]));
        assert_eq!(held.items, scan(&[("Deathblade", 1)]));
        // Four gone could be several pairs.
        let mut held = opener(&[("B.F. Sword", 2), ("Chain Vest", 2)], &[]);
        held.update_items(&store, scan(&[("Giant's Belt", 1)]));
        assert_eq!(held.items, scan(&[("Giant's Belt", 1)]));
    }

    #[test]
    fn a_worn_artifact_stays_known_after_the_next_scan() {
        let store = Store::for_tests();
        let mut opener = opener(&[("Dawncore", 1), ("B.F. Sword", 2)], &[]);
        opener.update_items(&store, BTreeMap::new());
        assert_eq!(opener.items.len(), 2);
        opener.update_items(&store, [("Chain Vest".to_owned(), 1)].into());
        let names: Vec<&String> = opener.items.keys().collect();
        assert_eq!(names, ["Chain Vest", "Dawncore"]);
    }
}
