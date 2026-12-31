//! Turns what is known about the game into what to do next. Plain rules over
//! the guide, the shop odds and the last scan: nothing here looks at the game.

use crate::{
    hints::Hint,
    model::{Comp, Round, TempoPlan},
    odds::{Calculator, Question, XP_STEP, chance},
    store::Store,
    suggest::{Opener, evaluate, guide_holder},
};

/// Gold that pays the most interest.
const BANK: u32 = 50;
/// Below this chance a goal is too far away to be worth a word.
const LONG_SHOT: f32 = 0.1;
/// More items at once would only hide the rest.
const BUILDS: usize = 2;

#[derive(Debug, Clone, PartialEq)]
pub enum Advice {
    /// A payout or an unlock that the last scan found.
    Hint(Hint),
    /// Champions of the plan that are in the shop, missing ones first.
    Buy(Vec<String>),
    /// The components are there; `holder` is who the guide gives it to.
    Build {
        item: String,
        holder: Option<String>,
    },
    /// The plan has a higher level by now. `missing` is the gold still needed.
    Level { to: u8, price: u32, missing: u32 },
    /// Roll with `spend` gold and leave `keep` in the bank.
    Roll {
        unit: String,
        stars: u8,
        chance: f32,
        spend: u32,
        keep: u32,
    },
    /// So much gold is missing to the highest interest.
    Save { missing: u32 },
}

pub fn tempo<'a>(store: &'a Store, comp: &Comp) -> Option<&'a TempoPlan> {
    let id = comp.tempo.as_ref()?;
    store.data.tempo.iter().find(|plan| plan.id == *id)
}

/// The most urgent thing first.
pub fn advise(
    store: &Store,
    index: usize,
    opener: &Opener,
    calculator: &Calculator,
    round: Option<Round>,
    hints: &[Hint],
) -> Vec<Advice> {
    let Some(comp) = store.comps.get(index) else {
        return Vec::new();
    };
    let (hands, others): (Vec<&Hint>, Vec<&Hint>) =
        hints.iter().partition(|hint| matches!(hint, Hint::Hand(_)));
    // Buying or rolling would break a hand that pays out.
    let free = hands.is_empty();
    let mut advice: Vec<Advice> = hands.into_iter().cloned().map(Advice::Hint).collect();

    let found = evaluate(store, opener, index, comp);
    if free && !found.buy.is_empty() {
        let mut units = found.buy;
        units.sort_by_key(|unit| opener.has(unit));
        advice.push(Advice::Buy(units));
    }
    let level = level_up(store, comp, calculator, round);
    let now = matches!(level, Some(Advice::Level { missing: 0, .. }));
    if now {
        advice.extend(level.clone());
    }
    advice.extend(found.craft.into_iter().take(BUILDS).map(|item| {
        let holder = guide_holder(comp, &item);
        Advice::Build { item, holder }
    }));
    if !now {
        // Saving for a level and rolling exclude each other.
        advice.extend(level.or_else(|| roll(store, comp, opener, calculator).filter(|_| free)));
    }
    advice.extend(others.into_iter().cloned().map(Advice::Hint));
    advice
}

/// None when the level is right, or when it or the round is not known.
fn level_up(
    store: &Store,
    comp: &Comp,
    calculator: &Calculator,
    round: Option<Round>,
) -> Option<Advice> {
    let line = tempo(store, comp)?.main_line()?;
    let to = line.steps.get(line.current(round?)?)?.level;
    let level = calculator.level.or(calculator.screen.level)?;
    if level >= to {
        return None;
    }
    let steps = usize::from(level).checked_sub(1)?..usize::from(to) - 1;
    let needed: u32 = store.data.shop.as_ref()?.xp.get(steps)?.iter().sum();
    // XP belongs to the level on the screen, not to one set by hand.
    let xp = calculator.screen.xp.filter(|_| calculator.level.is_none());
    let price = needed.saturating_sub(xp.unwrap_or(0)).div_ceil(XP_STEP) * XP_STEP;
    let gold = calculator.gold.or(calculator.screen.gold)?;
    Some(Advice::Level {
        to,
        price,
        missing: price.saturating_sub(gold),
    })
}

/// How a comp rolls: from which level, what stays in the bank, and the least
/// gold worth spending.
pub struct RollPlan {
    pub from: u8,
    pub keep: u32,
    pub least: u32,
}

/// Rerolls spend what is above the highest interest from their level on; the
/// others save until level 8 and spend it all there.
pub fn roll_plan(store: &Store, comp: &Comp) -> RollPlan {
    let (from, keep, least) = match tempo(store, comp).map(|plan| plan.id.as_str()) {
        Some("reroll1") => (5, BANK, 2),
        Some("reroll2") => (6, BANK, 2),
        Some("reroll3") => (7, BANK, 2),
        _ => (8, 0, 20),
    };
    RollPlan { from, keep, least }
}

fn roll(store: &Store, comp: &Comp, opener: &Opener, calculator: &Calculator) -> Option<Advice> {
    if !calculator.knows_gold() {
        return None;
    }
    tempo(store, comp)?;
    let RollPlan { from, keep, least } = roll_plan(store, comp);
    let question = calculator.question(store, comp, |unit| opener.has(unit))?;
    let spend = question.gold.saturating_sub(keep);
    if question.level < from || question.missing() == 0 || spend < least {
        let missing = BANK.saturating_sub(question.gold);
        return (missing > 0).then_some(Advice::Save { missing });
    }
    let tables = store.data.shop.as_ref()?;
    let mut asked = Question {
        gold: spend,
        ..question
    };
    let mut likely = chance(tables, &asked)?;
    if asked.owned == 0 && likely < LONG_SHOT {
        // The first copy is what this gold is really for.
        asked.stars = 1;
        likely = chance(tables, &asked)?;
    }
    Some(Advice::Roll {
        chance: likely,
        unit: asked.unit,
        stars: asked.stars,
        spend,
        keep,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::odds::Purse;

    fn at(level: u8, xp: u32, gold: u32) -> Calculator {
        Calculator {
            screen: Purse {
                level: Some(level),
                xp: Some(xp),
                gold: Some(gold),
            },
            ..Calculator::default()
        }
    }

    fn comp(store: &Store, tempo: &str) -> usize {
        let wanted = |comp: &Comp| comp.tempo.as_deref() == Some(tempo);
        store.comps.iter().position(wanted).unwrap()
    }

    fn ask(tempo: &str, calculator: &Calculator, stage: u8, round: u8) -> Vec<Advice> {
        let store = Store::for_tests();
        let round = Some(Round { stage, round });
        let index = comp(&store, tempo);
        advise(&store, index, &Opener::default(), calculator, round, &[])
    }

    #[test]
    fn levels_when_the_plan_says_so() {
        // Level 5 needs 20 XP, 6 are there: four clicks.
        let level = |missing| {
            vec![Advice::Level {
                to: 6,
                price: 16,
                missing,
            }]
        };
        assert_eq!(ask("reroll2", &at(5, 6, 30), 3, 2), level(0));
        assert_eq!(ask("reroll2", &at(5, 6, 10), 3, 2), level(6));
        // Two levels behind: both have to be paid.
        let behind = ask("reroll2", &at(4, 0, 40), 3, 2);
        assert!(matches!(behind[..], [Advice::Level { price: 32, .. }]));
    }

    #[test]
    fn rerolls_keep_the_interest() {
        let rolled = ask("reroll2", &at(6, 0, 62), 3, 3);
        let [
            Advice::Roll {
                spend,
                keep,
                chance,
                ..
            },
        ] = &rolled[..]
        else {
            panic!("{rolled:?}");
        };
        assert_eq!((*spend, *keep), (12, 50));
        assert!(*chance > 0.0 && *chance < 1.0);
        let saving = vec![Advice::Save { missing: 9 }];
        assert_eq!(ask("reroll2", &at(6, 0, 41), 3, 3), saving);
        // Other comps save on level 7 and spend everything on level 8.
        assert!(ask("fast", &at(7, 0, 55), 3, 6).is_empty());
        let down = ask("fast", &at(8, 0, 40), 4, 2);
        assert!(matches!(
            down[..],
            [Advice::Roll {
                spend: 40,
                keep: 0,
                ..
            }]
        ));
    }

    #[test]
    fn a_hopeless_goal_becomes_the_first_copy() {
        let few = ask("reroll2", &at(6, 0, 56), 3, 3);
        assert!(matches!(few[..], [Advice::Roll { stars: 1, .. }]));
        let many = ask("reroll2", &at(6, 0, 150), 3, 3);
        assert!(matches!(many[..], [Advice::Roll { stars: 2, .. }]));
    }

    #[test]
    fn nothing_is_made_up_without_a_scan() {
        assert!(ask("reroll2", &Calculator::default(), 3, 2).is_empty());
    }

    #[test]
    fn a_paying_hand_comes_first_and_stops_shopping() {
        let store = Store::for_tests();
        let index = comp(&store, "reroll2");
        let unit = store.comps[index].board[0].name.clone();
        let opener = Opener {
            shop: [unit.clone()].into(),
            ..Opener::default()
        };
        let round = Some(Round { stage: 3, round: 3 });
        let purse = at(6, 0, 62);
        let calm = advise(&store, index, &opener, &purse, round, &[]);
        assert_eq!(calm[0], Advice::Buy(vec![unit]));
        assert!(matches!(calm[1], Advice::Roll { .. }));
        let hand = Hint::Hand("four");
        let paid = advise(
            &store,
            index,
            &opener,
            &purse,
            round,
            std::slice::from_ref(&hand),
        );
        assert_eq!(paid, [Advice::Hint(hand)]);
    }

    #[test]
    fn ready_items_go_to_their_holder() {
        let store = Store::for_tests();
        let index = comp(&store, "reroll2");
        let comp = &store.comps[index];
        let carry = comp.carry.clone().unwrap();
        let items = &comp.board.iter().find(|u| u.name == carry).unwrap().items;
        let item = items.iter().find(|item| store.recipe(item).is_some());
        let item = item.unwrap().clone();
        let mut opener = Opener::default();
        for part in store.recipe(&item).unwrap() {
            let held = opener.items.get(part).copied().unwrap_or(0);
            opener.set_item(part, held + 1);
        }
        let found = advise(&store, index, &opener, &Calculator::default(), None, &[]);
        let expected = Advice::Build {
            item,
            holder: Some(carry),
        };
        assert!(found.contains(&expected), "{found:?}");
    }
}
