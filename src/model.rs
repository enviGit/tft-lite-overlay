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
        self.id.starts_with("DA_Component_")
    }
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
    /// Read the item bench on F10.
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
