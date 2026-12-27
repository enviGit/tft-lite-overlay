//! Ranks comps by what the player starts with: components, units and traits.

use std::collections::{BTreeMap, BTreeSet};

use crate::{model::Comp, store::Store};

const EARLY_ITEM: f32 = 3.0;
const CARRY_ITEM: f32 = 2.5;
const OTHER_ITEM: f32 = 1.5;
const SHOP_UNIT: f32 = 0.2;

#[derive(Debug, Clone, Default)]
pub struct Opener {
    /// Component name to the number held.
    pub components: BTreeMap<String, u8>,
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
        self.components.is_empty()
            && self.units.is_empty()
            && self.board.is_empty()
            && self.shop.is_empty()
            && self.traits.is_empty()
    }

    pub fn has(&self, unit: &str) -> bool {
        self.units.contains(unit) || self.board.contains(unit)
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

#[derive(Debug)]
pub struct Suggestion {
    /// Index into `store.comps`.
    pub comp: usize,
    pub score: f32,
    /// Items the held components make right now.
    pub craft: Vec<String>,
    pub units: Vec<String>,
    /// Champions of this comp to buy from the shop now.
    pub buy: Vec<String>,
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
            let score = score + buy.len() as f32 * SHOP_UNIT;
            // Strength only separates comps that fit about equally well.
            (score > 0.0).then(|| Suggestion {
                comp: index,
                score: score + store.strength(index),
                craft,
                units,
                buy,
            })
        })
        .collect();
    suggestions.sort_by(|a, b| b.score.total_cmp(&a.score));
    suggestions
}

fn fit(store: &Store, comp: &Comp, opener: &Opener) -> (f32, Vec<String>, Vec<String>) {
    let mut held = opener.components.clone();
    let mut take = |name: &str| match held.get_mut(name) {
        Some(count) if *count > 0 => {
            *count -= 1;
            true
        }
        _ => false,
    };
    let mut score = 0.0;
    let mut craft = Vec::new();

    for (item, weight) in wanted_items(comp) {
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

    fn opener(components: &[(&str, u8)], units: &[&str]) -> Opener {
        Opener {
            components: components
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
}
