//! Ranks comps by what the player starts with: items, units and traits.

use std::collections::{BTreeMap, BTreeSet};

use crate::{
    model::{Comp, ItemKind},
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
}

impl Opener {
    pub fn is_empty(&self) -> bool {
        self.items.is_empty()
            && self.units.is_empty()
            && self.board.is_empty()
            && self.shop.is_empty()
            && self.traits.is_empty()
    }

    pub fn has(&self, unit: &str) -> bool {
        self.units.contains(unit) || self.board.contains(unit)
    }

    /// Takes over what a scan saw on the bench. Artifacts, radiant items and
    /// emblems stay known, because they leave the bench once a champion wears
    /// them. A scan that saw nothing keeps what was clicked by hand.
    pub fn update_items(&mut self, store: &Store, mut seen: BTreeMap<String, u8>) {
        if seen.is_empty() {
            return;
        }
        for (name, held) in &self.items {
            let special = store
                .item(name)
                .and_then(|item| item.kind())
                .is_some_and(ItemKind::is_special);
            if special {
                let count = seen.entry(name.clone()).or_insert(0);
                *count = (*count).max(*held);
            }
        }
        self.items = seen;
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
    /// Wanted items that are ready or that the held components make now.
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
        .filter_map(|(index, comp)| {
            let (score, craft, units) = fit(store, comp, opener);
            let buy: Vec<String> = opener
                .shop
                .iter()
                .filter(|unit| plays(comp, unit).is_some())
                .cloned()
                .collect();
            // Being able to buy a champion counts far less than having it.
            let reasons = reasons(store, comp, opener);
            let special: f32 = reasons.iter().map(|reason| reason.worth).sum();
            let score = score + special + buy.len() as f32 * SHOP_UNIT;
            // Strength only separates comps that fit about equally well.
            (score > 0.0).then(|| Suggestion {
                comp: index,
                score: score + store.strength(index),
                craft,
                units,
                buy,
                reasons,
            })
        })
        .collect();
    suggestions.sort_by(|a, b| b.score.total_cmp(&a.score));
    suggestions
}

fn reasons(store: &Store, comp: &Comp, opener: &Opener) -> Vec<Reason> {
    let mut reasons: Vec<Reason> = opener
        .items
        .iter()
        .filter_map(|(name, held)| {
            let (why, worth) = match store.item(name)?.kind()? {
                ItemKind::Component | ItemKind::Finished => return None,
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
    reasons.sort_by(|a, b| b.worth.total_cmp(&a.worth));
    reasons
}

/// Who in the comp wants an artifact or radiant item: the guide decides, then
/// the results of the champions, then the plain version of a radiant item.
fn special_item(store: &Store, comp: &Comp, item: &str) -> Option<(Why, f32)> {
    let carry = |unit: &str| comp.carry.as_deref() == Some(unit);
    if let Some(unit) = guide_holder(comp, item) {
        return Some((Why::Guide { unit }, GUIDE_ITEM));
    }
    let measured = store
        .synced
        .item_fits
        .get(item)
        .into_iter()
        .flatten()
        .filter(|fit| comp.board.iter().any(|unit| unit.name == fit.unit))
        .map(|fit| {
            // An item is worth more on the champion the comp is built around.
            let share = if carry(&fit.unit) { 1.0 } else { 0.6 };
            (fit, (1.0 + 3.0 * fit.gain).min(3.5) * share)
        })
        .max_by(|a, b| a.1.total_cmp(&b.1));
    if let Some((fit, worth)) = measured {
        let why = Why::Stats {
            unit: fit.unit.clone(),
            average: fit.average,
        };
        return Some((why, worth));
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
    let mut ready = Vec::new();
    let mut craft = Vec::new();

    let wanted = wanted_items(comp);
    // Finished items first, so no components are spent on another copy.
    let mut missing = Vec::new();
    for (item, weight) in wanted {
        let emblem = store.item(item).and_then(|i| i.kind()) == Some(ItemKind::Emblem);
        // Emblems count as reasons, see `emblem`.
        if !emblem && take(item) {
            score += weight;
            ready.push(item.to_owned());
        } else {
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

    ready.append(&mut craft);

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
    (score, ready, units)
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
        assert_eq!(found[0].craft, ["Deathblade"]);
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
