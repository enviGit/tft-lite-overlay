//! Works out which champions are on the board from the trait panel. The models
//! have no names on screen, but few champions share the same traits.

use std::collections::BTreeSet;

use crate::model::{DataSet, Roi};

/// Names of active traits start further right, after a box with the count.
/// Both values are fractions of the screen height.
const ACTIVE_FROM: f32 = 0.133;
const COLUMN_GAP: f32 = 0.012;

/// Level 11 and a Tactician's Crown.
const MAX_UNITS: usize = 12;
/// A safety net; real panels take a few thousand steps at most.
const MAX_STEPS: u32 = 60_000;
/// Up to this board size the cheapest explanation is nearly always right.
/// Later only champions found in every explanation count.
const TRUST_CHEAPEST: usize = 5;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SeenTrait {
    /// Index into `data.traits`.
    pub index: usize,
    pub active: bool,
}

/// `names` are trait indices with the left edge of the name, as a fraction of
/// the captured image; `size` is the size of that image.
pub fn read_panel(names: &[(usize, f32)], roi: Roi, size: (u32, u32)) -> Vec<SeenTrait> {
    let aspect = (size.0 as f32 / roi.w) / (size.1 as f32 / roi.h);
    let lefts: Vec<f32> = names
        .iter()
        .map(|(_, left)| (left * roi.w + roi.x) * aspect)
        .collect();
    let min = lefts.iter().copied().fold(f32::MAX, f32::min);
    let max = lefts.iter().copied().fold(0.0, f32::max);
    // Two columns show the border even if the game's interface is scaled.
    let border = if max - min > COLUMN_GAP {
        (min + max) / 2.0
    } else {
        ACTIVE_FROM
    };
    names
        .iter()
        .zip(lefts)
        .map(|((index, _), left)| SeenTrait {
            index: *index,
            active: left > border,
        })
        .collect()
}

struct Unit {
    champion: usize,
    cost: u32,
    /// Positions in `Search::bounds`.
    traits: Vec<usize>,
}

struct Search {
    units: Vec<Unit>,
    /// How many champions each seen trait has: at least and at most.
    bounds: Vec<(u8, u8)>,
    have: Vec<u8>,
    board: Vec<usize>,
    /// The smallest boards found, with their cost.
    found: Vec<(Vec<usize>, u32)>,
    smallest: usize,
    steps: u32,
}

/// A board that explains the panel: champions by index, and their total cost.
type Found = (BTreeSet<usize>, u32);

/// Names of the champions that have to be on the board. `before` is what was
/// known to be there; it settles which of several explanations is right.
/// `unread` are traits that were there but could not be read.
pub fn infer(
    data: &DataSet,
    seen: &[SeenTrait],
    unread: usize,
    before: &BTreeSet<String>,
) -> BTreeSet<String> {
    if seen.is_empty() {
        return BTreeSet::new();
    }
    // With a trait known to be missing, an explanation without it is wrong.
    let mut found = match unread {
        0 => explain(data, seen),
        _ => Vec::new(),
    };
    if found.is_empty() {
        found = explain_with_one_mistake(data, seen);
    }
    certain(&found, |champion| {
        before.contains(&data.champions[champion].name)
    })
    .into_iter()
    .map(|champion| data.champions[champion].name.clone())
    .collect()
}

/// One trait that OCR missed or put in the wrong column spoils the whole
/// panel, so such mistakes are tried. Missed names are common; the column is
/// rarely wrong, so it is blamed only when nothing is missing.
fn explain_with_one_mistake(data: &DataSet, seen: &[SeenTrait]) -> Vec<Found> {
    let missed = (0..data.traits.len())
        .filter(|index| seen.iter().all(|other| other.index != *index))
        .map(|index| {
            let mut panel = seen.to_vec();
            panel.push(SeenTrait {
                index,
                active: false,
            });
            panel
        });
    let found = smallest(missed.flat_map(|panel| explain(data, &panel)).collect());
    if !found.is_empty() {
        return found;
    }
    let misplaced = (0..seen.len()).map(|at| {
        let mut panel = seen.to_vec();
        panel[at].active = !panel[at].active;
        panel
    });
    smallest(misplaced.flat_map(|panel| explain(data, &panel)).collect())
}

fn smallest(mut found: Vec<Found>) -> Vec<Found> {
    let size = found.iter().map(|(board, _)| board.len()).min();
    found.retain(|(board, _)| Some(board.len()) == size);
    found
}

/// Champions common to the best explanations.
fn certain(found: &[Found], known: impl Fn(usize) -> bool) -> BTreeSet<usize> {
    let kept = |board: &BTreeSet<usize>| board.iter().filter(|unit| known(**unit)).count();
    let most = found.iter().map(|(board, _)| kept(board)).max();
    let familiar = || found.iter().filter(|(board, _)| Some(kept(board)) == most);
    let cheapest = familiar().map(|(_, cost)| *cost).min();
    let mut boards = familiar()
        .filter(|(board, cost)| board.len() > TRUST_CHEAPEST || Some(*cost) == cheapest)
        .map(|(board, _)| board);
    let Some(first) = boards.next() else {
        return BTreeSet::new();
    };
    boards.fold(first.clone(), |common, board| &common & board)
}

/// The smallest boards that give exactly these traits. Empty when there are
/// none, for example with an emblem or a misread trait.
fn explain(data: &DataSet, seen: &[SeenTrait]) -> Vec<Found> {
    let mut names: Vec<&str> = Vec::new();
    let mut bounds = Vec::new();
    for seen in seen {
        let Some(mut info) = data.traits.get(seen.index) else {
            continue;
        };
        let mut active = seen.active;
        if let Some(base) = &info.upgrade_of {
            let Some(found) = data.traits.iter().find(|t| t.name == *base) else {
                continue;
            };
            (info, active) = (found, true);
        }
        if info.varies || names.contains(&info.name.as_str()) {
            continue;
        }
        names.push(&info.name);
        bounds.push(match info.thresholds[..] {
            [] => (1, u8::MAX),
            [1] => (1, 1),
            [first, ..] if active => (first, u8::MAX),
            [first, ..] => (1, first.saturating_sub(1).max(1)),
        });
    }
    let varies = |name: &str| data.traits.iter().any(|t| t.varies && t.name == name);
    let units = data
        .champions
        .iter()
        .enumerate()
        .filter_map(|(champion, info)| {
            let traits: Option<Vec<usize>> = info
                .traits
                .iter()
                .filter(|name| !varies(name))
                .map(|name| names.iter().position(|seen| seen == name))
                .collect();
            Some(Unit {
                champion,
                cost: info.cost.into(),
                traits: traits.filter(|traits| !traits.is_empty())?,
            })
        })
        .collect();
    let mut search = Search {
        units,
        have: vec![0; bounds.len()],
        bounds,
        board: Vec::new(),
        found: Vec::new(),
        smallest: MAX_UNITS,
        steps: 0,
    };
    if search.bounds.is_empty() {
        return Vec::new();
    }
    search.run(&mut Vec::new());
    if search.steps > MAX_STEPS {
        return Vec::new();
    }
    let Search { units, found, .. } = search;
    found
        .into_iter()
        .map(|(board, cost)| {
            (
                board.iter().map(|unit| units[*unit].champion).collect(),
                cost,
            )
        })
        .collect()
}

impl Search {
    fn run(&mut self, tried: &mut Vec<usize>) {
        self.steps += 1;
        if self.steps > MAX_STEPS {
            return;
        }
        // Branch on the unexplained trait with the fewest candidates.
        let open = (0..self.bounds.len())
            .filter(|at| self.have[*at] < self.bounds[*at].0)
            .min_by_key(|at| self.units.iter().filter(|u| u.traits.contains(at)).count());
        let Some(open) = open else {
            if self.board.len() < self.smallest {
                self.smallest = self.board.len();
                self.found.clear();
            }
            let cost = self.board.iter().map(|unit| self.units[*unit].cost).sum();
            self.found.push((self.board.clone(), cost));
            return;
        };
        if self.board.len() >= self.smallest {
            return;
        }
        let before = tried.len();
        for unit in 0..self.units.len() {
            let traits = &self.units[unit].traits;
            if !traits.contains(&open)
                || tried.contains(&unit)
                || self.board.contains(&unit)
                || traits.iter().any(|at| self.have[*at] >= self.bounds[*at].1)
            {
                continue;
            }
            self.change(unit, 1);
            self.board.push(unit);
            self.run(tried);
            self.board.pop();
            self.change(unit, -1);
            // Every board with this champion has been looked at.
            tried.push(unit);
        }
        tried.truncate(before);
    }

    fn change(&mut self, unit: usize, by: i8) {
        for at in &self.units[unit].traits {
            self.have[*at] = self.have[*at].saturating_add_signed(by);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::store::embedded;

    fn board(panel: &[(&str, bool)]) -> Vec<String> {
        board_after(panel, &[])
    }

    fn board_after(panel: &[(&str, bool)], before: &[&str]) -> Vec<String> {
        let data = embedded();
        let before = before.iter().map(|name| (*name).to_owned()).collect();
        let seen: Vec<SeenTrait> = panel
            .iter()
            .map(|(name, active)| SeenTrait {
                index: data.traits.iter().position(|t| t.name == *name).unwrap(),
                active: *active,
            })
            .collect();
        infer(&data, &seen, 0, &before).into_iter().collect()
    }

    /// Both panels come from a recorded game of set 19.
    #[test]
    fn explains_panels_from_a_real_game() {
        let round_2_3 = [
            ("Indie", true),
            ("K/DA", true),
            ("Encore", true),
            ("Heartsteel", true),
            ("Collab", false),
            ("Prodigy", false),
            ("Bodyguard", false),
        ];
        assert_eq!(
            board(&round_2_3),
            ["Ezreal", "Lillia", "Neeko", "Seraphine"]
        );
        let round_3_3 = [
            ("Rising Star", true),
            ("K/DA", true),
            ("Encore", false),
            ("Prodigy", false),
            ("Juggernaut", false),
            ("Bodyguard", false),
            ("Renegade", false),
            ("Collab", false),
        ];
        assert_eq!(
            board(&round_3_3),
            ["Evelynn", "Gragas", "Lillia", "Neeko", "Seraphine"]
        );
    }

    #[test]
    fn says_nothing_when_the_panel_makes_no_sense() {
        assert!(board(&[]).is_empty());
    }

    #[test]
    fn one_missed_trait_does_not_lose_the_whole_board() {
        // The 3-3 panel without Prodigy, which here only Neeko has.
        let missed = [
            ("Rising Star", true),
            ("K/DA", true),
            ("Encore", false),
            ("Juggernaut", false),
            ("Bodyguard", false),
            ("Renegade", false),
        ];
        let found = board_after(
            &missed,
            &["Evelynn", "Gragas", "Lillia", "Neeko", "Seraphine"],
        );
        assert!(found.len() >= 3, "{found:?}");
        // Yunara with Jax: Ionic Spark was not read.
        let yunara = [("Swiftstriker", true), ("Bodyguard", false), ("EDM", false)];
        let found = board_after(&yunara, &["Jax", "Yunara"]);
        assert_eq!(found, ["Jax", "Yunara"]);
    }

    #[test]
    fn what_was_there_before_settles_a_tie() {
        let data = embedded();
        // Elise and Shyvana share all their traits.
        let traits = |name: &str| {
            let champion = data.champions.iter().find(|c| c.name == name).unwrap();
            champion.traits.clone()
        };
        assert_eq!(traits("Elise"), traits("Shyvana"));
        let names = traits("Elise");
        let panel: Vec<(&str, bool)> = names.iter().map(|name| (name.as_str(), false)).collect();
        assert_eq!(board(&panel), ["Elise"]);
        assert_eq!(board_after(&panel, &["Shyvana"]), ["Shyvana"]);
    }

    #[test]
    fn every_pair_of_cheap_champions_is_quick_and_never_empty() {
        let data = embedded();
        let cheap: Vec<_> = data.champions.iter().filter(|c| c.cost <= 2).collect();
        let (mut right, mut all) = (0, 0);
        for (at, a) in cheap.iter().enumerate() {
            for b in &cheap[at + 1..] {
                let names: BTreeSet<&String> = a.traits.iter().chain(&b.traits).collect();
                let seen: Vec<SeenTrait> = names
                    .into_iter()
                    .map(|name| {
                        let index = data.traits.iter().position(|t| t.name == *name).unwrap();
                        let count = [a, b].iter().filter(|c| c.traits.contains(name)).count();
                        let first = data.traits[index].thresholds.first().copied();
                        SeenTrait {
                            index,
                            active: count >= first.unwrap_or(1).into(),
                        }
                    })
                    .collect();
                all += 1;
                let board = infer(&data, &seen, 0, &BTreeSet::new());
                right += usize::from(
                    board.len() == 2 && board.contains(&a.name) && board.contains(&b.name),
                );
            }
        }
        println!("pairs recognised: {right} of {all}");
        assert!(right * 100 >= all * 95);
    }

    #[test]
    fn active_traits_are_told_by_their_position() {
        // Left edges measured in a 1920x1080 recording.
        let roi = Roi::new(0.0, 0.18, 0.16, 0.62);
        let size = (614, 1339);
        let active = |lefts: &[f32]| -> Vec<bool> {
            let names: Vec<(usize, f32)> = lefts.iter().map(|x| (0, x / 614.0)).collect();
            read_panel(&names, roi, size)
                .iter()
                .map(|seen| seen.active)
                .collect()
        };
        assert_eq!(active(&[313.0, 262.0, 262.0]), [true, false, false]);
        assert_eq!(active(&[313.0, 313.0]), [true, true]);
        assert_eq!(active(&[262.0]), [false]);
    }
}
