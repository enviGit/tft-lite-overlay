//! Ranks comps by what the player starts with: components, units and traits.

use std::collections::{BTreeMap, BTreeSet};

use crate::{model::Comp, store::Store};

const EARLY_ITEM: f32 = 3.0;
const CARRY_ITEM: f32 = 2.5;
const OTHER_ITEM: f32 = 1.5;

#[derive(Debug, Clone, Default)]
pub struct Opener {
    /// Component name to the number held.
    pub components: BTreeMap<String, u8>,
    pub units: BTreeSet<String>,
    pub traits: BTreeSet<String>,
}

impl Opener {
    pub fn is_empty(&self) -> bool {
        self.components.is_empty() && self.units.is_empty() && self.traits.is_empty()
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
            // Strength only separates comps that fit about equally well.
            (score > 0.0).then(|| Suggestion {
                comp: index,
                score: score + store.strength(index),
                craft,
                units,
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
    for unit in &opener.units {
        if comp.early.iter().any(|early| early.name == *unit) {
            score += 1.5;
        } else if comp.board.iter().any(|late| late.name == *unit) {
            score += 1.0;
        } else {
            continue;
        }
        units.push(unit.clone());
    }
    let shared = comp
        .traits
        .iter()
        .filter(|name| opener.traits.contains(*name))
        .count();
    score += shared as f32 * 0.5;
    (score, craft, units)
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
            traits: BTreeSet::new(),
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
    fn a_component_is_spent_only_once() {
        let store = Store::for_tests();
        for found in suggest(&store, &opener(&[("B.F. Sword", 1)], &[])) {
            assert!(found.craft.is_empty());
        }
    }
}
