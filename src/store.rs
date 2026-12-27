//! Loading and validating data, user settings, and fuzzy name lookup.

use std::{
    collections::HashSet,
    fs, io,
    path::{Path, PathBuf},
};

use serde::Serialize;

use crate::{
    model::{BOARD_COLS, BOARD_ROWS, Comp, DataSet, RatingSource, Tier, UserSettings},
    sources::{SyncResult, Synced, now},
};

const EMBEDDED: &str = include_str!("../data/set19.json");
const SCHEMA: u32 = 2;
/// Minimum similarity for an OCR line to count as a name.
const MIN_SCORE: f64 = 0.80;

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Rating {
    pub tier: Tier,
    pub score: f32,
    /// Set by the user rather than taken from a site.
    pub own: bool,
}

pub struct Store {
    pub data: DataSet,
    pub synced: Synced,
    /// Downloaded comps followed by the built-in ones.
    pub comps: Vec<Comp>,
    pub settings: UserSettings,
    /// Non-fatal problems worth showing to the user.
    pub warnings: Vec<String>,
    settings_path: Option<PathBuf>,
    synced_path: Option<PathBuf>,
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
        let synced_path = settings_path
            .as_ref()
            .map(|path| path.with_file_name("sources.json"));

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

        // A cache: when missing, damaged or from another set, it is downloaded again.
        let synced = synced_path
            .as_ref()
            .and_then(|path| fs::read_to_string(path).ok())
            .and_then(|text| serde_json::from_str::<Synced>(&text).ok())
            .filter(|synced| synced.set == data.set)
            .unwrap_or_default();

        Self {
            comps: all_comps(&data, &synced),
            synced,
            synced_path,
            data,
            settings,
            warnings,
            settings_path,
        }
    }

    pub fn save_settings(&self) -> Result<(), String> {
        write_json(self.settings_path.as_deref(), &self.settings)
    }

    /// Merges a download; whatever failed keeps its previous local copy.
    pub fn apply_sync(&mut self, result: SyncResult) -> Result<(), String> {
        let mut errors = Vec::new();
        let mut updated = false;
        if self.synced.set != self.data.set {
            self.synced = Synced::default();
        }
        let mut keep = |name: &str, outcome: Result<(), String>| match outcome {
            Ok(()) => updated = true,
            Err(e) => errors.push(format!("{name}: {e}")),
        };
        let synced = &mut self.synced;
        keep(
            "TFTAcademy (augmenty)",
            result.academy.map(|scores| synced.academy = scores),
        );
        keep(
            "MetaTFT (augmenty)",
            result.metatft.map(|scores| synced.metatft = scores),
        );
        keep(
            "TFTAcademy (kompozycje)",
            result.comps.map(|comps| synced.comps = comps),
        );
        if updated {
            self.synced.set = self.data.set;
            self.synced.fetched = now();
            self.comps = all_comps(&self.data, &self.synced);
            if let Err(e) = write_json(self.synced_path.as_deref(), &self.synced) {
                errors.push(format!("zapis: {e}"));
            }
        }
        if errors.is_empty() {
            Ok(())
        } else {
            Err(errors.join("\n"))
        }
    }

    /// Scores of the two sites: TFTAcademy, MetaTFT.
    pub fn site_scores(&self, index: usize) -> [Option<f32>; 2] {
        let Some(augment) = self.data.augments.get(index) else {
            return [None; 2];
        };
        [&self.synced.academy, &self.synced.metatft].map(|scores| scores.get(&augment.id).copied())
    }

    /// Rating from the selected source. The user's own one wins, unless
    /// a single site is selected.
    pub fn rating(&self, index: usize) -> Option<Rating> {
        let augment = self.data.augments.get(index)?;
        let own = || {
            let tier = self
                .settings
                .ratings
                .get(&augment.id)?
                .get(self.settings.mode)?;
            Some(Rating {
                tier,
                score: tier.score(),
                own: true,
            })
        };
        let [academy, metatft] = self.site_scores(index);
        let site = |score: Option<f32>| {
            score.map(|score| Rating {
                tier: Tier::from_score(score),
                score,
                own: false,
            })
        };
        match self.settings.rating_source {
            RatingSource::Own => own(),
            RatingSource::TftAcademy => site(academy),
            RatingSource::MetaTft => site(metatft),
            RatingSource::Average => own().or_else(|| {
                site(match (academy, metatft) {
                    (Some(a), Some(b)) => Some((a + b) / 2.0),
                    (a, b) => a.or(b),
                })
            }),
        }
    }

    pub fn set_own_rating(&mut self, index: usize, tier: Option<Tier>) {
        let Some(augment) = self.data.augments.get(index) else {
            return;
        };
        let entry = self.settings.ratings.entry(augment.id.clone()).or_default();
        entry.set(self.settings.mode, tier);
        if entry.is_empty() {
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

fn all_comps(data: &DataSet, synced: &Synced) -> Vec<Comp> {
    synced.comps.iter().chain(&data.comps).cloned().collect()
}

fn write_json(path: Option<&Path>, value: &impl Serialize) -> Result<(), String> {
    let path = path.ok_or("zapis jest wyłączony")?;
    let text = serde_json::to_string_pretty(value).map_err(|e| e.to_string())?;
    if let Some(dir) = path.parent() {
        fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    }
    // Write aside and swap, so a crash cannot leave half a file.
    let temp = path.with_extension("json.tmp");
    fs::write(&temp, text)
        .and_then(|()| fs::rename(&temp, path))
        .map_err(|e| e.to_string())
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
        if let Some(tempo) = &comp.tempo
            && !data.tempo.iter().any(|t| t.id == *tempo)
        {
            return Err(format!("{}: brak planu tempa {tempo}", comp.name));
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
pub fn embedded() -> DataSet {
    parse(EMBEDDED).unwrap()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::Mode;

    fn data() -> DataSet {
        embedded()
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
        assert!(data.champions.iter().all(|c| !c.traits.is_empty()));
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
    fn sources_average_and_own_ratings_survive_a_restart() {
        let dir = std::env::temp_dir().join(format!("tft-lite-test-{}", std::process::id()));
        let path = dir.join("user.json");
        let mut store = Store::load_from(None, Some(path.clone()));
        let id = store.data.augments[0].id.clone();
        let tier = |store: &Store| store.rating(0).map(|r| (r.tier, r.own));
        assert_eq!(tier(&store), None);

        let scores = |score: f32| Ok([(id.clone(), score)].into());
        store
            .apply_sync(SyncResult {
                academy: scores(5.0),
                metatft: scores(3.0),
                comps: Ok(vec![store.data.comps[0].clone()]),
            })
            .unwrap();
        assert_eq!(tier(&store), Some((Tier::A, false)));
        assert_eq!(store.comps.len(), store.data.comps.len() + 1);
        store.settings.rating_source = RatingSource::MetaTft;
        assert_eq!(tier(&store), Some((Tier::B, false)));

        // A failed refresh keeps the old copy and is reported.
        let failed = store.apply_sync(SyncResult {
            academy: Err("offline".into()),
            metatft: Err("offline".into()),
            comps: Err("offline".into()),
        });
        assert!(failed.is_err());
        assert_eq!(tier(&store), Some((Tier::B, false)));

        store.settings.rating_source = RatingSource::Average;
        store.set_own_rating(0, Some(Tier::D));
        store.save_settings().unwrap();
        store.save_settings().unwrap();

        let mut store = Store::load_from(None, Some(path.clone()));
        assert!(!store.synced.is_stale(19));
        assert_eq!(tier(&store), Some((Tier::D, true)));
        store.settings.mode = Mode::DoubleUp;
        assert_eq!(tier(&store), Some((Tier::A, false)));
        store.settings.mode = Mode::default();
        store.set_own_rating(0, None);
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
