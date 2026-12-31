//! Loading and validating data, user settings, and fuzzy name lookup.

use std::{
    collections::{BTreeSet, HashMap, HashSet},
    fs, io,
    path::{Path, PathBuf},
};

use serde::Serialize;

use crate::{
    lang::{Text, is_english, tr},
    model::{
        BOARD_COLS, BOARD_ROWS, Champion, Comp, CompStat, DataSet, Encounter, Item, Mode, Tier,
        UserSettings, grade,
    },
    sources::{Before, FORMAT, Scores, SyncResult, Synced, now},
};

const EMBEDDED: &str = include_str!("../data/set19.json");
/// Downloaded copy of the data file, next to the settings.
const DOWNLOADED: &str = "set19.json";
const SCHEMA: u32 = 3;
/// Share of common units above which a comp is matched with MetaTFT statistics.
const MIN_OVERLAP: f32 = 0.45;
/// Minimum similarity for an OCR line to count as a name.
const MIN_SCORE: f64 = 0.80;

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Rating {
    pub tier: Tier,
    pub score: f32,
}

impl Rating {
    /// With a plus or minus when the sources disagree.
    pub fn grade(&self) -> &'static str {
        grade(self.score)
    }
}

/// Share of the pro tier list in the overall rating; the rest is MetaTFT. More
/// than a half also settles which way a split between two tiers goes.
const PRO_SHARE: f32 = 0.6;

fn ago(minutes: u64) -> String {
    let (count, pl, en) = match minutes {
        0 => return tr("przed chwilą", "just now").into(),
        1..60 => (minutes, "min temu", "min ago"),
        60..2880 => (minutes / 60, "h temu", "h ago"),
        _ => (minutes / 1440, "dni temu", "days ago"),
    };
    format!("{count} {}", tr(pl, en))
}

/// Lookups by English name, which is how comps refer to things.
struct Names {
    ids: HashMap<String, String>,
    polish: HashMap<String, String>,
    recipes: HashMap<String, [String; 2]>,
}

impl Names {
    fn new(data: &DataSet) -> Self {
        let mut names = Self {
            ids: HashMap::new(),
            polish: HashMap::new(),
            recipes: HashMap::new(),
        };
        let mut add = |id: Option<&String>, name: &String, polish: Option<&String>| {
            if let Some(id) = id {
                names.ids.entry(name.clone()).or_insert_with(|| id.clone());
            }
            if let Some(polish) = polish {
                names.polish.insert(name.clone(), polish.clone());
            }
        };
        for item in &data.items {
            add(Some(&item.id), &item.name, item.name_pl.as_ref());
        }
        for champion in &data.champions {
            add(
                Some(&champion.id),
                &champion.name,
                champion.name_pl.as_ref(),
            );
        }
        for t in &data.traits {
            add(None, &t.name, t.name_pl.as_ref());
        }
        let by_id: HashMap<_, _> = data.items.iter().map(|i| (&i.id, &i.name)).collect();
        for item in &data.items {
            if let Some([a, b]) = &item.recipe
                && let (Some(a), Some(b)) = (by_id.get(a), by_id.get(b))
            {
                names
                    .recipes
                    .insert(item.name.clone(), [(*a).clone(), (*b).clone()]);
            }
        }
        names
    }
}

pub struct Store {
    pub data: DataSet,
    pub synced: Synced,
    /// Downloaded comps followed by the built-in ones.
    pub comps: Vec<Comp>,
    /// Per comp: Ranked and Double Up results.
    stats: Vec<[Option<CompStat>; 2]>,
    /// Per comp: the one it is a variant of, which is often the comp itself.
    leads: Vec<usize>,
    names: Names,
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

        // The file next to the program, or a newer one that was downloaded.
        let downloaded = settings_path
            .as_ref()
            .map(|path| path.with_file_name(DOWNLOADED));
        let mut data: Option<DataSet> = None;
        for path in external.into_iter().chain(downloaded.as_deref()) {
            if !path.exists() {
                continue;
            }
            let loaded = fs::read_to_string(path)
                .map_err(|e| e.to_string())
                .and_then(|text| parse(&text));
            match loaded {
                Ok(parsed) => {
                    if data
                        .as_ref()
                        .is_none_or(|data| parsed.updated > data.updated)
                    {
                        data = Some(parsed);
                    }
                }
                // A copy left by an older version is simply not used.
                Err(_) if Some(path) == downloaded.as_deref() => {}
                Err(e) => warnings.push(format!("{}: {e}", path.display())),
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
                        warnings.push(format!(
                            "{}: {e}",
                            tr(
                                "user.json jest uszkodzony, zapis wyłączony",
                                "user.json is damaged, saving is disabled"
                            )
                        ));
                        settings_path = None;
                    }
                },
                Err(e) if e.kind() == io::ErrorKind::NotFound => {}
                Err(e) => {
                    warnings.push(format!("user.json: {e}"));
                    settings_path = None;
                }
            }
        }
        settings.lang.activate();
        sanitize(&mut settings, &mut warnings);
        settings.keys.settle();

        // A cache: when missing, damaged or from another set, it is downloaded again.
        let synced = synced_path
            .as_ref()
            .and_then(|path| fs::read_to_string(path).ok())
            .and_then(|text| serde_json::from_str::<Synced>(&text).ok())
            .filter(|synced| synced.set == data.set)
            .unwrap_or_default();

        let comps = all_comps(&data, &synced);
        Self {
            stats: match_stats(&comps, &synced),
            leads: find_leads(&comps),
            names: Names::new(&data),
            comps,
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
    /// Returns true when new game data waits for a restart.
    pub fn apply_sync(&mut self, result: SyncResult) -> Result<bool, String> {
        let mut errors = Vec::new();
        let mut updated = false;
        if self.synced.set != self.data.set {
            self.synced = Synced::default();
        }
        let before = self.snapshot();
        let riot_patch = self.data.riot_patch();
        let mut keep = |name: &str, outcome: Result<(), String>| match outcome {
            Ok(()) => updated = true,
            Err(e) => errors.push(format!("{name}: {e}")),
        };
        let synced = &mut self.synced;
        keep(
            tr("TFTAcademy (augmenty)", "TFTAcademy (augments)"),
            result.academy.map(|scores| synced.academy = scores),
        );
        keep(
            tr("TFTAcademy (kompozycje)", "TFTAcademy (comps)"),
            result.comps.map(|comps| synced.comps = comps),
        );
        if let Some(second) = result.second {
            keep(
                tr("MetaTFT (augmenty)", "MetaTFT (augments)"),
                second.scores.map(|scores| synced.metatft = scores),
            );
            keep(
                "MetaTFT (Ranked)",
                second.ranked.map(|stats| synced.ranked = stats),
            );
            keep(
                "MetaTFT (Double Up)",
                second.double_up.map(|stats| synced.double_up = stats),
            );
            keep(
                tr("MetaTFT (itemy)", "MetaTFT (items)"),
                second.item_fits.map(|fits| synced.item_fits = fits),
            );
            keep(
                "MetaTFT (patch)",
                second.patch.map(|patch| synced.patch = patch),
            );
            keep(
                tr("MetaTFT (porady)", "MetaTFT (guides)"),
                second.pro.map(|pro| synced.pro = pro),
            );
        } else {
            // Nothing refreshes what an older version left, so it goes.
            synced.metatft.clear();
            synced.ranked.clear();
            synced.double_up.clear();
            synced.item_fits.clear();
            synced.pro.clear();
            synced.patch = riot_patch;
        }
        let path = self
            .synced_path
            .as_ref()
            .map(|path| path.with_file_name(DOWNLOADED));
        let mut newer = false;
        let game_data = result.game_data.and_then(|text| {
            newer = parse(&text)?.updated > self.data.updated;
            match path {
                Some(path) if newer => fs::write(path, text).map_err(|e| e.to_string()),
                _ => Ok(()),
            }
        });
        if let Err(e) = game_data {
            newer = false;
            errors.push(format!("{}: {e}", tr("dane gry", "game data")));
        }
        if updated {
            self.synced.set = self.data.set;
            if !before.patch.is_empty() && before.patch != self.synced.patch {
                self.synced.before = Some(before);
            }
            self.synced.format = FORMAT;
            self.synced.fetched = now();
            self.comps = all_comps(&self.data, &self.synced);
            self.stats = match_stats(&self.comps, &self.synced);
            self.leads = find_leads(&self.comps);
            if let Err(e) = write_json(self.synced_path.as_deref(), &self.synced) {
                errors.push(format!("{}: {e}", tr("zapis", "saving")));
            }
        }
        if errors.is_empty() {
            Ok(newer)
        } else {
            Err(errors.join("\n"))
        }
    }

    /// Weighted average of both tier lists, or the only one that has it.
    pub fn rating(&self, index: usize) -> Option<Rating> {
        let id = &self.data.augments.get(index)?.id;
        let score = |scores: &Scores| scores.get(id).copied();
        let score = match (score(&self.synced.academy), score(&self.synced.metatft)) {
            (Some(pro), Some(other)) => pro * PRO_SHARE + other * (1.0 - PRO_SHARE),
            (pro, other) => pro.or(other)?,
        };
        Some(Rating {
            tier: Tier::from_score(score),
            score,
        })
    }

    /// Ratings and results as they are now, to compare the next patch with.
    fn snapshot(&self) -> Before {
        let augments = self.data.augments.iter().enumerate();
        let results = |mode: usize| {
            let comps = self.comps.iter().zip(&self.stats);
            comps
                .filter_map(|(comp, stats)| {
                    Some((favourite_key(comp), stats[mode].as_ref()?.average))
                })
                .collect()
        };
        Before {
            patch: self.synced.patch.clone(),
            augments: augments
                .filter_map(|(index, augment)| {
                    Some((augment.id.clone(), self.rating(index)?.score))
                })
                .collect(),
            comps: [results(0), results(1)],
        }
    }

    /// Whether an augment got better since the last patch, and what it was
    /// then. None when it moved by less than a grade.
    pub fn augment_trend(&self, index: usize) -> Option<(bool, String)> {
        let before = self.synced.before.as_ref()?;
        let old = *before.augments.get(&self.data.augments.get(index)?.id)?;
        let new = self.rating(index)?.score;
        ((new - old).abs() >= 0.3).then(|| {
            let text = format!("Patch {}: {}", before.patch, grade(old));
            (new > old, text)
        })
    }

    /// The same for the average placement of a comp in the selected mode.
    pub fn comp_trend(&self, comp: usize) -> Option<(bool, String)> {
        let before = self.synced.before.as_ref()?;
        let key = favourite_key(self.comps.get(comp)?);
        let old = *before.comps[self.settings.mode as usize].get(&key)?;
        let new = self.comp_stat(comp)?.average;
        ((new - old).abs() >= 0.1).then(|| {
            let text = format!("Patch {}: {old:.2}", before.patch);
            (new < old, text)
        })
    }

    /// How strongly the guide of a comp recommends an augment, in tiers.
    pub fn augment_fit(&self, comp: usize, augment: usize) -> f32 {
        let (Some(comp), Some(augment)) = (self.comps.get(comp), self.data.augments.get(augment))
        else {
            return 0.0;
        };
        let guide: f32 = if comp.augments.contains(&augment.id) {
            1.0
        } else if comp.good_augments.contains(&augment.id) {
            0.6
        } else {
            0.0
        };
        let pro = comp.pro_augments.get(&augment.id).copied().unwrap_or(0.0);
        // Two guides that agree say more than one.
        let agreed = if guide > 0.0 && pro > 0.0 { 0.2 } else { 0.0 };
        guide.max(pro) + agreed
    }

    /// The strongest of the offered augments: the overall rating, raised for
    /// those that suit the chosen comp. None when there is no clear winner.
    pub fn best_augment(&self, cards: [Option<usize>; 3], comp: Option<usize>) -> Option<usize> {
        let score = |card: Option<usize>| -> Option<f32> {
            let augment = card?;
            let fit = comp.map_or(0.0, |comp| self.augment_fit(comp, augment));
            Some(self.rating(augment)?.score + fit)
        };
        let mut scores: Vec<(f32, usize)> = cards
            .into_iter()
            .enumerate()
            .filter_map(|(slot, card)| Some((score(card)?, slot)))
            .collect();
        scores.sort_by(|a, b| b.0.total_cmp(&a.0));
        match scores[..] {
            [first, second, ..] if first.0 - second.0 > 0.05 => Some(first.1),
            _ => None,
        }
    }

    /// "Patch 19.2b", or None before the first download.
    pub fn patch(&self) -> Option<String> {
        let patch = &self.synced.patch;
        (!patch.is_empty()).then(|| format!("Patch {patch}"))
    }

    /// When the downloaded data was last refreshed, in words.
    pub fn last_check(&self) -> String {
        if self.synced.fetched == 0 {
            return tr("nigdy", "never").into();
        }
        ago(now().saturating_sub(self.synced.fetched) / 60)
    }

    /// Folder with the user's settings, also used for downloaded files.
    pub fn cache_dir(&self) -> Option<&Path> {
        self.synced_path.as_ref()?.parent()
    }

    /// Name in the interface language.
    pub fn local<'a>(&'a self, name: &'a str) -> &'a str {
        if is_english() {
            return name;
        }
        self.names.polish.get(name).map_or(name, String::as_str)
    }

    /// Data Dragon id of a champion or item, which is also its icon key.
    pub fn id_of(&self, name: &str) -> Option<&str> {
        self.names.ids.get(name).map(String::as_str)
    }

    /// The best rated of the variants that `comp` belongs to.
    pub fn lead(&self, comp: usize) -> usize {
        self.leads.get(comp).copied().unwrap_or(comp)
    }

    /// All takes on the same comp, the best rated first.
    pub fn variants(&self, comp: usize) -> Vec<usize> {
        let lead = self.lead(comp);
        let others = (0..self.comps.len()).filter(|other| self.lead(*other) == lead);
        let mut variants: Vec<usize> = others.collect();
        variants.sort_by_key(|other| (*other != lead, self.comps[*other].tier));
        variants
    }

    /// Variants go by one name, with a number after the first.
    pub fn comp_name(&self, comp: usize) -> String {
        let Some(lead) = self.comps.get(self.lead(comp)) else {
            return String::new();
        };
        match self.variants(comp).iter().position(|other| *other == comp) {
            Some(place) if place > 0 => {
                format!("{}, {} {}", lead.name, tr("wariant", "variant"), place + 1)
            }
            _ => lead.name.clone(),
        }
    }

    /// A star belongs to all variants of a comp.
    pub fn is_favourite(&self, comp: usize) -> bool {
        self.variants(comp).into_iter().any(|comp| {
            self.settings
                .favourites
                .contains(&favourite_key(&self.comps[comp]))
        })
    }

    pub fn toggle_favourite(&mut self, comp: usize) {
        let keys = self.variants(comp).into_iter();
        let keys: Vec<String> = keys.map(|comp| favourite_key(&self.comps[comp])).collect();
        if self.is_favourite(comp) {
            for key in &keys {
                self.settings.favourites.remove(key);
            }
        } else {
            self.settings.favourites.extend(keys.into_iter().next());
        }
    }

    /// English name of an item or champion.
    pub fn name_of(&self, id: &str) -> Option<&str> {
        let items = self.data.items.iter().map(|item| (&item.id, &item.name));
        let champions = self.data.champions.iter().map(|c| (&c.id, &c.name));
        items
            .chain(champions)
            .find(|(other, _)| *other == id)
            .map(|(_, name)| name.as_str())
    }

    pub fn encounter(&self, id: &str) -> Option<&Encounter> {
        self.data.encounters.iter().find(|e| e.id == id)
    }

    pub fn item(&self, name: &str) -> Option<&Item> {
        self.data.items.iter().find(|item| item.name == name)
    }

    pub fn recipe(&self, item: &str) -> Option<&[String; 2]> {
        self.names.recipes.get(item)
    }

    /// Results of a comp in the selected mode.
    pub fn comp_stat(&self, comp: usize) -> Option<&CompStat> {
        self.stats.get(comp)?[self.settings.mode as usize].as_ref()
    }

    /// 0.0 - 1.0. Double Up has no tier list, so results decide there.
    pub fn strength(&self, comp: usize) -> f32 {
        match self.settings.mode {
            Mode::Ranked => self
                .comps
                .get(comp)
                .and_then(|c| c.tier)
                .map_or(0.3, |tier| tier.score() / 5.0),
            Mode::DoubleUp => self
                .comp_stat(comp)
                .map_or(0.3, |stat| ((5.0 - stat.average) / 1.5).clamp(0.0, 1.0)),
        }
    }

    /// Comp indices, strongest first for the selected mode. Of the variants
    /// of a comp only the best rated.
    pub fn comp_order(&self) -> Vec<usize> {
        let all = 0..self.comps.len();
        let mut order: Vec<usize> = all.filter(|comp| self.lead(*comp) == *comp).collect();
        order.sort_by(|a, b| self.strength(*b).total_cmp(&self.strength(*a)));
        // Stable, so the strongest stay first among the favourites too.
        order.sort_by_key(|comp| !self.is_favourite(*comp));
        order
    }

    #[cfg(test)]
    pub fn for_tests() -> Self {
        Self::load_from(None, None)
    }

    pub fn champion(&self, name: &str) -> Option<&Champion> {
        self.data.champions.iter().find(|c| c.name == name)
    }

    /// How many champions share the slots of a cost in the player's shop. The
    /// locked ones are not on sale; those of the comp count as unlocked.
    pub fn on_sale(&self, cost: u8, unlocked: impl Fn(&str) -> bool) -> u32 {
        let champions = self.data.champions.iter();
        champions
            // The few above 5 gold take the slots of 5-costs.
            .filter(|c| c.cost.min(5) == cost)
            .filter(|c| c.unlock.is_none() || unlocked(&c.name))
            .count() as u32
    }

    pub fn champion_cost(&self, name: &str) -> Option<u8> {
        self.champion(name).map(|c| c.cost)
    }
}

/// The built-in comps share one address, so the name belongs to it.
fn favourite_key(comp: &Comp) -> String {
    format!("{}#{}", comp.source, comp.name)
}

fn all_comps(data: &DataSet, synced: &Synced) -> Vec<Comp> {
    let mut comps: Vec<Comp> = synced.comps.iter().chain(&data.comps).cloned().collect();
    for comp in &mut comps {
        add_pro_guide(comp, synced);
    }
    comps
}

/// Two guides to the same comp: played the same way with at most one champion
/// swapped. Comps around one augment have no tier and stay on their own.
fn is_variant(a: &Comp, b: &Comp) -> bool {
    let missing = |from: &Comp, other: &Comp| {
        let has = |name: &str| other.board.iter().any(|unit| unit.name == name);
        from.board.iter().filter(|unit| !has(&unit.name)).count()
    };
    a.tier.is_some()
        && b.tier.is_some()
        && a.tempo == b.tempo
        && missing(a, b) <= 1
        && missing(b, a) <= 1
}

/// For each comp the best rated one that it is a variant of.
fn find_leads(comps: &[Comp]) -> Vec<usize> {
    let mut order: Vec<usize> = (0..comps.len()).collect();
    // Stable, so of equal ones the first in the list leads.
    order.sort_by_key(|comp| comps[*comp].tier);
    let mut leads: Vec<usize> = (0..comps.len()).collect();
    let mut found: Vec<usize> = Vec::new();
    for comp in order {
        let lead = found
            .iter()
            .find(|lead| is_variant(&comps[**lead], &comps[comp]));
        match lead {
            Some(lead) => leads[comp] = *lead,
            None => found.push(comp),
        }
    }
    leads
}

/// Adds the tips and augments of the second guide, if it covers the comp.
fn add_pro_guide(comp: &mut Comp, synced: &Synced) {
    const ALIKE: f32 = 0.5;
    let Some(carry) = &comp.carry else {
        return;
    };
    let units: BTreeSet<String> = comp.board.iter().map(|unit| unit.name.clone()).collect();
    let Some((_, guide)) = synced
        .pro
        .iter()
        .map(|guide| (guide.likeness(carry, &units), guide))
        .filter(|(likeness, _)| *likeness >= ALIKE)
        .max_by(|a, b| a.0.total_cmp(&b.0))
    else {
        return;
    };
    comp.notes
        .extend(guide.notes.iter().cloned().map(Text::english));
    comp.pro_augments = guide
        .augments
        .iter()
        .filter_map(|(id, tier)| {
            let weight = match tier {
                Tier::S => 1.0,
                Tier::A => 0.6,
                Tier::B => 0.3,
                _ => return None,
            };
            Some((id.clone(), weight))
        })
        .collect();
}

/// Pairs each comp with the statistics of the most similar final board.
fn match_stats(comps: &[Comp], synced: &Synced) -> Vec<[Option<CompStat>; 2]> {
    let closest = |comp: &Comp, stats: &[CompStat]| -> Option<CompStat> {
        let units: HashSet<&str> = comp.board.iter().map(|u| u.name.as_str()).collect();
        let similarity = |stat: &CompStat| {
            let common = stat
                .units
                .iter()
                .filter(|name| units.contains(name.as_str()))
                .count();
            common as f32 / (units.len() + stat.units.len() - common).max(1) as f32
        };
        let (score, stat) = stats
            .iter()
            .map(|stat| (similarity(stat), stat))
            .max_by(|a, b| a.0.total_cmp(&b.0))?;
        (score >= MIN_OVERLAP).then(|| stat.clone())
    };
    comps
        .iter()
        .map(|comp| {
            [
                closest(comp, &synced.ranked),
                closest(comp, &synced.double_up),
            ]
        })
        .collect()
}

fn write_json(path: Option<&Path>, value: &impl Serialize) -> Result<(), String> {
    let path = path.ok_or(tr("zapis jest wyłączony", "saving is disabled"))?;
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
        ("roi_items", &mut settings.roi_items, default.roi_items),
    ] {
        if !roi.is_valid() {
            warnings.push(format!(
                "{name}: {}",
                tr(
                    "obszar poza ekranem, używam domyślnego",
                    "region is off screen, using the default"
                )
            ));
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
        return Err(format!("unsupported schema {}", data.schema));
    }
    let champions: HashSet<_> = data.champions.iter().map(|c| c.name.as_str()).collect();
    let traits: HashSet<_> = data.traits.iter().map(|t| t.name.as_str()).collect();
    let mut ids = HashSet::new();
    for augment in &data.augments {
        if !ids.insert(&augment.id) {
            return Err(format!("duplicate augment {}", augment.id));
        }
    }
    for comp in &data.comps {
        if let Some(tempo) = &comp.tempo
            && !data.tempo.iter().any(|t| t.id == *tempo)
        {
            return Err(format!("{}: no tempo plan {tempo}", comp.name));
        }
        if let Some(name) = comp.traits.iter().find(|t| !traits.contains(t.as_str())) {
            return Err(format!("{}: unknown trait {name}", comp.name));
        }
        let mut taken = HashSet::new();
        for unit in &comp.board {
            if unit.row >= BOARD_ROWS || unit.col >= BOARD_COLS {
                return Err(format!("{}: {} is off the board", comp.name, unit.name));
            }
            if !taken.insert((unit.row, unit.col)) {
                return Err(format!("{}: two units on one hex", comp.name));
            }
            let mut names = std::iter::once(&unit.name).chain(&unit.alternatives);
            if let Some(name) = names.find(|n| !champions.contains(n.as_str())) {
                return Err(format!("{}: unknown unit {name}", comp.name));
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
        let mut index = Self::new(
            data.traits
                .iter()
                .map(|t| (t.name.as_str(), t.name_pl.as_deref())),
        );
        // OCR reads the slash in K/DA as a letter or drops it.
        for (at, name) in data.traits.iter().map(|t| &t.name).enumerate() {
            if name.contains('/') {
                for slash in ["", "i", "l", "1"] {
                    index
                        .entries
                        .push((at, normalize(&name.replace('/', slash))));
                }
            }
        }
        index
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
    use crate::sources::{ProBoard, ProComp, Second};

    fn data() -> DataSet {
        embedded()
    }

    fn augment(text: &str) -> Option<String> {
        let data = data();
        let (index, _) = NameIndex::augments(&data).best(text)?;
        Some(data.augments[index].name.clone())
    }

    #[test]
    fn a_misread_slash_is_still_a_trait() {
        let data = data();
        let index = NameIndex::traits(&data);
        for text in ["K/DA", "KIDA", "KlDA", "KDA"] {
            let found = index
                .best(text)
                .map(|(at, _)| data.traits[at].name.as_str());
            assert_eq!(found, Some("K/DA"), "{text}");
        }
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
    fn newer_game_data_is_kept_for_the_next_start() {
        let dir = std::env::temp_dir().join(format!("tft-lite-data-{}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        let settings = Some(dir.join("user.json"));
        let mut store = Store::load_from(None, settings.clone());
        let today = store.data.updated.clone();
        let sync = |text: String| SyncResult {
            academy: Ok(Default::default()),
            comps: Ok(Vec::new()),
            game_data: Ok(text),
            second: None,
        };
        assert!(store.apply_sync(sync("{}".into())).is_err());
        let field = |day: &str| format!("\"updated\": \"{day}\"");
        assert!(EMBEDDED.contains(&field(&today)));
        let newer = EMBEDDED.replace(&field(&today), &field("2999-01-01"));
        store.synced.pro = vec![ProComp::default()];
        assert_eq!(store.apply_sync(sync(newer)), Ok(true));
        // Without the second source its leftovers go, and Riot's patch counts.
        assert!(store.synced.pro.is_empty());
        let patch = store.patch().unwrap();
        assert!(
            store
                .data
                .data_version
                .starts_with(&patch["Patch ".len()..])
        );
        let next = Store::load_from(None, settings);
        assert_eq!(next.data.updated, "2999-01-01");
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn payouts_add_up_and_name_known_things() {
        let store = Store::for_tests();
        let payouts = &store.data.payouts;
        assert_eq!((payouts.len(), store.data.rewards.len()), (5, 3));
        for payout in payouts.iter().chain(&store.data.rewards) {
            assert!(payout.steps.is_sorted_by_key(|step| step.from));
            for step in &payout.steps {
                let sum: f32 = step.options.iter().map(|option| option.chance).sum();
                let unknown = step.options.iter().all(|option| option.chance == 0.0);
                assert!(
                    unknown || (sum - 1.0).abs() < 0.01,
                    "{} {}",
                    payout.key,
                    step.from
                );
                for drop in step.options.iter().flat_map(|option| &option.loot) {
                    let known = drop.id.as_deref().map(|id| store.name_of(id).is_some());
                    assert!(known.unwrap_or(drop.kind.is_some()), "{drop:?}");
                }
            }
        }
        let locked = store.data.champions.iter().filter(|c| c.unlock.is_some());
        assert!(locked.count() > 25);
    }

    #[test]
    fn twins_share_one_place_on_the_list() {
        let mut store = Store::for_tests();
        let count = store.comps.len();
        assert_eq!(store.comp_order().len(), count, "built-in comps differ");
        let first = store.comps.iter().position(|c| c.tier == Some(Tier::A));
        let first = first.unwrap();

        // The same comp from a guide that rates it higher and swaps one unit.
        let mut twin = store.comps[first].clone();
        twin.name = "Twin".into();
        twin.source = "twin".into();
        twin.tier = Some(Tier::S);
        twin.board[0].name = "Somebody else".into();
        // A comp around an augment and one played in another way.
        let mut special = twin.clone();
        special.tier = None;
        let mut other = twin.clone();
        other.tempo = None;
        store.comps.extend([twin, special, other]);
        store.stats.resize(count + 3, [None, None]);
        store.leads = find_leads(&store.comps);

        assert_eq!(store.comp_order().len(), count + 2);
        assert_eq!(store.variants(first), [count, first]);
        assert_eq!(store.variants(count), [count, first]);
        assert_eq!(store.variants(count + 1), [count + 1]);
        assert_eq!(store.comp_name(count), "Twin");
        assert!(store.comp_name(first).starts_with("Twin, "));

        // The star stays with the comp whichever variant is open.
        store.toggle_favourite(first);
        assert!(store.is_favourite(count));
        assert_eq!(store.comp_order()[0], count);
        store.toggle_favourite(count);
        assert!(!store.is_favourite(first));
    }

    #[test]
    fn favourites_go_first() {
        let mut store = Store::for_tests();
        let last = *store.comp_order().last().unwrap();
        store.toggle_favourite(last);
        assert_eq!(store.comp_order()[0], last);
        assert_eq!(store.settings.favourites.len(), 1);
        store.toggle_favourite(last);
        assert_ne!(store.comp_order()[0], last);
    }

    #[test]
    fn the_last_check_is_told_in_words() {
        assert!(ago(5).starts_with("5 min"));
        assert!(ago(90).starts_with("1 h"));
        assert!(ago(2879).starts_with("47 h"));
        assert!(ago(2880).starts_with("2 d"));
    }

    #[test]
    fn the_best_augment_depends_on_the_comp() {
        let mut store = Store::for_tests();
        let ids: Vec<String> = store.data.augments[..3]
            .iter()
            .map(|augment| augment.id.clone())
            .collect();
        store.synced.academy = [
            (ids[0].clone(), 4.0),
            (ids[1].clone(), 3.5),
            (ids[2].clone(), 3.0),
        ]
        .into();
        let cards = [Some(0), Some(1), Some(2)];
        assert_eq!(store.best_augment(cards, None), Some(0));
        assert_eq!(store.best_augment(cards, Some(0)), Some(0));
        store.comps[0].augments = vec![ids[1].clone()];
        store.comps[0].good_augments = vec![ids[2].clone()];
        assert_eq!(store.best_augment(cards, Some(0)), Some(1));
        // One card alone, or a tie, is no choice to recommend.
        assert_eq!(store.best_augment([Some(0), None, None], None), None);
        assert_eq!(store.best_augment([Some(0), Some(0), None], None), None);
    }

    #[test]
    fn ratings_and_statistics_survive_a_restart() {
        let dir = std::env::temp_dir().join(format!("tft-lite-test-{}", std::process::id()));
        let path = dir.join("user.json");
        let mut store = Store::load_from(None, Some(path.clone()));
        let id = store.data.augments[0].id.clone();
        let tier = |store: &Store| store.rating(0).map(|r| r.tier);
        assert_eq!(tier(&store), None);

        let stat = CompStat {
            units: store.data.comps[0]
                .board
                .iter()
                .map(|unit| unit.name.clone())
                .collect(),
            games: 100,
            average: 4.0,
        };
        let scores = |score: f32| Ok([(id.clone(), score)].into());
        let guide = ProComp {
            boards: vec![ProBoard {
                units: stat.units.iter().cloned().collect(),
                carries: store.data.comps[0].carry.iter().cloned().collect(),
            }],
            notes: vec!["Roll at 6".into()],
            augments: [(id.clone(), Tier::A)].into(),
        };
        store
            .apply_sync(SyncResult {
                academy: scores(5.0),
                comps: Ok(vec![store.data.comps[0].clone()]),
                game_data: Ok(EMBEDDED.into()),
                second: Some(Second {
                    scores: scores(3.0),
                    ranked: Ok(Vec::new()),
                    double_up: Ok(vec![stat.clone()]),
                    item_fits: Ok([("Dawncore".to_owned(), Vec::new())].into()),
                    patch: Ok("19.2b".into()),
                    pro: Ok(vec![guide]),
                }),
            })
            .map(|newer| assert!(!newer, "the same data is not an update"))
            .unwrap();
        assert_eq!(tier(&store), Some(Tier::A));
        assert_eq!(store.rating(0).unwrap().grade(), "A+");
        assert_eq!(store.comps.len(), store.data.comps.len() + 1);
        assert_eq!(store.comps[0].notes.last().unwrap().get(), "Roll at 6");
        assert!(store.augment_fit(0, 0) > 0.5);

        // The first download has nothing to compare with.
        assert_eq!(store.augment_trend(0), None);

        // A failed refresh keeps the old copy and is reported.
        let failed = store.apply_sync(SyncResult {
            academy: Err("offline".into()),
            comps: Err("offline".into()),
            game_data: Err("offline".into()),
            second: Some(Second {
                scores: Err("offline".into()),
                ranked: Err("offline".into()),
                double_up: Err("offline".into()),
                item_fits: Err("offline".into()),
                patch: Err("offline".into()),
                pro: Err("offline".into()),
            }),
        });
        assert!(failed.is_err());
        assert_eq!(store.synced.patch, "19.2b");
        assert_eq!(tier(&store), Some(Tier::A));
        assert!(store.synced.before.is_none());

        // The next patch is worse for the augment and better for the comp.
        let better = CompStat {
            average: 3.7,
            ..stat.clone()
        };
        store
            .apply_sync(SyncResult {
                academy: scores(4.0),
                comps: Ok(vec![store.data.comps[0].clone()]),
                game_data: Ok(EMBEDDED.into()),
                second: Some(Second {
                    scores: scores(3.0),
                    ranked: Ok(Vec::new()),
                    double_up: Ok(vec![better]),
                    item_fits: Ok([("Dawncore".to_owned(), Vec::new())].into()),
                    patch: Ok("19.3".into()),
                    pro: Ok(Vec::new()),
                }),
            })
            .unwrap();
        let trend = store.augment_trend(0);
        assert_eq!(trend, Some((false, "Patch 19.2b: A+".into())));
        assert_eq!(store.comp_trend(0), None, "no Ranked results");
        store.settings.mode = Mode::DoubleUp;
        let trend = store.comp_trend(0);
        assert_eq!(trend, Some((true, "Patch 19.2b: 4.00".into())));
        store.settings.mode = Mode::default();

        store.save_settings().unwrap();
        store.save_settings().unwrap();

        let mut store = Store::load_from(None, Some(path.clone()));
        assert!(!store.synced.is_stale(19));
        assert_eq!(tier(&store), Some(Tier::A));
        store.settings.mode = Mode::DoubleUp;
        assert_eq!(store.comp_stat(0).map(|stat| stat.games), Some(100));
        store.settings.mode = Mode::default();
        assert!(store.comp_stat(0).is_none());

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
