//! A roll-down to practise outside the game: shops drawn with the odds and the
//! pool of the set, against the clock. Nothing here looks at the game.

use std::{
    collections::BTreeMap,
    time::{Instant, SystemTime, UNIX_EPOCH},
};

use crate::{
    coach,
    model::Comp,
    odds::{Question, XP_STEP, chance},
    store::Store,
};

/// As long as a planning phase.
pub const SECONDS: f32 = 30.0;
pub const SLOTS: usize = 5;
pub const REROLL: u32 = 2;

/// Small, fast and good enough for shops (xorshift64*).
pub struct Random(u64);

impl Random {
    pub fn new(seed: u64) -> Self {
        Self(seed | 1)
    }

    pub fn from_clock() -> Self {
        let time = SystemTime::now().duration_since(UNIX_EPOCH);
        Self::new(time.map_or(1, |time| time.as_nanos() as u64))
    }

    /// 0.0 up to, but not including, 1.0.
    fn share(&mut self) -> f32 {
        self.0 ^= self.0 >> 12;
        self.0 ^= self.0 << 25;
        self.0 ^= self.0 >> 27;
        let bits = self.0.wrapping_mul(0x2545_F491_4F6C_DD1D) >> 40;
        bits as f32 / (1_u64 << 24) as f32
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Setup {
    pub level: u8,
    pub gold: u32,
}

/// One champion of the comp that the shop sells.
#[derive(Debug, Clone)]
pub struct Goal {
    /// Index into the champions of the data file.
    pub champion: usize,
    /// Copies at the start, and how many the comp wants.
    pub start: u32,
    pub wanted: u32,
}

pub struct Drill {
    pub level: u8,
    pub xp: u32,
    pub gold: u32,
    pub rolls: u32,
    pub shop: [Option<usize>; SLOTS],
    pub goals: Vec<Goal>,
    /// Copies the player has, by champion.
    pub owned: BTreeMap<usize, u32>,
    /// Copies rolled away although there was gold for them.
    pub missed: BTreeMap<usize, u32>,
    /// Bought without being part of the comp.
    pub wrong: u32,
    /// What the roll-down is for, as it stood at the start.
    pub target: Question,
    /// Per champion: cost, and copies left. None for those not on sale.
    pool: Vec<Option<(u8, u32)>>,
    random: Random,
    started: Option<Instant>,
    ended: Option<f32>,
}

/// Stars that so many copies make.
pub fn stars(copies: u32) -> u8 {
    match copies {
        0 => 0,
        1..3 => 1,
        3..9 => 2,
        _ => 3,
    }
}

impl Drill {
    /// None for a comp of which the shop sells nothing.
    pub fn new(store: &Store, comp: &Comp, setup: Setup, random: Random) -> Option<Self> {
        let tables = store.data.shop.as_ref()?;
        let in_comp = |name: &str| comp.board.iter().any(|unit| unit.name == name);
        let pool = store.data.champions.iter().map(|champion| {
            // Nothing above 5 gold: those few would only blur the picture.
            let copies = *tables.copies.get(usize::from(champion.cost) - 1)?;
            let sold = champion.unlock.is_none() || in_comp(&champion.name);
            sold.then_some((champion.cost, copies))
        });
        let mut pool: Vec<Option<(u8, u32)>> = pool.collect();

        // What a comp is rolled for: the cost it rerolls, or 4-costs.
        let rerolled = match coach::roll_plan(store, comp).from {
            ..=5 => 1,
            6 => 2,
            7 => 3,
            _ => 4,
        };
        let mut goals: Vec<Goal> = Vec::new();
        for unit in &comp.board {
            let champions = &store.data.champions;
            let Some(champion) = champions.iter().position(|c| c.name == unit.name) else {
                continue;
            };
            let known = goals.iter().any(|goal| goal.champion == champion);
            let Some((cost, left)) = pool[champion].as_mut().filter(|_| !known) else {
                continue;
            };
            let carry = comp.carry.as_ref() == Some(&unit.name);
            // The cheap part of the board is there by the time of a roll-down.
            let start = match (*cost).cmp(&rerolled) {
                std::cmp::Ordering::Less => 3,
                std::cmp::Ordering::Equal if rerolled < 4 => 4,
                std::cmp::Ordering::Equal => u32::from(!carry),
                std::cmp::Ordering::Greater => 0,
            };
            *left -= start;
            goals.push(Goal {
                champion,
                start,
                wanted: if unit.stars == Some(3) { 9 } else { 3 },
            });
        }
        let owned = goals.iter().map(|goal| (goal.champion, goal.start));
        let owned: BTreeMap<usize, u32> = owned.collect();

        // The carry, or else the most expensive champion still missing.
        let cost = |goal: &&Goal| store.data.champions[goal.champion].cost;
        let open = goals.iter().filter(|goal| goal.start < goal.wanted);
        let carry = open
            .clone()
            .find(|goal| comp.carry.as_ref() == Some(&store.data.champions[goal.champion].name));
        let target = carry.or_else(|| open.max_by_key(cost))?;
        let champion = &store.data.champions[target.champion];
        let target = Question {
            unit: champion.name.clone(),
            cost: champion.cost,
            stars: stars(target.wanted),
            owned: target.start,
            others: 0,
            level: setup.level,
            gold: setup.gold,
            kinds: store.on_sale(champion.cost, in_comp),
        };
        Some(Self {
            level: setup.level,
            xp: 0,
            gold: setup.gold,
            rolls: 0,
            shop: [None; SLOTS],
            goals,
            owned,
            missed: BTreeMap::new(),
            wrong: 0,
            target,
            pool,
            random,
            started: None,
            ended: None,
        })
    }

    pub fn is_running(&self) -> bool {
        self.started.is_some() && self.ended.is_none()
    }

    pub fn is_over(&self) -> bool {
        self.ended.is_some()
    }

    /// Seconds since the first roll.
    pub fn time(&self) -> f32 {
        self.ended.unwrap_or_else(|| {
            let time = |start: Instant| start.elapsed().as_secs_f32();
            self.started.map_or(0.0, time).min(SECONDS)
        })
    }

    fn owns(&self, champion: usize) -> u32 {
        self.owned.get(&champion).copied().unwrap_or(0)
    }

    fn price(&self, champion: usize) -> u32 {
        self.pool[champion].map_or(0, |(cost, _)| u32::from(cost))
    }

    /// Whether one more copy brings the comp closer.
    fn wants(&self, champion: usize) -> bool {
        let goal = self.goals.iter().find(|goal| goal.champion == champion);
        goal.is_some_and(|goal| self.owns(champion) < goal.wanted)
    }

    /// The first roll starts the clock. Returns false when nothing happened.
    pub fn roll(&mut self, store: &Store) -> bool {
        if self.is_over() || self.gold < REROLL {
            return false;
        }
        // Everything that could still have been bought was missed.
        let mut gold = self.gold;
        let mut before = self.owned.clone();
        for champion in self.shop.into_iter().flatten() {
            let price = self.price(champion);
            let goal = self.goals.iter().find(|goal| goal.champion == champion);
            let copies = before.entry(champion).or_insert(0);
            if goal.is_some_and(|goal| *copies < goal.wanted) && gold >= price {
                gold -= price;
                *copies += 1;
                *self.missed.entry(champion).or_insert(0) += 1;
            }
        }
        self.gold -= REROLL;
        self.rolls += 1;
        self.shop = self.draw(store);
        self.started.get_or_insert_with(Instant::now);
        true
    }

    /// Five slots: the cost by the odds of the level, then one of the copies
    /// of that cost that are left.
    fn draw(&mut self, store: &Store) -> [Option<usize>; SLOTS] {
        let mut shop = [None; SLOTS];
        let odds = store.data.shop.as_ref().and_then(|tables| {
            let level = usize::from(self.level).checked_sub(1)?;
            tables.odds.get(level).copied()
        });
        let Some(odds) = odds else {
            return shop;
        };
        for slot in 0..SLOTS {
            let mut point = self.random.share();
            let mut cost = 0;
            for (index, share) in (1_u8..).zip(odds) {
                if share > 0.0 {
                    cost = index;
                    if point < share {
                        break;
                    }
                }
                point -= share;
            }
            let left = |champion: usize, shop: &[Option<usize>; SLOTS]| {
                let (its_cost, copies) = self.pool[champion]?;
                let shown = shop.iter().filter(|other| **other == Some(champion));
                (its_cost == cost).then(|| copies.saturating_sub(shown.count() as u32))
            };
            let mut all = 0..self.pool.len();
            let total: u32 = all.clone().filter_map(|c| left(c, &shop)).sum();
            let mut pick = (self.random.share() * total as f32) as u32;
            let found = all.find(|champion| {
                let Some(copies) = left(*champion, &shop) else {
                    return false;
                };
                if pick < copies {
                    return true;
                }
                pick -= copies;
                false
            });
            shop[slot] = found;
        }
        shop
    }

    pub fn buy(&mut self, slot: usize) -> bool {
        let Some(champion) = self.shop.get(slot).copied().flatten() else {
            return false;
        };
        let price = self.price(champion);
        if !self.is_running() || self.gold < price {
            return false;
        }
        if !self.wants(champion) {
            self.wrong += 1;
        }
        self.gold -= price;
        *self.owned.entry(champion).or_insert(0) += 1;
        if let Some((_, left)) = &mut self.pool[champion] {
            *left = left.saturating_sub(1);
        }
        self.shop[slot] = None;
        true
    }

    /// XP that the current level takes. None at the last one.
    pub fn xp_needed(&self, store: &Store) -> Option<u32> {
        let xp = &store.data.shop.as_ref()?.xp;
        xp.get(usize::from(self.level).checked_sub(1)?).copied()
    }

    pub fn buy_xp(&mut self, store: &Store) -> bool {
        let Some(needed) = self.xp_needed(store) else {
            return false;
        };
        if !self.is_running() || self.gold < XP_STEP {
            return false;
        }
        self.gold -= XP_STEP;
        self.xp += XP_STEP;
        if self.xp >= needed {
            self.xp -= needed;
            self.level += 1;
        }
        true
    }

    /// Ends by itself when the time is up or there is nothing left to do.
    pub fn check_end(&mut self) {
        if !self.is_running() {
            return;
        }
        let useful = self.shop.into_iter().flatten();
        let buyable = useful.filter(|c| self.wants(*c) && self.gold >= self.price(*c));
        let stuck = self.gold < REROLL && buyable.count() == 0;
        let done = self.goals.iter().all(|goal| !self.wants(goal.champion));
        if self.time() >= SECONDS || stuck || done {
            self.finish();
        }
    }

    pub fn finish(&mut self) {
        if self.is_running() {
            self.ended = Some(self.time());
        }
    }

    pub fn missed_copies(&self) -> u32 {
        self.missed.values().sum()
    }

    /// Whether the target got its stars, and how often that happens when
    /// nothing is missed and all gold goes into it.
    pub fn verdict(&self, store: &Store) -> Option<(bool, f32)> {
        let champions = &store.data.champions;
        let target = champions.iter().position(|c| c.name == self.target.unit)?;
        let hit = stars(self.owns(target)) >= self.target.stars;
        Some((hit, chance(store.data.shop.as_ref()?, &self.target)?))
    }
}

/// The level a comp rolls at, with full interest in the bank.
pub fn usual_setup(store: &Store, comp: &Comp) -> Setup {
    Setup {
        level: coach::roll_plan(store, comp).from,
        gold: 50,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn drill(store: &Store, seed: u64) -> Drill {
        let comp = &store.comps[0];
        Drill::new(store, comp, usual_setup(store, comp), Random::new(seed)).unwrap()
    }

    fn index(store: &Store, name: &str) -> usize {
        let champions = &store.data.champions;
        champions.iter().position(|c| c.name == name).unwrap()
    }

    #[test]
    fn every_comp_can_be_practised() {
        let store = Store::for_tests();
        for comp in &store.comps {
            let setup = usual_setup(&store, comp);
            let mut drill = Drill::new(&store, comp, setup, Random::new(7)).unwrap();
            assert!(drill.roll(&store));
            assert!(drill.shop.iter().all(Option::is_some), "{}", comp.name);
            assert!(drill.target.missing() > 0, "{}", comp.name);
        }
    }

    #[test]
    fn gold_copies_and_the_pool_add_up() {
        let store = Store::for_tests();
        let mut drill = drill(&store, 3);
        assert!(!drill.buy(0), "the clock has not started");
        assert!(drill.roll(&store));
        assert_eq!(drill.gold, 48);
        let champion = drill.shop[2].unwrap();
        let (price, had) = (drill.price(champion), drill.owns(champion));
        let left = drill.pool[champion].unwrap().1;
        assert!(drill.buy(2));
        assert!(!drill.buy(2), "sold out");
        assert_eq!(drill.gold, 48 - price);
        assert_eq!(drill.owns(champion), had + 1);
        assert_eq!(drill.pool[champion].unwrap().1, left - 1);
        while drill.roll(&store) {}
        assert!(drill.gold < REROLL);
        drill.shop = [None; SLOTS];
        drill.check_end();
        assert!(drill.is_over());
        assert!(!drill.roll(&store) && !drill.buy_xp(&store));
    }

    #[test]
    fn rolling_past_a_wanted_copy_counts_as_missed() {
        let store = Store::for_tests();
        let mut drill = drill(&store, 5);
        assert!(drill.roll(&store));
        let wanted = index(&store, &drill.target.unit);
        let missing = drill.target.missing();
        let other = (0..store.data.champions.len())
            .find(|c| drill.goals.iter().all(|goal| goal.champion != *c))
            .unwrap();
        drill.gold = 100;
        drill.missed.clear();
        drill.shop = [Some(wanted), Some(other), Some(wanted), None, None];
        assert!(drill.roll(&store));
        assert_eq!(drill.missed_copies(), missing.min(2));
        // Without gold for it there was no choice.
        drill.gold = REROLL;
        drill.missed.clear();
        drill.shop = [None; SLOTS];
        drill.shop[0] = Some(wanted);
        let cheap = drill.price(wanted) <= REROLL;
        assert!(drill.roll(&store));
        assert_eq!(drill.missed_copies() > 0, cheap);
        // Buying what the comp does not need is counted as well.
        drill.gold = 10;
        drill.shop[0] = Some(other);
        assert!(drill.buy(0));
        assert_eq!(drill.wrong, 1);
    }

    #[test]
    fn xp_leads_to_the_next_level() {
        let store = Store::for_tests();
        let mut drill = drill(&store, 9);
        assert!(drill.roll(&store));
        let (level, needed) = (drill.level, drill.xp_needed(&store).unwrap());
        drill.gold = 300;
        for _ in 0..needed.div_ceil(XP_STEP) {
            assert!(drill.buy_xp(&store));
        }
        assert_eq!(drill.level, level + 1);
        assert!(drill.xp < XP_STEP);
    }

    /// The shops here and the calculator must agree about the chances.
    #[test]
    fn shops_follow_the_odds_of_the_calculator() {
        let store = Store::for_tests();
        let comp = &store.comps[0];
        let setup = Setup { level: 8, gold: 30 };
        let mut champions = store.data.champions.iter();
        let unit = champions.position(|c| c.cost == 4 && c.unlock.is_none());
        let unit = unit.unwrap();
        let name = &store.data.champions[unit].name;
        let has = |name: &str| comp.board.iter().any(|other| other.name == name);
        let asked = Question {
            unit: name.clone(),
            cost: 4,
            stars: 1,
            owned: 0,
            others: 0,
            level: 8,
            gold: 30,
            kinds: store.on_sale(4, has),
        };
        let expected = chance(store.data.shop.as_ref().unwrap(), &asked).unwrap();
        let copies = store.data.shop.as_ref().unwrap().copies;
        let tries: u16 = 3000;
        let mut hits: u16 = 0;
        for seed in 0..tries {
            let random = Random::new(u64::from(seed) * 7919 + 13);
            let mut drill = Drill::new(&store, comp, setup, random).unwrap();
            // Copies already on the board would change the pool.
            for (cost, left) in drill.pool.iter_mut().flatten() {
                *left = copies[usize::from(*cost) - 1];
            }
            // The copy itself costs 4, so the last rolls are not for it.
            while drill.gold >= REROLL + 4 && drill.roll(&store) {
                if drill.shop.contains(&Some(unit)) {
                    hits += 1;
                    break;
                }
            }
        }
        let found = f32::from(hits) / f32::from(tries);
        assert!((found - expected).abs() < 0.03, "{found} {expected}");
    }
}
