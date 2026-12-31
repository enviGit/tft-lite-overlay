//! Plain data types mirrored by `data/set19.json` and the user settings file.

use std::collections::{BTreeMap, BTreeSet};

use serde::{Deserialize, Serialize};

use crate::lang::{Lang, Text};

pub const BOARD_ROWS: usize = 4;
pub const BOARD_COLS: usize = 7;

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub enum Tier {
    S,
    A,
    B,
    C,
    D,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CompOrigin {
    #[default]
    BunnyMuffins,
    TftAcademy,
}

impl Tier {
    pub const ALL: [Tier; 5] = [Tier::S, Tier::A, Tier::B, Tier::C, Tier::D];

    pub fn label(self) -> &'static str {
        match self {
            Tier::S => "S",
            Tier::A => "A",
            Tier::B => "B",
            Tier::C => "C",
            Tier::D => "D",
        }
    }

    pub fn from_label(label: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|tier| tier.label() == label)
    }

    /// S = 5 down to D = 1, so that tiers can be averaged.
    pub fn score(self) -> f32 {
        5.0 - self as u8 as f32
    }

    /// The letter of [`grade`].
    pub fn from_score(score: f32) -> Self {
        Self::from_label(&grade(score)[..1]).unwrap_or(Self::D)
    }
}

/// Nearest grade with a plus or minus, a third of a tier apart.
pub fn grade(score: f32) -> &'static str {
    const GRADES: [&str; 13] = [
        "D", "D+", "C-", "C", "C+", "B-", "B", "B+", "A-", "A", "A+", "S-", "S",
    ];
    let step = ((score - 1.0) * 3.0).round().clamp(0.0, 12.0);
    GRADES[step as usize]
}

/// A round such as 3-2, as the game shows it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub struct Round {
    pub stage: u8,
    pub round: u8,
}

impl Round {
    /// Finds "3-2" in text read from the screen.
    pub fn find(text: &str) -> Option<Self> {
        let chars: Vec<char> = text.chars().filter(|c| !c.is_whitespace()).collect();
        let digit = |at: usize| chars.get(at).and_then(|c| c.to_digit(10));
        (0..chars.len()).find_map(|at| {
            // OCR may return any of the longer dashes.
            let dash = matches!(
                chars.get(at + 1)?,
                '-' | '\u{2010}'..='\u{2015}' | '\u{2212}'
            );
            let (stage, round) = (digit(at)?, digit(at + 2)?);
            let alone = (at == 0 || digit(at - 1).is_none()) && digit(at + 3).is_none();
            (dash && alone && (1..=9).contains(&stage) && (1..=7).contains(&round)).then_some(
                Self {
                    stage: stage as u8,
                    round: round as u8,
                },
            )
        })
    }

    /// Rounds that open with a choice of augments.
    pub fn has_augments(self) -> bool {
        matches!((self.stage, self.round), (2, 1) | (3, 2) | (4, 2))
    }

    /// Start of a levelling step, which may also be a whole stage: "5+".
    pub fn of_step(text: &str) -> Option<Self> {
        Self::find(text).or_else(|| {
            let stage = text.split('+').next()?.parse().ok()?;
            Some(Self { stage, round: 1 })
        })
    }
}

impl std::fmt::Display for Round {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}-{}", self.stage, self.round)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Mode {
    #[default]
    Ranked,
    DoubleUp,
}

#[derive(Debug, Clone, Deserialize)]
pub struct DataSet {
    pub schema: u32,
    pub set: u32,
    pub data_version: String,
    pub updated: String,
    pub augments: Vec<Augment>,
    pub champions: Vec<Champion>,
    pub traits: Vec<Trait>,
    pub items: Vec<Item>,
    pub comps: Vec<Comp>,
    pub tempo: Vec<TempoPlan>,
    #[serde(default)]
    pub encounters: Vec<Encounter>,
    pub shop: Option<ShopTables>,
    #[serde(default)]
    pub payouts: Vec<Payout>,
    /// Loot orbs and augments, in the same form.
    #[serde(default)]
    pub rewards: Vec<Payout>,
}

impl DataSet {
    /// Riot's number of the patch: 16.24 of 16.24.1.
    pub fn riot_patch(&self) -> String {
        let mut parts = self.data_version.split('.');
        let (major, minor) = (parts.next(), parts.next());
        [major, minor].map(Option::unwrap_or_default).join(".")
    }
}

/// Rewards of a trait or champion that collects something.
#[derive(Debug, Clone, Deserialize)]
pub struct Payout {
    pub key: String,
    pub steps: Vec<PayoutStep>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct PayoutStep {
    /// How much has to be collected.
    pub from: u32,
    /// Names the step where there is nothing to count, like a hand of cards.
    pub hand: Option<String>,
    /// One of these is given.
    pub options: Vec<PayoutOption>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct PayoutOption {
    /// 0 when the game does not say.
    pub chance: f32,
    pub loot: Vec<Drop>,
}

/// A certain item or champion by id, or a kind of thing.
#[derive(Debug, Clone, Deserialize)]
pub struct Drop {
    pub id: Option<String>,
    pub kind: Option<String>,
    /// Cost of a random champion.
    pub cost: Option<u8>,
    pub count: u32,
}

/// How the shop works in this set. Lists start at level or cost 1.
#[derive(Debug, Clone, Deserialize)]
pub struct ShopTables {
    /// Chance of each cost in one slot, per level.
    pub odds: Vec<[f32; 5]>,
    /// Copies of each champion, and the number of champions, per cost.
    pub copies: [u32; 5],
    pub champions: [u32; 5],
    /// XP from each level to the next.
    pub xp: Vec<u32>,
}

/// What a game opens with, the same for all players.
#[derive(Debug, Clone, Deserialize)]
pub struct Encounter {
    pub id: String,
    pub name: String,
    pub about: String,
    /// None for those that change little for the choice of a comp.
    pub favours: Option<Favour>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Favour {
    GoldAugments,
    PrismaticAugments,
    Reroll1,
    Reroll2,
    Reroll3,
    Reroll,
    Levels,
    Emblems,
    Items,
}

impl Favour {
    /// The only tier of augments offered in such a game.
    pub fn rarity(self) -> Option<&'static str> {
        match self {
            Self::GoldAugments => Some("Gold"),
            Self::PrismaticAugments => Some("Prismatic"),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, Deserialize)]
pub struct Augment {
    pub id: String,
    pub name: String,
    pub name_pl: Option<String>,
    /// Ids that tier list sites use for the same augment.
    #[serde(default)]
    pub aliases: Vec<String>,
    /// Address of the icon, for augments that Data Dragon has none for.
    pub icon: Option<String>,
    /// Silver, Gold or Prismatic.
    pub rarity: Option<String>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct Item {
    pub id: String,
    pub name: String,
    pub name_pl: Option<String>,
    /// Ids of the two components.
    pub recipe: Option<[String; 2]>,
}

impl Item {
    pub fn is_component(&self) -> bool {
        self.kind() == Some(ItemKind::Component)
    }

    /// None for things that do not matter to a comp, such as removers.
    pub fn kind(&self) -> Option<ItemKind> {
        let has = |part: &str| self.id.contains(part);
        if self.id.starts_with("DA_Component_") {
            Some(ItemKind::Component)
        } else if has("Chest") {
            None
        } else if has("Artifact") {
            Some(ItemKind::Artifact)
        } else if has("Radiant") {
            Some(ItemKind::Radiant)
        } else if has("Emblem") {
            Some(ItemKind::Emblem)
        } else if has("ChampionDuplicator") {
            Some(ItemKind::Duplicator)
        } else {
            self.recipe.is_some().then_some(ItemKind::Finished)
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ItemKind {
    Component,
    Finished,
    Artifact,
    Radiant,
    Emblem,
    Duplicator,
}

impl ItemKind {
    /// Worn by a champion for the rest of the game, so it is never used up.
    pub fn is_worn(self) -> bool {
        !matches!(self, Self::Component | Self::Duplicator)
    }
}

/// How a champion does with one item.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ItemFit {
    pub unit: String,
    pub games: u32,
    /// Average placement with the item, lower is better.
    pub average: f32,
    /// How much better that is than the champion's usual placement. Small
    /// samples are pulled towards zero.
    pub gain: f32,
}

#[derive(Debug, Clone, Deserialize)]
pub struct Champion {
    pub id: String,
    pub name: String,
    pub name_pl: Option<String>,
    pub cost: u8,
    pub traits: Vec<String>,
    /// None for champions that are in the shop from the start.
    pub unlock: Option<Unlock>,
}

/// What has to happen before a champion shows up in the shop.
#[derive(Debug, Clone, Deserialize)]
pub struct Unlock {
    pub text: String,
    pub text_pl: Option<String>,
    /// The player's level that is needed as well.
    pub level: Option<u8>,
    /// The condition, where a scan can check it.
    pub needs: Option<Needs>,
}

#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Needs {
    /// Different champions with any of these traits.
    Champions { count: u8, traits: Vec<String> },
    /// Gold at the end of combat.
    Gold(u32),
}

#[derive(Debug, Clone, Deserialize)]
pub struct Trait {
    pub name: String,
    pub name_pl: Option<String>,
    /// Champions needed for each step. Empty when the panel counts stars or
    /// something else.
    #[serde(default)]
    pub thresholds: Vec<u8>,
    /// Given to different champions during a game.
    #[serde(default)]
    pub varies: bool,
    /// Shown instead of this trait once its champion upgrades.
    pub upgrade_of: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Comp {
    pub name: String,
    #[serde(default)]
    pub origin: CompOrigin,
    /// None for situational comps.
    pub tier: Option<Tier>,
    pub source: String,
    /// Id of the matching [`TempoPlan`], if there is one.
    pub tempo: Option<String>,
    #[serde(default)]
    pub style: String,
    pub traits: Vec<String>,
    pub board: Vec<BoardUnit>,
    #[serde(default)]
    pub notes: Vec<Text>,
    /// Name of the main carry.
    #[serde(default)]
    pub carry: Option<String>,
    /// Stage 2 board. Its items are the ones worth building first.
    #[serde(default)]
    pub early: Vec<UnitItems>,
    /// Carousel priority, best first.
    #[serde(default)]
    pub carousel: Vec<String>,
    /// Other builds that work, such as artifacts.
    #[serde(default)]
    pub alt_builds: Vec<UnitItems>,
    /// Ids of the augments the guide wants most.
    #[serde(default)]
    pub augments: Vec<String>,
    /// Ids of others that also go well with the comp.
    #[serde(default)]
    pub good_augments: Vec<String>,
    /// Id to weight, from the tier list of a second guide to the same comp.
    #[serde(default)]
    pub pro_augments: BTreeMap<String, f32>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct UnitItems {
    pub name: String,
    #[serde(default)]
    pub items: Vec<String>,
}

/// Results of a comp in one queue.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CompStat {
    pub units: Vec<String>,
    pub games: u32,
    /// Average placement, lower is better.
    pub average: f32,
}

/// Row 0 is the front line, row 3 the back line; columns run left to right.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BoardUnit {
    pub name: String,
    pub row: usize,
    pub col: usize,
    #[serde(default)]
    pub items: Vec<String>,
    #[serde(default)]
    pub alternatives: Vec<String>,
    /// Star level the comp is built around, when it matters.
    pub stars: Option<u8>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct TempoPlan {
    pub id: String,
    pub name: Text,
    pub source: String,
    pub lines: Vec<TempoLine>,
    pub roll: Vec<Text>,
    pub reset: Vec<Text>,
}

impl TempoPlan {
    /// The line that levels first, which is the usual one.
    pub fn main_line(&self) -> Option<&TempoLine> {
        self.lines
            .iter()
            .min_by_key(|line| line.steps.first().and_then(|s| Round::of_step(&s.round)))
    }
}

impl TempoLine {
    /// Index of the step that applies in this round.
    pub fn current(&self, round: Round) -> Option<usize> {
        self.steps
            .iter()
            .rposition(|step| Round::of_step(&step.round).is_some_and(|start| start <= round))
    }
}

#[derive(Debug, Clone, Deserialize)]
pub struct TempoLine {
    pub name: Text,
    pub steps: Vec<LevelStep>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct LevelStep {
    pub round: String,
    pub level: u8,
}

/// Region of the monitor as fractions (0.0 - 1.0) of its size.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct Roi {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
}

impl Roi {
    pub const fn new(x: f32, y: f32, w: f32, h: f32) -> Self {
        Self { x, y, w, h }
    }

    pub fn is_valid(&self) -> bool {
        let unit = 0.0..=1.0;
        unit.contains(&self.x)
            && unit.contains(&self.y)
            && self.w > 0.0
            && self.h > 0.0
            && self.x + self.w <= 1.001
            && self.y + self.h <= 1.001
    }
}

/// Keys that can be global hotkeys on their own. F12 belongs to debuggers.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum Key {
    F1,
    F2,
    F3,
    F4,
    F5,
    F6,
    F7,
    F8,
    F9,
    F10,
    F11,
    Insert,
    Home,
    End,
    PageUp,
    PageDown,
    Pause,
}

impl Key {
    /// With the Windows virtual-key code of each key.
    pub const ALL: [(Self, u32, &'static str); 17] = [
        (Self::F1, 0x70, "F1"),
        (Self::F2, 0x71, "F2"),
        (Self::F3, 0x72, "F3"),
        (Self::F4, 0x73, "F4"),
        (Self::F5, 0x74, "F5"),
        (Self::F6, 0x75, "F6"),
        (Self::F7, 0x76, "F7"),
        (Self::F8, 0x77, "F8"),
        (Self::F9, 0x78, "F9"),
        (Self::F10, 0x79, "F10"),
        (Self::F11, 0x7A, "F11"),
        (Self::Insert, 0x2D, "Insert"),
        (Self::Home, 0x24, "Home"),
        (Self::End, 0x23, "End"),
        (Self::PageUp, 0x21, "Page Up"),
        (Self::PageDown, 0x22, "Page Down"),
        (Self::Pause, 0x13, "Pause"),
    ];

    pub fn code(self) -> u32 {
        Self::ALL[self as usize].1
    }

    pub fn label(self) -> &'static str {
        Self::ALL[self as usize].2
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Keys {
    pub show: Key,
    pub augments: Key,
    pub state: Key,
    /// Draws the plan on the board of the game.
    pub board: Key,
}

impl Default for Keys {
    fn default() -> Self {
        Self {
            show: Key::F8,
            augments: Key::F9,
            state: Key::F10,
            board: Key::F11,
        }
    }
}

/// Picks the key of one action.
pub type KeyOf = fn(&mut Keys) -> &mut Key;

impl Keys {
    /// Changes one key. An action that used the new key gets the old one.
    pub fn rebind(&mut self, action: KeyOf, key: Key) {
        let old = std::mem::replace(action(self), key);
        let changed: *const Key = action(self);
        for other in [
            &mut self.show,
            &mut self.augments,
            &mut self.state,
            &mut self.board,
        ] {
            if !std::ptr::eq(changed, other) && *other == key {
                *other = old;
            }
        }
    }

    /// Settings of older versions know nothing about the last key, and one of
    /// the others may be on its default.
    pub fn settle(&mut self) {
        let taken = [self.show, self.augments, self.state];
        let mut free = Key::ALL.into_iter().map(|(key, ..)| key);
        if taken.contains(&self.board)
            && let Some(key) = free.find(|key| !taken.contains(key))
        {
            self.board = key;
        }
    }
}

/// Where the window was when the program closed, in points. The bar and the
/// full window each have a place of their own.
#[derive(Debug, Clone, Copy, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Placement {
    pub full: Option<[f32; 2]>,
    pub size: Option<[f32; 2]>,
    pub bar: Option<[f32; 2]>,
}

/// `%APPDATA%\tft-lite-overlay\user.json`
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct UserSettings {
    pub lang: Lang,
    pub mode: Mode,
    /// Background opacity, 0.3 - 1.0.
    pub opacity: f32,
    pub roi_augments: Roi,
    pub roi_traits: Roi,
    pub roi_shop: Roi,
    pub keys: Keys,
    /// Read the item bench together with traits and the shop.
    pub read_items: bool,
    pub roi_items: Roi,
    /// Sources of the comps marked with a star.
    pub favourites: BTreeSet<String>,
    pub window: Placement,
    /// Short animations when something opens or changes.
    pub effects: bool,
    /// Grades of the offered augments, drawn on the cards of the game.
    pub draw_grades: bool,
}

impl Default for UserSettings {
    fn default() -> Self {
        Self {
            lang: Lang::default(),
            mode: Mode::default(),
            opacity: 0.9,
            roi_augments: Roi::new(0.18, 0.25, 0.64, 0.50),
            roi_traits: Roi::new(0.0, 0.18, 0.16, 0.62),
            roi_shop: Roi::new(0.24, 0.90, 0.54, 0.10),
            keys: Keys::default(),
            read_items: true,
            // Narrow on purpose: item tooltips open right next to the bench.
            roi_items: Roi::new(0.0, 0.15, 0.05, 0.65),
            favourites: BTreeSet::new(),
            window: Placement::default(),
            effects: true,
            draw_grades: true,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keys_match_their_table_and_never_repeat() {
        for (index, (key, _, _)) in Key::ALL.into_iter().enumerate() {
            assert_eq!(key as usize, index);
        }
        let mut keys = Keys::default();
        keys.rebind(|keys| &mut keys.show, Key::F9);
        assert_eq!(
            (keys.show, keys.augments, keys.state),
            (Key::F9, Key::F8, Key::F10)
        );
        keys.rebind(|keys| &mut keys.state, Key::Home);
        assert_eq!(keys.state, Key::Home);
        // The last key steps aside when an older version used it.
        let mut old = Keys {
            show: Key::F11,
            ..Keys::default()
        };
        old.settle();
        assert_eq!((old.show, old.board), (Key::F11, Key::F1));
        let mut fine = Keys::default();
        fine.settle();
        assert_eq!(fine, Keys::default());
        // Files from older versions have no keys.
        let old: UserSettings = serde_json::from_str(r#"{"lang":"en"}"#).unwrap();
        assert_eq!(old.keys, Keys::default());
        assert_eq!(UserSettings::default().lang, Lang::En);
    }

    #[test]
    fn scores_round_trip_and_average() {
        for tier in Tier::ALL {
            assert_eq!(Tier::from_score(tier.score()), tier);
            assert_eq!(Tier::from_label(tier.label()), Some(tier));
        }
        // S + B averages to A, S + A is a tie and goes up.
        assert_eq!(Tier::from_score(4.0), Tier::A);
        assert_eq!(Tier::from_score(4.5), Tier::S);
        assert_eq!(Tier::from_label("X"), None);
        for tier in Tier::ALL {
            assert_eq!(grade(tier.score()), tier.label());
        }
        assert_eq!(grade(4.6), "S-");
        assert_eq!(grade(4.4), "A+");
        assert_eq!(grade(9.0), "S");
        assert_eq!(grade(-1.0), "D");
    }

    #[test]
    fn rounds_are_found_and_pick_the_levelling_step() {
        let round = |stage, round| Some(Round { stage, round });
        assert_eq!(Round::find("3-3"), round(3, 3));
        assert_eq!(Round::find("0 4 \u{2013} 2 16"), None);
        assert_eq!(Round::find("x 4 \u{2014} 2"), round(4, 2));
        assert_eq!(Round::find("2-9"), None);
        assert_eq!(Round::find("16"), None);
        assert_eq!(Round::of_step("5+"), round(5, 1));
        assert_eq!(Round::of_step("3-5 (40g+)"), round(3, 5));
        for plan in &crate::store::embedded().tempo {
            let line = plan.main_line().unwrap();
            if plan.id == "reroll1" {
                // Stays on 5 for all of stage 3.
                assert_eq!(line.current(Round { stage: 3, round: 6 }), Some(1));
                continue;
            }
            assert_eq!(line.steps[0].round, "2-1");
            let level = |at: Option<Round>| line.current(at.unwrap()).map(|i| line.steps[i].level);
            assert_eq!(level(round(1, 3)), None);
            assert_eq!(level(round(2, 1)), Some(4));
            assert_eq!(level(round(3, 3)), Some(6));
            assert_eq!(level(round(7, 1)), Some(9));
        }
    }
}
