//! Plain data types mirrored by `data/set19.json` and the user settings file.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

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
    pub comps: Vec<Comp>,
    pub tempo: Vec<TempoPlan>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct Source {
    pub name: String,
    pub url: String,
    pub used_for: String,
}

#[derive(Debug, Clone, Deserialize)]
pub struct Augment {
    pub id: String,
    pub name: String,
    pub name_pl: Option<String>,
    pub ranked: Option<Tier>,
    pub double_up: Option<Tier>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct Champion {
    pub name: String,
    pub name_pl: Option<String>,
    pub cost: u8,
}

#[derive(Debug, Clone, Deserialize)]
pub struct Trait {
    pub name: String,
    pub name_pl: Option<String>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct Comp {
    pub name: String,
    pub tier: Tier,
    pub source: String,
    /// Id of the matching [`TempoPlan`].
    pub tempo: String,
    pub traits: Vec<String>,
    pub board: Vec<BoardUnit>,
    #[serde(default)]
    pub notes: Vec<String>,
}

/// Row 0 is the front line, row 3 the back line; columns run left to right.
#[derive(Debug, Clone, Deserialize)]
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
    pub name: String,
    pub source: String,
    pub lines: Vec<TempoLine>,
    pub roll: Vec<String>,
    pub reset: Vec<String>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct TempoLine {
    pub name: String,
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
    pub mode: Mode,
    /// F10 reads the live board, which Riot's policy treats less kindly. Opt-in.
    pub state_scan: bool,
    /// Background opacity, 0.3 - 1.0.
    pub opacity: f32,
    pub roi_augments: Roi,
    pub roi_traits: Roi,
    pub roi_shop: Roi,
    /// The user's own augment ratings, keyed by augment id.
    pub ratings: BTreeMap<String, UserRating>,
}

impl Default for UserSettings {
    fn default() -> Self {
        Self {
            mode: Mode::Ranked,
            state_scan: false,
            opacity: 0.9,
            roi_augments: Roi::new(0.18, 0.25, 0.64, 0.50),
            roi_traits: Roi::new(0.0, 0.18, 0.16, 0.62),
            roi_shop: Roi::new(0.24, 0.90, 0.54, 0.10),
            ratings: BTreeMap::new(),
        }
    }
}
