//! Chance to find copies of a champion in the shop for a given amount of gold.

use std::ops::RangeInclusive;

use crate::model::{Comp, ShopTables};
use crate::store::Store;

const SLOTS: usize = 5;
const REROLL: u32 = 2;
/// What a click on "buy XP" costs, and as much XP it gives.
pub const XP_STEP: u32 = 4;
/// The last one takes a scroll of the Gu Feng trait, XP does not lead there.
pub const LEVELS: RangeInclusive<u8> = 1..=11;

/// Read from the screen at the last scan.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct Purse {
    pub level: Option<u8>,
    /// XP towards the next level.
    pub xp: Option<u32>,
    pub gold: Option<u32>,
}

/// What the player looks for. Anything left out is worked out.
#[derive(Debug, Clone, Default)]
pub struct Calculator {
    pub screen: Purse,
    /// Set by hand and used instead of what is on the screen.
    pub level: Option<u8>,
    pub gold: Option<u32>,
    pub target: Option<String>,
    pub stars: Option<u8>,
    pub owned: Option<u32>,
    /// Copies that other players hold.
    pub others: u32,
}

/// The question with every blank filled in.
#[derive(Debug, Clone, PartialEq)]
pub struct Question {
    pub unit: String,
    pub cost: u8,
    pub stars: u8,
    pub owned: u32,
    pub others: u32,
    pub level: u8,
    pub gold: u32,
    /// Champions of this cost that the shop can offer.
    pub kinds: u32,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Answer {
    /// Rolling at once.
    pub roll: f32,
    /// Buying the next level first: its cost and the chance with the rest.
    pub level_up: Option<(u32, f32)>,
}

impl Question {
    pub fn missing(&self) -> u32 {
        copies_for(self.stars).saturating_sub(self.owned)
    }
}

fn copies_for(stars: u8) -> u32 {
    3_u32.pow(u32::from(stars.saturating_sub(1)))
}

impl Calculator {
    /// Keeps the level set by hand. Gold changes every round, so a fresh
    /// number from the screen replaces one that was typed in.
    pub fn update(&mut self, screen: Purse) {
        if screen.gold.is_some() {
            self.gold = None;
        }
        self.screen = Purse {
            level: screen.level.or(self.screen.level),
            xp: screen.xp,
            gold: screen.gold.or(self.screen.gold),
        };
    }

    /// Without it every chance would come out as zero.
    pub fn knows_gold(&self) -> bool {
        self.gold.or(self.screen.gold).is_some()
    }

    /// Another comp has other champions to look for.
    pub fn forget_target(&mut self) {
        self.target = None;
        self.new_target();
    }

    pub fn new_target(&mut self) {
        self.stars = None;
        self.owned = None;
        self.others = 0;
    }

    /// `held` tells whether a champion is already on the board. None without
    /// the tables, a level or a champion that the shop sells.
    pub fn question(
        &self,
        store: &Store,
        comp: &Comp,
        held: impl Fn(&str) -> bool,
    ) -> Option<Question> {
        store.data.shop.as_ref()?;
        let sold = |unit: &str| store.champion_cost(unit).filter(|cost| *cost <= 5);
        let wanted = |name: &String| comp.board.iter().find(|unit| unit.name == *name);
        let carry = comp.carry.as_ref().filter(|name| sold(name).is_some());
        let unit = self
            .target
            .as_ref()
            .filter(|name| wanted(name).is_some() && sold(name).is_some())
            .or(carry)
            .or_else(|| {
                let names = comp.board.iter().map(|unit| &unit.name);
                names.max_by_key(|name| sold(name))
            })?;
        let cost = sold(unit)?;
        let owned = self.owned.unwrap_or(u32::from(held(unit)));
        // Three stars are no goal for a single roll before the second one.
        let goal = match owned {
            0..3 => None,
            _ => wanted(unit).and_then(|unit| unit.stars),
        };
        Some(Question {
            unit: unit.clone(),
            cost,
            stars: self.stars.or(goal).unwrap_or(2).clamp(1, 3),
            owned,
            others: self.others,
            level: self.level.or(self.screen.level)?,
            gold: self.gold.or(self.screen.gold).unwrap_or(0),
            kinds: store.on_sale(cost, |name| {
                held(name) || comp.board.iter().any(|unit| unit.name == name)
            }),
        })
    }

    pub fn answer(&self, tables: &ShopTables, question: &Question) -> Option<Answer> {
        let roll = chance(tables, question)?;
        // XP belongs to the level on the screen, not to one set by hand.
        let known = Some(question.level) == self.screen.level;
        let xp = self.screen.xp.filter(|_| known).unwrap_or(0);
        let level_up = tables
            .xp
            .get(usize::from(question.level) - 1)
            .and_then(|needed| {
                let price = needed.saturating_sub(xp).div_ceil(XP_STEP) * XP_STEP;
                let next = Question {
                    level: question.level + 1,
                    gold: question.gold.checked_sub(price)?,
                    ..question.clone()
                };
                Some((price, chance(tables, &next)?))
            });
        Some(Answer { roll, level_up })
    }
}

/// Follows every number of copies found, roll by roll, until the gold is gone.
/// Copies are bought as they show up, which leaves less for rolling.
pub fn chance(tables: &ShopTables, question: &Question) -> Option<f32> {
    let index = usize::from(question.cost).checked_sub(1)?;
    let odds = *tables
        .odds
        .get(usize::from(question.level).checked_sub(1)?)?
        .get(index)?;
    let copies = *tables.copies.get(index)?;
    let need = question.missing() as usize;
    if need == 0 {
        return Some(1.0);
    }
    let gone = question.owned + question.others;
    let left = copies.saturating_sub(gone);
    let pool = (copies * question.kinds).saturating_sub(gone);
    if (left as usize) < need {
        return Some(0.0);
    }
    let cost = u32::from(question.cost);

    let mut found = vec![0.0_f32; need + 1];
    found[0] = 1.0;
    for rolls in 0.. {
        let mut rolled = false;
        let mut next = vec![0.0; need + 1];
        next[need] = found[need];
        for (have, share) in found.iter().copied().enumerate().take(need) {
            if share == 0.0 {
                continue;
            }
            let spent = rolls * REROLL + have as u32 * cost;
            let Some(gold) = question.gold.checked_sub(spent + REROLL) else {
                next[have] += share;
                continue;
            };
            rolled = true;
            let shop = one_shop(odds, left - have as u32, pool - have as u32);
            for (hits, likely) in shop.into_iter().enumerate() {
                let bought = hits.min((gold / cost) as usize).min(need - have);
                next[have + bought] += share * likely;
            }
        }
        found = next;
        if !rolled {
            break;
        }
    }
    Some(found[need].min(1.0))
}

/// How likely each number of copies is in a single shop.
fn one_shop(odds: f32, left: u32, pool: u32) -> [f32; SLOTS + 1] {
    let mut hits = [0.0; SLOTS + 1];
    hits[0] = 1.0;
    for _ in 0..SLOTS {
        let mut next = [0.0; SLOTS + 1];
        for (found, share) in hits.into_iter().enumerate() {
            let taken = found as u32;
            let part = left.saturating_sub(taken) as f32 / pool.saturating_sub(taken).max(1) as f32;
            let hit = (odds * part).min(1.0);
            next[found] += share * (1.0 - hit);
            if found < SLOTS {
                next[found + 1] += share * hit;
            }
        }
        hits = next;
    }
    hits
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ask(level: u8, cost: u8, owned: u32, others: u32, stars: u8, gold: u32) -> Question {
        Question {
            unit: String::new(),
            cost,
            stars,
            owned,
            others,
            level,
            gold,
            // As if every champion was unlocked.
            kinds: [15, 18, 16, 22, 23][usize::from(cost.min(5)) - 1],
        }
    }

    #[test]
    fn locked_champions_do_not_dilute_the_shop() {
        let store = Store::for_tests();
        let all = store.data.shop.as_ref().unwrap().champions;
        let dear = store.data.champions.iter().filter(|c| c.cost > 5).count() as u32;
        for (cost, all) in (1_u8..).zip(all) {
            // The table counts exact costs, but the shop has no slot above 5.
            let all = all + if cost == 5 { dear } else { 0 };
            assert_eq!(store.on_sale(cost, |_| true), all, "cost {cost}");
            assert!(store.on_sale(cost, |_| false) < all, "cost {cost}");
        }
        let everything = ask(8, 4, 0, 0, 1, 30);
        let real = Question {
            kinds: store.on_sale(4, |_| false),
            ..everything.clone()
        };
        let tables = tables();
        let odds = |question| chance(&tables, question).unwrap();
        assert!(odds(&real) > odds(&everything) + 0.1);
    }

    fn tables() -> ShopTables {
        crate::store::embedded().shop.unwrap()
    }

    /// The expected values come from drawing 20 000 random shops.
    #[test]
    fn chances_match_a_simulation() {
        let close = |question: Question, expected: f32| {
            let found = chance(&tables(), &question).unwrap();
            assert!((found - expected).abs() < 0.01, "{question:?}: {found}");
        };
        close(ask(8, 4, 0, 0, 1, 30), 0.591);
        close(ask(9, 5, 0, 2, 1, 40), 0.354);
        close(ask(7, 4, 1, 3, 2, 50), 0.028);
    }

    #[test]
    fn edges_make_sense() {
        let tables = tables();
        assert_eq!(chance(&tables, &ask(8, 4, 3, 0, 2, 0)), Some(1.0));
        assert_eq!(chance(&tables, &ask(8, 4, 0, 0, 1, 1)), Some(0.0));
        // Not sold at this level, or too many copies gone.
        assert_eq!(chance(&tables, &ask(3, 5, 0, 0, 1, 90)), Some(0.0));
        assert_eq!(chance(&tables, &ask(8, 4, 0, 9, 2, 90)), Some(0.0));
        let more = |gold| chance(&tables, &ask(6, 2, 3, 0, 3, gold)).unwrap();
        assert!(more(20) < more(50) && more(50) < more(90));
        assert_eq!(chance(&tables, &ask(8, 7, 0, 0, 1, 50)), None);
        assert_eq!(chance(&tables, &ask(12, 4, 0, 0, 1, 50)), None);
        // Level 11 is better still for expensive champions.
        let at = |level| chance(&tables, &ask(level, 5, 0, 0, 1, 40)).unwrap();
        assert!(at(11) > at(10));
        assert_eq!(tables.odds.len(), usize::from(*LEVELS.end()));
    }

    #[test]
    fn a_level_set_by_hand_wins_until_it_is_taken_back() {
        let store = Store::for_tests();
        let comp = &store.comps[0];
        let mut calculator = Calculator::default();
        assert!(calculator.question(&store, comp, |_| false).is_none());
        calculator.update(Purse {
            level: Some(6),
            xp: Some(20),
            gold: Some(50),
        });
        let level = |c: &Calculator| c.question(&store, comp, |_| true).unwrap().level;
        assert_eq!(level(&calculator), 6);
        calculator.level = Some(8);
        calculator.gold = Some(10);
        // An unread number keeps the last one, a read one replaces typed gold.
        calculator.update(Purse {
            level: Some(7),
            xp: None,
            gold: Some(44),
        });
        assert_eq!(level(&calculator), 8);
        let question = calculator.question(&store, comp, |_| true).unwrap();
        assert_eq!((question.gold, question.owned), (44, 1));
        assert_eq!(question.stars, 2);
        calculator.level = None;
        assert_eq!(level(&calculator), 7);
    }

    #[test]
    fn leveling_first_is_compared_for_the_same_gold() {
        let calculator = Calculator {
            screen: Purse {
                level: Some(7),
                xp: Some(50),
                gold: Some(50),
            },
            ..Calculator::default()
        };
        let answer = calculator
            .answer(&tables(), &ask(7, 4, 0, 0, 1, 50))
            .unwrap();
        // 10 XP are missing, which is three clicks.
        let (price, chance) = answer.level_up.unwrap();
        assert_eq!(price, 12);
        assert!(chance > answer.roll);
        // Not enough gold for the level, or no level left.
        let poor = calculator
            .answer(&tables(), &ask(7, 4, 0, 0, 1, 8))
            .unwrap();
        assert!(poor.level_up.is_none());
        let top = calculator
            .answer(&tables(), &ask(10, 4, 0, 0, 1, 90))
            .unwrap();
        assert!(top.level_up.is_none());
    }
}
