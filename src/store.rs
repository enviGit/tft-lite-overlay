//! Loading and validating data, user settings, and fuzzy name lookup.

use std::{
    collections::HashSet,
    fs, io,
    path::{Path, PathBuf},
};

use crate::model::{BOARD_COLS, BOARD_ROWS, DataSet, Mode, Tier, UserSettings};

const EMBEDDED: &str = include_str!("../data/set19.json");
const SCHEMA: u32 = 1;
/// Minimum similarity for an OCR line to count as a name.
const MIN_SCORE: f64 = 0.80;

pub struct Store {
    pub data: DataSet,
    pub settings: UserSettings,
    /// Non-fatal problems worth showing to the user.
    pub warnings: Vec<String>,
    settings_path: Option<PathBuf>,
}

impl Store {
    pub fn load() -> Self {
        let external = std::env::current_exe()
            .ok()
            .and_then(|exe| Some(exe.parent()?.join("data").join("set19.json")));
        let settings_path = std::env::var_os("APPDATA").map(|dir| {
            PathBuf::from(dir)
                .join("tft-lite-overlay")
                .join("user.json")
        });
        Self::load_from(external.as_deref(), settings_path)
    }

    fn load_from(external: Option<&Path>, mut settings_path: Option<PathBuf>) -> Self {
        let mut warnings = Vec::new();

        let mut data = None;
        if let Some(path) = external.filter(|path| path.exists()) {
            let loaded = fs::read_to_string(path)
                .map_err(|e| e.to_string())
                .and_then(|text| parse(&text));
            match loaded {
                Ok(parsed) => data = Some(parsed),
                Err(e) => warnings.push(format!("data/set19.json pominięty: {e}")),
            }
        }
        let data = data.unwrap_or_else(|| parse(EMBEDDED).expect("embedded data is tested in CI"));

        let mut settings = UserSettings::default();
        if let Some(path) = settings_path.clone() {
            match fs::read_to_string(&path) {
                Ok(text) => match serde_json::from_str::<UserSettings>(&text) {
                    Ok(parsed) => settings = parsed,
                    Err(e) => {
                        // Do not overwrite a file the user may want to repair.
                        warnings.push(format!("user.json jest uszkodzony, zapis wyłączony: {e}"));
                        settings_path = None;
                    }
                },
                Err(e) if e.kind() == io::ErrorKind::NotFound => {}
                Err(e) => {
                    warnings.push(format!("Nie mogę odczytać user.json: {e}"));
                    settings_path = None;
                }
            }
        }
        sanitize(&mut settings, &mut warnings);

        Self {
            data,
            settings,
            warnings,
            settings_path,
        }
    }

    pub fn save_settings(&self) -> Result<(), String> {
        let Some(path) = &self.settings_path else {
            return Err("zapis ustawień jest wyłączony".into());
        };
        let text = serde_json::to_string_pretty(&self.settings).map_err(|e| e.to_string())?;
        if let Some(dir) = path.parent() {
            fs::create_dir_all(dir).map_err(|e| e.to_string())?;
        }
        let temp = path.with_extension("json.tmp");
        fs::write(&temp, text)
            .and_then(|()| fs::rename(&temp, path))
            .map_err(|e| e.to_string())
    }

    /// Rating for a mode. The bool is true when it is the user's own.
    pub fn rating(&self, index: usize, mode: Mode) -> Option<(Tier, bool)> {
        let augment = self.data.augments.get(index)?;
        let own = self
            .settings
            .ratings
            .get(&augment.id)
            .and_then(|r| match mode {
                Mode::Ranked => r.ranked,
                Mode::DoubleUp => r.double_up,
            });
        let base = match mode {
            Mode::Ranked => augment.ranked,
            Mode::DoubleUp => augment.double_up,
        };
        own.map(|tier| (tier, true))
            .or(base.map(|tier| (tier, false)))
    }

    pub fn set_rating(&mut self, index: usize, mode: Mode, tier: Option<Tier>) {
        let Some(augment) = self.data.augments.get(index) else {
            return;
        };
        let entry = self.settings.ratings.entry(augment.id.clone()).or_default();
        match mode {
            Mode::Ranked => entry.ranked = tier,
            Mode::DoubleUp => entry.double_up = tier,
        }
        if entry.ranked.is_none() && entry.double_up.is_none() {
            self.settings.ratings.remove(&augment.id);
        }
    }

    pub fn champion_cost(&self, name: &str) -> Option<u8> {
        self.data
            .champions
            .iter()
            .find(|c| c.name == name)
            .map(|c| c.cost)
    }
}

fn sanitize(settings: &mut UserSettings, warnings: &mut Vec<String>) {
    settings.opacity = settings.opacity.clamp(0.3, 1.0);
    let default = UserSettings::default();
    for (name, roi, fallback) in [
        (
            "roi_augments",
            &mut settings.roi_augments,
            default.roi_augments,
        ),
        ("roi_traits", &mut settings.roi_traits, default.roi_traits),
        ("roi_shop", &mut settings.roi_shop, default.roi_shop),
    ] {
        if !roi.is_valid() {
            warnings.push(format!("{name} wychodzi poza ekran, używam domyślnego"));
            *roi = fallback;
        }
    }
}

fn parse(text: &str) -> Result<DataSet, String> {
    let data: DataSet = serde_json::from_str(text).map_err(|e| e.to_string())?;
    validate(&data)?;
    Ok(data)
}

fn validate(data: &DataSet) -> Result<(), String> {
    if data.schema != SCHEMA {
        return Err(format!("nieobsługiwany schemat {}", data.schema));
    }
    let champions: HashSet<_> = data.champions.iter().map(|c| c.name.as_str()).collect();
    let traits: HashSet<_> = data.traits.iter().map(|t| t.name.as_str()).collect();
    let mut ids = HashSet::new();
    for augment in &data.augments {
        if !ids.insert(&augment.id) {
            return Err(format!("zdublowany augment {}", augment.id));
        }
    }
    for comp in &data.comps {
        if !data.tempo.iter().any(|t| t.id == comp.tempo) {
            return Err(format!("{}: brak planu tempa {}", comp.name, comp.tempo));
        }
        if let Some(name) = comp.traits.iter().find(|t| !traits.contains(t.as_str())) {
            return Err(format!("{}: nieznany trait {name}", comp.name));
        }
        let mut taken = HashSet::new();
        for unit in &comp.board {
            if unit.row >= BOARD_ROWS || unit.col >= BOARD_COLS {
                return Err(format!("{}: {} poza planszą", comp.name, unit.name));
            }
            if !taken.insert((unit.row, unit.col)) {
                return Err(format!("{}: dwie jednostki na jednym polu", comp.name));
            }
            let mut names = std::iter::once(&unit.name).chain(&unit.alternatives);
            if let Some(name) = names.find(|n| !champions.contains(n.as_str())) {
                return Err(format!("{}: nieznana jednostka {name}", comp.name));
            }
        }
    }
    Ok(())
}

/// Lowercase, collapse punctuation, and repair Roman numerals that OCR reads as l/1/|.
pub fn normalize(text: &str) -> String {
    let mut clean = String::with_capacity(text.len());
    for c in text.to_lowercase().chars() {
        match c {
            '\'' | '’' | '‘' | '`' | '´' | '.' => {}
            c if c.is_alphanumeric() || c == '+' || c == '%' || c == '|' => clean.push(c),
            _ => clean.push(' '),
        }
    }
    clean
        .split_whitespace()
        .map(|word| {
            let numeral = word.trim_end_matches('+');
            if (2..=3).contains(&numeral.len())
                && numeral.chars().all(|c| matches!(c, 'i' | 'l' | '1' | '|'))
            {
                format!("{}{}", "i".repeat(numeral.len()), &word[numeral.len()..])
            } else {
                word.replace('|', "l")
            }
        })
        .collect::<Vec<_>>()
        .join(" ")
}

/// The part that separates "Band of Thieves II" from "Band of Thieves II+".
/// Edit distance alone is too forgiving about it.
fn rank_suffix(normalized: &str) -> (usize, usize) {
    let last = normalized.rsplit(' ').next().unwrap_or("");
    let stem = last.trim_end_matches('+');
    let numeral = if !stem.is_empty() && stem.chars().all(|c| c == 'i') {
        stem.len()
    } else {
        0
    };
    (numeral, last.len() - stem.len())
}

/// Precomputed English and Polish names of one category.
pub struct NameIndex {
    entries: Vec<(usize, String)>,
}

impl NameIndex {
    pub fn new<'a>(names: impl IntoIterator<Item = (&'a str, Option<&'a str>)>) -> Self {
        let mut entries = Vec::new();
        for (index, (name, local)) in names.into_iter().enumerate() {
            for text in std::iter::once(name).chain(local) {
                let normalized = normalize(text);
                if !normalized.is_empty() {
                    entries.push((index, normalized));
                }
            }
        }
        Self { entries }
    }

    pub fn augments(data: &DataSet) -> Self {
        Self::new(
            data.augments
                .iter()
                .map(|a| (a.name.as_str(), a.name_pl.as_deref())),
        )
    }

    pub fn champions(data: &DataSet) -> Self {
        Self::new(
            data.champions
                .iter()
                .map(|c| (c.name.as_str(), c.name_pl.as_deref())),
        )
    }

    pub fn traits(data: &DataSet) -> Self {
        Self::new(
            data.traits
                .iter()
                .map(|t| (t.name.as_str(), t.name_pl.as_deref())),
        )
    }

    /// Best entry for OCR text, with its similarity.
    pub fn best(&self, text: &str) -> Option<(usize, f64)> {
        let query = normalize(text);
        let length = query.chars().count();
        if length < 2 {
            return None;
        }
        let suffix = rank_suffix(&query);
        let mut best: Option<(usize, f64)> = None;
        for (index, name) in &self.entries {
            let score = if *name == query {
                1.0
            } else {
                // One wrong letter in a very short name is already another name.
                if length < 4 || length.abs_diff(name.chars().count()) > 4 {
                    continue;
                }
                let penalty = if rank_suffix(name) == suffix {
                    0.0
                } else {
                    0.08
                };
                strsim::normalized_levenshtein(name, &query) - penalty
            };
            if score >= MIN_SCORE && best.is_none_or(|(_, s)| score > s) {
                best = Some((*index, score));
            }
        }
        best
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn data() -> DataSet {
        parse(EMBEDDED).unwrap()
    }

    fn augment(text: &str) -> Option<String> {
        let data = data();
        let (index, _) = NameIndex::augments(&data).best(text)?;
        Some(data.augments[index].name.clone())
    }

    #[test]
    fn embedded_data_is_valid() {
        let data = data();
        assert_eq!(data.set, 19);
        assert!(data.augments.len() > 300);
        assert!(data.augments.iter().any(|a| a.ranked.is_some()));
        assert_eq!(data.comps.len(), 5);
    }

    #[test]
    fn matches_noisy_ocr() {
        assert_eq!(augment("Latent Forge").as_deref(), Some("Latent Forge"));
        assert_eq!(augment("Latemt F0rge").as_deref(), Some("Latent Forge"));
        assert_eq!(augment("Barons Lair").as_deref(), Some("Baron's Lair"));
        assert_eq!(augment("Gain 3 gold now and every round"), None);
        assert_eq!(augment(""), None);
    }

    #[test]
    fn keeps_upgraded_versions_apart() {
        for name in [
            "Booster Pack+",
            "Booster Pack++",
            "Branching Out",
            "Branching Out+",
            "Band of Thieves",
            "Band of Thieves II",
            "Band of Thieves II+",
        ] {
            assert_eq!(augment(name).as_deref(), Some(name));
        }
        assert_eq!(
            augment("Band of Thieves ll").as_deref(),
            Some("Band of Thieves II")
        );
    }

    #[test]
    fn every_augment_name_finds_itself() {
        let data = data();
        let index = NameIndex::augments(&data);
        for augment in &data.augments {
            let (found, score) = index.best(&augment.name).expect(&augment.name);
            assert_eq!(score, 1.0, "{}", augment.name);
            assert_eq!(
                normalize(&data.augments[found].name),
                normalize(&augment.name)
            );
        }
    }

    #[test]
    fn polish_names_work() {
        let data = data();
        let index = NameIndex::augments(&data);
        let augment = data.augments.iter().find(|a| a.name_pl.is_some()).unwrap();
        assert_eq!(
            index.best(augment.name_pl.as_ref().unwrap()).unwrap().1,
            1.0
        );
    }

    #[test]
    fn own_ratings_win_and_survive_a_restart() {
        let dir = std::env::temp_dir().join(format!("tft-lite-test-{}", std::process::id()));
        let path = dir.join("user.json");
        let mut store = Store::load_from(None, Some(path.clone()));
        let index = store
            .data
            .augments
            .iter()
            .position(|a| a.ranked == Some(Tier::S))
            .unwrap();
        assert_eq!(store.rating(index, Mode::Ranked), Some((Tier::S, false)));
        assert_eq!(store.rating(index, Mode::DoubleUp), None);
        store.set_rating(index, Mode::DoubleUp, Some(Tier::D));
        store.save_settings().unwrap();
        store.save_settings().unwrap();

        let mut store = Store::load_from(None, Some(path.clone()));
        assert_eq!(store.rating(index, Mode::DoubleUp), Some((Tier::D, true)));
        store.set_rating(index, Mode::DoubleUp, None);
        assert!(store.settings.ratings.is_empty());

        fs::write(&path, "{broken").unwrap();
        let store = Store::load_from(None, Some(path.clone()));
        assert_eq!(store.warnings.len(), 1);
        assert!(store.save_settings().is_err());
        assert_eq!(fs::read_to_string(&path).unwrap(), "{broken");
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn broken_boards_are_rejected() {
        let mut data = data();
        data.comps[0].board[0].col = 7;
        assert!(validate(&data).is_err());
    }
}
