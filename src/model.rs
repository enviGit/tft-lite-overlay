//! Plain data types mirrored by `data/set19.json` and the user settings file.

use std::collections::BTreeMap;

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

/// Where augment ratings come from.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RatingSource {
    #[default]
    Average,
    TftAcademy,
    MetaTft,
    Own,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CompOrigin {
    #[default]
    BunnyMuffins,
    TftAcademy,
}

impl CompOrigin {
    pub fn label(self) -> &'static str {
        match self {
            CompOrigin::BunnyMuffins => "BunnyMuffins",
            CompOrigin::TftAcademy => "TFTAcademy",
        }
    }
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

    /// Nearest tier; a tie goes to the better one.
    pub fn from_score(score: f32) -> Self {
        let index = (5.0 - score.round()).clamp(0.0, 4.0);
        Self::ALL[index as usize]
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
    pub patch: String,
    pub data_version: String,
    pub updated: String,
    pub sources: Vec<Source>,
    pub augments: Vec<Augment>,
    pub champions: Vec<Champion>,
    pub traits: Vec<Trait>,
    pub items: Vec<Item>,
    pub comps: Vec<Comp>,
    pub tempo: Vec<TempoPlan>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct Source {
    pub name: String,
    pub url: String,
    pub used_for: Text,
}

#[derive(Debug, Clone, Deserialize)]
pub struct Augment {
    pub id: String,
    pub name: String,
    pub name_pl: Option<String>,
    /// Ids that tier list sites use for the same augment.
    #[serde(default)]
    pub aliases: Vec<String>,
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
    /// Worth planning a game around, and never used up.
    pub fn is_special(self) -> bool {
        matches!(self, Self::Artifact | Self::Radiant | Self::Emblem)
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

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct UserRating {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ranked: Option<Tier>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub double_up: Option<Tier>,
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
}

impl Default for Keys {
    fn default() -> Self {
        Self {
            show: Key::F8,
            augments: Key::F9,
            state: Key::F10,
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
        for other in [&mut self.show, &mut self.augments, &mut self.state] {
            if !std::ptr::eq(changed, other) && *other == key {
                *other = old;
            }
        }
    }
}

/// `%APPDATA%\tft-lite-overlay\user.json`
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct UserSettings {
    pub lang: Lang,
    pub mode: Mode,
    pub rating_source: RatingSource,
    /// Background opacity, 0.3 - 1.0.
    pub opacity: f32,
    pub roi_augments: Roi,
    pub roi_traits: Roi,
    pub roi_shop: Roi,
    pub keys: Keys,
    /// Read the item bench together with traits and the shop.
    pub read_items: bool,
    pub roi_items: Roi,
    /// The user's own augment ratings, keyed by augment id.
    pub ratings: BTreeMap<String, UserRating>,
}

impl Default for UserSettings {
    fn default() -> Self {
        Self {
            lang: Lang::default(),
            mode: Mode::default(),
            rating_source: RatingSource::default(),
            opacity: 0.9,
            roi_augments: Roi::new(0.18, 0.25, 0.64, 0.50),
            roi_traits: Roi::new(0.0, 0.18, 0.16, 0.62),
            roi_shop: Roi::new(0.24, 0.90, 0.54, 0.10),
            keys: Keys::default(),
            read_items: true,
            // Narrow on purpose: item tooltips open right next to the bench.
            roi_items: Roi::new(0.0, 0.15, 0.05, 0.65),
            ratings: BTreeMap::new(),
        }
    }
}

impl UserRating {
    pub fn get(&self, mode: Mode) -> Option<Tier> {
        match mode {
            Mode::Ranked => self.ranked,
            Mode::DoubleUp => self.double_up,
        }
    }

    pub fn set(&mut self, mode: Mode, tier: Option<Tier>) {
        match mode {
            Mode::Ranked => self.ranked = tier,
            Mode::DoubleUp => self.double_up = tier,
        }
    }

    pub fn is_empty(&self) -> bool {
        self.ranked.is_none() && self.double_up.is_none()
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
        // Files from older versions have no keys.
        let old: UserSettings = serde_json::from_str(r#"{"lang":"en"}"#).unwrap();
        assert_eq!(old.keys, Keys::default());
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
    }
}
