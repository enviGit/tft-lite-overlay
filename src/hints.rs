//! What a scan says about the secrets of the set: a paying hand for Twisted
//! Fate in the shop, and champions that are one step from being unlocked.

use std::collections::BTreeSet;

use crate::{
    model::{Champion, DataSet, Needs},
    odds::Purse,
    suggest::Opener,
};

const DEALER: &str = "Twisted Fate";
/// Gold this close to what a champion asks for is worth a word.
const GOLD_LEFT: u32 = 20;
/// More would push the comps out of sight.
const UNLOCKS: usize = 2;

const ROYALS: [&str; 8] = [
    "Ashe",
    "Viego",
    "Qiyana",
    "Wukong",
    "Elise",
    "Baron Nashor",
    "Swain",
    "Mel",
];
const SEVENS: [&str; 4] = ["Baron Nashor", "Sona", "Smeech", "Rakan"];
const FIRE: [&str; 4] = ["Evelynn", "Ahri", "Kai'Sa", "Akali"];

#[derive(Debug, Clone, PartialEq)]
pub enum Hint {
    /// Key of the hand that the shop makes, as in the payouts.
    Hand(&'static str),
    /// One more champion with one of these traits unlocks somebody.
    Unlock {
        champion: String,
        traits: Vec<String>,
        level: Option<u8>,
        /// Those in the shop that would do.
        buy: Vec<String>,
    },
    /// Enough gold at the end of combat unlocks somebody.
    Gold {
        champion: String,
        needed: u32,
        have: u32,
    },
}

/// `cards` are the champions in the shop from left to right, repeats included.
/// `wanted` are the champions of the comp the player chose.
pub fn find(
    data: &DataSet,
    opener: &Opener,
    cards: &[usize],
    purse: Purse,
    wanted: &BTreeSet<&str>,
) -> Vec<Hint> {
    let cards: Vec<&Champion> = cards
        .iter()
        .filter_map(|index| data.champions.get(*index))
        .collect();
    let mut hints = Vec::new();
    if opener.has(DEALER)
        && let Some(hand) = hand(&cards)
    {
        hints.push(Hint::Hand(hand));
    }
    let mut unlocks: Vec<(bool, bool, Hint)> = data
        .champions
        .iter()
        .filter(|c| !opener.has(&c.name) && cards.iter().all(|card| card.name != c.name))
        .filter_map(|c| {
            let hint = unlock(data, opener, &cards, purse, c)?;
            let ready = matches!(&hint, Hint::Unlock { buy, .. } if !buy.is_empty());
            Some((!wanted.contains(c.name.as_str()), !ready, hint))
        })
        .collect();
    // Champions of the comp first, then those that can be unlocked right now.
    unlocks.sort_by_key(|(other, later, _)| (*other, *later));
    hints.extend(unlocks.into_iter().take(UNLOCKS).map(|(_, _, hint)| hint));
    hints
}

fn unlock(
    data: &DataSet,
    opener: &Opener,
    cards: &[&Champion],
    purse: Purse,
    champion: &Champion,
) -> Option<Hint> {
    let unlock = champion.unlock.as_ref()?;
    // Too far away to plan for.
    if let (Some(needed), Some(level)) = (unlock.level, purse.level)
        && level + 1 < needed
    {
        return None;
    }
    match unlock.needs.as_ref()? {
        Needs::Champions { count, traits } => {
            let fits = |c: &Champion| c.traits.iter().any(|name| traits.contains(name));
            let have: BTreeSet<&str> = data
                .champions
                .iter()
                .filter(|c| opener.has(&c.name) && fits(c))
                .map(|c| c.name.as_str())
                .collect();
            if have.len() + 1 != usize::from(*count) {
                return None;
            }
            let buy: BTreeSet<&str> = cards
                .iter()
                .filter(|c| fits(c) && !have.contains(c.name.as_str()))
                .map(|c| c.name.as_str())
                .collect();
            Some(Hint::Unlock {
                champion: champion.name.clone(),
                traits: traits.clone(),
                level: unlock.level,
                buy: buy.into_iter().map(str::to_owned).collect(),
            })
        }
        Needs::Gold(needed) => {
            let have = purse.gold?;
            (have + GOLD_LEFT >= *needed).then(|| Hint::Gold {
                champion: champion.name.clone(),
                needed: *needed,
                have,
            })
        }
    }
}

/// The best hand in the shop, or None when it pays next to nothing.
fn hand(cards: &[&Champion]) -> Option<&'static str> {
    let count = |name: &str| cards.iter().filter(|card| card.name == name).count();
    let kinds = |names: &[&str]| names.iter().filter(|name| count(name) > 0).count();
    let seven = |card: &&Champion| SEVENS.contains(&card.name.as_str());
    if count("Graves") >= 4 {
        return Some("graves");
    }
    if count("Jhin") == 4 {
        return Some("jhins");
    }
    // With a card missing, "in a row" cannot be told.
    if cards.len() == 5 && cards.windows(3).any(|three| three.iter().all(seven)) {
        return Some("sevens");
    }
    if kinds(&ROYALS) >= 5 {
        return Some("royal");
    }
    if kinds(&FIRE) == FIRE.len() {
        return Some("fire");
    }
    let same = cards
        .iter()
        .map(|card| cards.iter().filter(|other| other.cost == card.cost).count())
        .max()?;
    match same {
        5.. => Some("five"),
        4 => Some("four"),
        3 => Some("three"),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::store::embedded;

    fn shop(data: &DataSet, names: &[&str]) -> Vec<usize> {
        let place = |name: &&str| data.champions.iter().position(|c| c.name == **name);
        names.iter().map(|name| place(name).expect(name)).collect()
    }

    fn holding(names: &[&str]) -> Opener {
        Opener {
            units: names.iter().map(|name| (*name).to_owned()).collect(),
            ..Opener::default()
        }
    }

    #[test]
    fn hands_need_twisted_fate_and_the_best_one_wins() {
        let data = embedded();
        let dealer = holding(&[DEALER]);
        let hand = |opener: &Opener, names: &[&str]| {
            let cards = shop(&data, names);
            let hints = find(&data, opener, &cards, Purse::default(), &BTreeSet::new());
            hints.into_iter().find_map(|hint| match hint {
                Hint::Hand(hand) => Some(hand),
                _ => None,
            })
        };
        let jhins = ["Jhin", "Jhin", "Ashe", "Jhin", "Jhin"];
        assert_eq!(hand(&dealer, &jhins), Some("jhins"));
        assert_eq!(hand(&holding(&["Ashe"]), &jhins), None);
        assert_eq!(hand(&dealer, &["Jhin"; 5]), Some("five"));
        assert_eq!(hand(&dealer, &["Graves"; 5]), Some("graves"));
        let fire = ["Ahri", "Akali", "Kai'Sa", "Evelynn", "Elise"];
        assert_eq!(hand(&dealer, &fire), Some("fire"));
        let royal = ["Ashe", "Viego", "Qiyana", "Mel", "Elise"];
        assert_eq!(hand(&dealer, &royal), Some("royal"));
        let sevens = ["Ashe", "Sona", "Sona", "Rakan", "Elise"];
        assert_eq!(hand(&dealer, &sevens), Some("sevens"));
        // The same three, but not next to each other.
        let apart = ["Sona", "Ashe", "Sona", "Rakan", "Elise"];
        assert_eq!(hand(&dealer, &apart), Some("three"));
        assert_eq!(hand(&dealer, &["Ashe", "Elise", "Viego"]), None);
    }

    #[test]
    fn one_missing_champion_is_worth_a_hint() {
        let data = embedded();
        let hints = |opener: &Opener, cards: &[&str], level, gold| {
            let purse = Purse {
                level: Some(level),
                gold: Some(gold),
                ..Purse::default()
            };
            find(
                &data,
                opener,
                &shop(&data, cards),
                purse,
                &BTreeSet::new(),
            )
        };
        // Evelynn wants 3 of K/DA or Renegade.
        let two = holding(&["Kai'Sa", "Qiyana"]);
        let found = hints(&two, &["Graves", "Jhin"], 5, 10);
        let Some(Hint::Unlock { champion, buy, .. }) = found.first() else {
            panic!("no hint in {found:?}");
        };
        assert_eq!(champion, "Evelynn");
        assert_eq!(buy, &["Graves"]);
        // On sale already, so nothing is left to unlock.
        assert!(hints(&two, &["Evelynn"], 5, 10).is_empty());
        assert!(hints(&holding(&["Kai'Sa"]), &[], 5, 10).is_empty());

        // Pyke wants 85 gold from level 7.
        let gold = |level, gold| !hints(&holding(&[]), &[], level, gold).is_empty();
        assert!(gold(7, 70));
        assert!(!gold(7, 50));
        assert!(!gold(4, 90));
    }
}
