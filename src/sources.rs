//! Downloads pro tier lists. Runs once in the background when the local copy
//! is old, or when the user asks. Nothing is polled during a game.

use std::{
    collections::{BTreeMap, BTreeSet, HashMap, HashSet},
    thread,
    time::{SystemTime, UNIX_EPOCH},
};

use serde::{Deserialize, Serialize, de::DeserializeOwned};
use serde_json::Value;
use windows::{
    Foundation::Uri,
    Storage::Streams::{DataReader, IBuffer},
    Web::Http::HttpClient,
    Win32::System::{
        Threading::{GetCurrentThread, SetThreadPriority, THREAD_PRIORITY_BELOW_NORMAL},
        WinRT::{RO_INIT_MULTITHREADED, RoInitialize},
    },
    core::HSTRING,
};

use crate::{
    lang::{Text, tr},
    model::{
        BOARD_COLS, BOARD_ROWS, BoardUnit, Comp, CompOrigin, CompStat, DataSet, ItemFit, ItemKind,
        Tier, UnitItems,
    },
};

const ACADEMY_AUGMENTS: &str = "https://tftacademy.com/api/tierlist/augments";
const ACADEMY_COMPS: &str = "https://tftacademy.com/api/tierlist/comps";
/// The second source of ratings, and the only one of statistics. Its terms ask
/// for written permission before anything outside its own site uses the data,
/// so nothing is requested from there until that is settled.
const SECOND_SOURCE: bool = false;
const METATFT_AUGMENTS: &str = "https://api-hc.metatft.com/tft-stat-api/augments_tiers";
/// Queue 1100 is Ranked, 1160 is Double Up.
const METATFT_COMPS: &str = "https://api-hc.metatft.com/tft-comps-api/comps_data?queue=";
const METATFT_ITEMS: &str = "https://api-hc.metatft.com/tft-comps-api/unit_items";
/// Fewer games with an item say nothing.
const ITEM_MIN_GAMES: u32 = 50;
/// Champions kept per item.
const ITEM_UNITS: usize = 12;
const METATFT_PRO: &str = "https://api-hc.metatft.com/tft-stat-api/pro-comps";
const METATFT_PATCH: &str = "https://api-hc.metatft.com/tft-stat-api/patch";
/// The data file of this project, so names can change without a new release.
const GAME_DATA: &str =
    "https://raw.githubusercontent.com/enviGit/tft-lite-overlay/main/data/set19.json";
/// Raised when more is kept, so that older copies are downloaded again.
pub const FORMAT: u32 = 4;
const MAX_AGE_SECS: u64 = 12 * 60 * 60;

/// Augment id to its score, see [`Tier::score`].
pub type Scores = BTreeMap<String, f32>;

/// Item name to the champions that do best with it, best first.
pub type ItemFits = BTreeMap<String, Vec<ItemFit>>;

/// Guide of a high-ranked player to one comp, with its variants.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct ProComp {
    pub boards: Vec<ProBoard>,
    pub notes: Vec<String>,
    /// Augment id to its tier within this comp.
    pub augments: BTreeMap<String, Tier>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct ProBoard {
    pub units: BTreeSet<String>,
    /// Champions that hold two or more items.
    pub carries: BTreeSet<String>,
}

impl ProComp {
    /// 0.0 - 1.0: how alike the most similar variant with this carry is.
    pub fn likeness(&self, carry: &str, units: &BTreeSet<String>) -> f32 {
        self.boards
            .iter()
            .filter(|board| board.carries.contains(carry))
            .map(|board| {
                let shared = board.units.intersection(units).count();
                shared as f32 / board.units.union(units).count().max(1) as f32
            })
            .fold(0.0, f32::max)
    }
}

/// Local copy, stored as `sources.json` next to the user settings.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Synced {
    pub format: u32,
    pub set: u32,
    /// Unix time of the last attempt that brought anything.
    pub fetched: u64,
    pub academy: Scores,
    pub metatft: Scores,
    pub comps: Vec<Comp>,
    pub ranked: Vec<CompStat>,
    pub double_up: Vec<CompStat>,
    pub item_fits: ItemFits,
    /// Patch of the statistics, with the letter of a hotfix: 19.2b.
    pub patch: String,
    pub pro: Vec<ProComp>,
    /// How things stood when the patch before this one ended.
    pub before: Option<Before>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Before {
    pub patch: String,
    /// Average rating per augment.
    pub augments: Scores,
    /// Average placement per comp, for Ranked and Double Up.
    pub comps: [BTreeMap<String, f32>; 2],
}

impl Synced {
    pub fn is_stale(&self, set: u32) -> bool {
        self.set != set
            || self.format != FORMAT
            || now().saturating_sub(self.fetched) > MAX_AGE_SECS
    }
}

pub fn now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_secs())
}

pub struct SyncResult {
    pub academy: Result<Scores, String>,
    pub comps: Result<Vec<Comp>, String>,
    /// Text of the data file, not checked yet.
    pub game_data: Result<String, String>,
    /// None while the second source is switched off.
    pub second: Option<Second>,
}

pub struct Second {
    pub scores: Result<Scores, String>,
    pub ranked: Result<Vec<CompStat>, String>,
    pub double_up: Result<Vec<CompStat>, String>,
    pub item_fits: Result<ItemFits, String>,
    pub patch: Result<String, String>,
    pub pro: Result<Vec<ProComp>, String>,
}

/// Translates the ids used by the sites into the names used here.
pub struct Lookup {
    set: u32,
    augments: HashMap<String, String>,
    champions: HashMap<String, (String, Vec<String>)>,
    items: HashMap<String, String>,
    /// Ids of everything a champion can wear, except components.
    worn: BTreeSet<String>,
}

impl Lookup {
    pub fn new(data: &DataSet) -> Self {
        let mut augments = HashMap::new();
        for augment in &data.augments {
            for id in std::iter::once(&augment.id).chain(&augment.aliases) {
                augments.insert(id.clone(), augment.id.clone());
            }
        }
        Self {
            set: data.set,
            augments,
            champions: data
                .champions
                .iter()
                .map(|c| (c.id.clone(), (c.name.clone(), c.traits.clone())))
                .collect(),
            items: data
                .items
                .iter()
                .map(|i| (i.id.clone(), i.name.clone()))
                .collect(),
            worn: data
                .items
                .iter()
                .filter(|i| i.kind().is_some_and(ItemKind::is_worn))
                .map(|i| i.id.clone())
                .collect(),
        }
    }
}

/// Starts a background thread that may use WinRT and yields to the game.
pub fn spawn(name: &str, work: impl FnOnce() + Send + 'static) -> Result<(), String> {
    thread::Builder::new()
        .name(name.into())
        .spawn(move || {
            // SAFETY: affects only this thread, which owns no COM objects yet.
            unsafe {
                let _ = RoInitialize(RO_INIT_MULTITHREADED);
                let _ = SetThreadPriority(GetCurrentThread(), THREAD_PRIORITY_BELOW_NORMAL);
            }
            work();
        })
        .map(|_| ())
        .map_err(|e| e.to_string())
}

/// Must run on a thread started with [`spawn`].
pub fn download(lookup: &Lookup) -> SyncResult {
    let http = Http::new();
    let get = |url: &str| http.as_ref().map_err(Clone::clone)?.get(url);
    let stats = |queue: u32| {
        get(&format!("{METATFT_COMPS}{queue}")).and_then(|raw| metatft_comps(&raw, queue, lookup))
    };
    SyncResult {
        academy: get(ACADEMY_AUGMENTS).and_then(|raw| academy_augments(&raw, lookup)),
        comps: get(ACADEMY_COMPS).and_then(|raw| academy_comps(&raw, lookup)),
        game_data: get(GAME_DATA).and_then(|raw| String::from_utf8(raw).map_err(|e| e.to_string())),
        second: SECOND_SOURCE.then(|| Second {
            scores: get(METATFT_AUGMENTS).and_then(|raw| metatft_augments(&raw, lookup)),
            ranked: stats(1100),
            double_up: stats(1160),
            item_fits: get(METATFT_ITEMS).and_then(|raw| metatft_items(&raw, lookup)),
            patch: get(METATFT_PATCH).and_then(|raw| metatft_patch(&raw)),
            pro: get(METATFT_PRO).and_then(|raw| metatft_pro(&raw, lookup)),
        }),
    }
}

/// The HTTP client built into Windows, so no TLS library is shipped.
pub struct Http(HttpClient);

impl Http {
    pub fn new() -> Result<Self, String> {
        let create = || -> windows::core::Result<HttpClient> {
            let client = HttpClient::new()?;
            client.DefaultRequestHeaders()?.TryAppendWithoutValidation(
                &HSTRING::from("User-Agent"),
                &HSTRING::from("tft-lite-overlay"),
            )?;
            Ok(client)
        };
        create().map(Self).map_err(|e| e.message())
    }

    pub fn buffer(&self, url: &str) -> windows::core::Result<IBuffer> {
        self.0
            .GetBufferAsync(&Uri::CreateUri(&HSTRING::from(url))?)?
            .join()
    }

    pub fn get(&self, url: &str) -> Result<Vec<u8>, String> {
        self.buffer(url)
            .and_then(|buffer| bytes_of(&buffer))
            .map_err(|e| e.message().trim().to_owned())
    }
}

pub fn bytes_of(buffer: &IBuffer) -> windows::core::Result<Vec<u8>> {
    let mut bytes = vec![0; buffer.Length()? as usize];
    DataReader::FromBuffer(buffer)?.ReadBytes(&mut bytes)?;
    Ok(bytes)
}

pub fn decode<T: DeserializeOwned>(raw: &[u8]) -> Result<T, String> {
    serde_json::from_slice(raw).map_err(|e| {
        format!(
            "{}: {e}",
            tr("zmienił się format danych", "data format changed")
        )
    })
}

fn non_empty(scores: Scores) -> Result<Scores, String> {
    if scores.is_empty() {
        Err(tr("brak ocen dla tego setu", "no ratings for this set").into())
    } else {
        Ok(scores)
    }
}

fn academy_augments(raw: &[u8], lookup: &Lookup) -> Result<Scores, String> {
    #[derive(Deserialize)]
    struct Response {
        augments_tierlists: Vec<List>,
    }
    #[derive(Deserialize)]
    struct List {
        set: u32,
        stage: String,
        tier: BTreeMap<String, Vec<String>>,
    }
    let response: Response = decode(raw)?;
    let mut scores = Scores::new();
    // "All" is the overview; the other lists repeat it per stage.
    for list in response
        .augments_tierlists
        .iter()
        .filter(|list| list.set == lookup.set && list.stage == "All")
    {
        for (label, ids) in &list.tier {
            let Some(tier) = Tier::from_label(label) else {
                continue;
            };
            for id in ids.iter().filter_map(|id| lookup.augments.get(id)) {
                scores.insert(id.clone(), tier.score());
            }
        }
    }
    non_empty(scores)
}

fn metatft_augments(raw: &[u8], lookup: &Lookup) -> Result<Scores, String> {
    #[derive(Deserialize)]
    struct Response {
        tft_set: String,
        content: Outer,
    }
    #[derive(Deserialize)]
    struct Outer {
        content: Inner,
    }
    #[derive(Deserialize)]
    struct Inner {
        #[serde(rename = "tierList")]
        tier_list: Vec<Row>,
    }
    #[derive(Deserialize)]
    struct Row {
        label: String,
        content: Vec<Entry>,
    }
    #[derive(Deserialize)]
    struct Entry {
        id: String,
    }
    let response: Response = decode(raw)?;
    if response.tft_set != format!("TFTSet{}", lookup.set) {
        return Err(format!(
            "{} {}",
            tr("lista dotyczy", "the list is for"),
            response.tft_set
        ));
    }
    let mut scores = Scores::new();
    for row in &response.content.content.tier_list {
        let Some(tier) = Tier::from_label(&row.label) else {
            continue;
        };
        for entry in &row.content {
            if let Some(id) = lookup.augments.get(&entry.id) {
                scores.insert(id.clone(), tier.score());
            }
        }
    }
    non_empty(scores)
}

fn metatft_comps(raw: &[u8], queue: u32, lookup: &Lookup) -> Result<Vec<CompStat>, String> {
    #[derive(Deserialize)]
    struct Response {
        results: Results,
        tft_set: String,
        queue_id: u32,
    }
    #[derive(Deserialize)]
    struct Results {
        data: Data,
    }
    #[derive(Deserialize)]
    struct Data {
        cluster_details: BTreeMap<String, Cluster>,
    }
    #[derive(Deserialize)]
    struct Cluster {
        units_string: String,
        overall: Overall,
    }
    #[derive(Deserialize)]
    struct Overall {
        count: u32,
        avg: f32,
    }
    let response: Response = decode(raw)?;
    if response.tft_set != format!("TFTSet{}", lookup.set) || response.queue_id != queue {
        return Err(tr(
            "dane z innego setu lub trybu",
            "data for another set or mode",
        )
        .into());
    }
    Ok(response
        .results
        .data
        .cluster_details
        .into_values()
        .map(|cluster| {
            let units: BTreeSet<String> = cluster
                .units_string
                .split(", ")
                .filter_map(|id| Some(lookup.champions.get(id)?.0.clone()))
                .collect();
            CompStat {
                units: units.into_iter().collect(),
                games: cluster.overall.count,
                average: cluster.overall.avg,
            }
        })
        .collect())
}

fn metatft_patch(raw: &[u8]) -> Result<String, String> {
    #[derive(Deserialize)]
    struct Patch {
        patch: String,
        /// Letter of the hotfix.
        b_patch_version: Option<String>,
    }
    let patch: Patch = decode(raw)?;
    Ok(patch.patch + &patch.b_patch_version.unwrap_or_default())
}

/// Written by hand in an editor, so parts may be missing or empty in any way.
fn metatft_pro(raw: &[u8], lookup: &Lookup) -> Result<Vec<ProComp>, String> {
    fn list(value: &Value) -> impl Iterator<Item = &Value> {
        value.as_array().into_iter().flatten()
    }
    let response: Value = decode(raw)?;
    let set = format!("TFTSet{}", lookup.set);
    // Collections of odds and ends are not guides to one comp.
    let collections: HashSet<&str> = list(&response["content"]["comps"])
        .filter(|entry| entry["tier"] == "X")
        .filter_map(|entry| entry["data"]["$ref"].as_str()?.rsplit('/').next())
        .collect();
    let mut guides = Vec::new();
    for guide in list(&response["refs"]) {
        let content = &guide["content"];
        let id = guide["content_id"].as_str().unwrap_or_default();
        if content["setKey"] != set.as_str() || collections.contains(id) {
            continue;
        }
        let mut comp = ProComp::default();
        let mut notes = BTreeSet::new();
        for variant in std::iter::once(content).chain(list(&content["variations"])) {
            let mut board = ProBoard::default();
            for unit in variant["unit_positions"].as_object().into_iter().flatten() {
                let unit = unit.1;
                let Some((name, _)) = unit["apiName"]
                    .as_str()
                    .and_then(|id| lookup.champions.get(id))
                else {
                    continue;
                };
                board.units.insert(name.clone());
                if list(&unit["items"]).count() >= 2 {
                    board.carries.insert(name.clone());
                }
            }
            if !board.units.is_empty() {
                comp.boards.push(board);
            }
            for line in variant["notes"].as_str().unwrap_or_default().lines() {
                let line = line.trim().trim_start_matches('-').trim();
                if !line.is_empty() && notes.insert(line.to_owned()) {
                    comp.notes.push(line.to_owned());
                }
            }
            for tier in list(&variant["tiers"]) {
                let Some(label) = tier["label"].as_str().and_then(Tier::from_label) else {
                    continue;
                };
                for augment in list(&tier["content"]) {
                    if let Some(id) = augment["apiName"]
                        .as_str()
                        .and_then(|id| lookup.augments.get(id))
                    {
                        comp.augments.entry(id.clone()).or_insert(label);
                    }
                }
            }
        }
        guides.push(comp);
    }
    if guides.is_empty() {
        return Err(tr("brak porad dla tego setu", "no guides for this set").into());
    }
    Ok(guides)
}

fn metatft_items(raw: &[u8], lookup: &Lookup) -> Result<ItemFits, String> {
    #[derive(Deserialize)]
    struct Response {
        results: Vec<Row>,
        tft_set: String,
    }
    /// Without an item this is the champion overall, and the other way round.
    #[derive(Deserialize)]
    struct Row {
        unit: Option<String>,
        #[serde(rename = "itemName")]
        item: Option<String>,
        count: u32,
        /// Sum of placements.
        place: u64,
    }
    let response: Response = decode(raw)?;
    if response.tft_set != format!("TFTSet{}", lookup.set) {
        return Err(tr("dane z innego setu", "data for another set").into());
    }
    let average = |row: &Row| row.place as f32 / row.count.max(1) as f32;
    let usual: HashMap<&str, f32> = response
        .results
        .iter()
        .filter(|row| row.item.is_none())
        .filter_map(|row| Some((row.unit.as_deref()?, average(row))))
        .collect();
    let mut fits = ItemFits::new();
    for row in &response.results {
        let (Some(unit), Some(item)) = (&row.unit, &row.item) else {
            continue;
        };
        if row.count < ITEM_MIN_GAMES || !lookup.worn.contains(item) {
            continue;
        }
        let (Some((name, _)), Some(item), Some(usual)) = (
            lookup.champions.get(unit),
            lookup.items.get(item),
            usual.get(unit.as_str()),
        ) else {
            continue;
        };
        let games = row.count as f32;
        let gain = (usual - average(row)) * games / (games + 150.0);
        if gain > 0.05 {
            fits.entry(item.clone()).or_default().push(ItemFit {
                unit: name.clone(),
                games: row.count,
                average: average(row),
                gain,
            });
        }
    }
    for units in fits.values_mut() {
        units.sort_by(|a, b| b.gain.total_cmp(&a.gain));
        // Two forms of one champion share a name.
        let mut seen = BTreeSet::new();
        units.retain(|fit| seen.insert(fit.unit.clone()));
        units.truncate(ITEM_UNITS);
    }
    if fits.is_empty() {
        return Err(tr("brak danych o itemach", "no item data").into());
    }
    Ok(fits)
}

fn academy_comps(raw: &[u8], lookup: &Lookup) -> Result<Vec<Comp>, String> {
    #[derive(Deserialize)]
    struct Response {
        guides: Vec<Guide>,
    }
    #[derive(Deserialize)]
    #[serde(rename_all = "camelCase")]
    struct Guide {
        title: String,
        set: u32,
        tier: String,
        is_public: bool,
        comp_slug: String,
        #[serde(default)]
        style: String,
        final_comp: Vec<Unit>,
        #[serde(default)]
        max_cap: Vec<Unit>,
        #[serde(default)]
        tips: Vec<Tip>,
        main_champion: Option<Id>,
        #[serde(default)]
        early_comp: Vec<Unit>,
        #[serde(default)]
        alt_builds: Vec<Unit>,
        #[serde(default)]
        carousel: Vec<Id>,
        #[serde(default)]
        augments: Vec<Id>,
        #[serde(default)]
        overlay_augments: Vec<Id>,
    }
    #[derive(Deserialize)]
    #[serde(rename_all = "camelCase")]
    struct Id {
        api_name: String,
    }
    #[derive(Deserialize)]
    #[serde(rename_all = "camelCase")]
    struct Unit {
        api_name: String,
        board_index: Option<usize>,
        #[serde(default)]
        items: Vec<String>,
        stars: Option<u8>,
        #[serde(default)]
        predecessors: Vec<String>,
    }
    #[derive(Deserialize)]
    struct Tip {
        stage: String,
        tip: String,
    }

    let champion = |id: &String| Some(lookup.champions.get(id)?.0.clone());
    let items = |ids: &[String]| -> Vec<String> {
        ids.iter()
            .filter_map(|id| lookup.items.get(id).cloned())
            .collect()
    };
    let with_items = |units: &[Unit]| -> Vec<UnitItems> {
        units
            .iter()
            .filter_map(|unit| {
                Some(UnitItems {
                    name: champion(&unit.api_name)?,
                    items: items(&unit.items),
                })
            })
            .collect()
    };

    let augments = |list: &[Id]| -> Vec<String> {
        list.iter()
            .filter_map(|augment| lookup.augments.get(&augment.api_name).cloned())
            .collect()
    };

    let response: Response = decode(raw)?;
    let mut comps = Vec::new();
    for guide in response
        .guides
        .into_iter()
        .filter(|g| g.is_public && g.set == lookup.set)
    {
        let mut board = Vec::new();
        let mut taken = BTreeSet::new();
        let mut counts: BTreeMap<&String, usize> = BTreeMap::new();
        for unit in &guide.final_comp {
            // Summons such as the Infernal Idol are not champions.
            let (Some((name, traits)), Some(index)) =
                (lookup.champions.get(&unit.api_name), unit.board_index)
            else {
                continue;
            };
            if index >= BOARD_ROWS * BOARD_COLS || !taken.insert(index) {
                continue;
            }
            for name in traits {
                *counts.entry(name).or_default() += 1;
            }
            board.push(BoardUnit {
                name: name.clone(),
                row: index / BOARD_COLS,
                col: index % BOARD_COLS,
                items: items(&unit.items),
                alternatives: guide
                    .max_cap
                    .iter()
                    .filter(|late| late.predecessors.contains(&unit.api_name))
                    .filter_map(|late| champion(&late.api_name))
                    .collect(),
                stars: unit.stars.filter(|stars| *stars >= 3),
            });
        }
        if board.is_empty() {
            continue;
        }
        let mut traits: Vec<_> = counts.into_iter().filter(|(_, n)| *n >= 2).collect();
        traits.sort_by(|a, b| b.1.cmp(&a.1).then(a.0.cmp(b.0)));
        comps.push(Comp {
            name: guide.title,
            origin: CompOrigin::TftAcademy,
            tier: Tier::from_label(&guide.tier),
            source: format!("https://tftacademy.com/tierlist/comps/{}", guide.comp_slug),
            tempo: tempo_for(&guide.style).map(str::to_owned),
            style: guide.style,
            traits: traits.into_iter().map(|(name, _)| name.clone()).collect(),
            board,
            notes: guide
                .tips
                .into_iter()
                .map(|tip| Text::english(format!("{}: {}", tip.stage, tip.tip)))
                .collect(),
            carry: guide.main_champion.and_then(|id| champion(&id.api_name)),
            early: with_items(&guide.early_comp),
            alt_builds: with_items(&guide.alt_builds),
            augments: augments(&guide.augments),
            good_augments: augments(&guide.overlay_augments),
            pro_augments: BTreeMap::new(),
            carousel: guide
                .carousel
                .iter()
                .filter_map(|id| lookup.items.get(&id.api_name).cloned())
                .collect(),
        });
    }
    if comps.is_empty() {
        return Err(tr("brak kompozycji dla tego setu", "no comps for this set").into());
    }
    // Situational comps have no letter tier and go last.
    comps.sort_by_key(|comp| (comp.tier.is_none(), comp.tier));
    Ok(comps)
}

fn tempo_for(style: &str) -> Option<&'static str> {
    match style {
        "1-Cost Reroll" => Some("reroll1"),
        "2-Cost Reroll" => Some("reroll2"),
        "3-Cost Reroll" => Some("reroll3"),
        "4-Cost Fast 8" | "Fast 9" => Some("fast"),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::store::embedded;

    #[test]
    fn reads_academy_augments_and_resolves_aliases() {
        let raw = br#"{"augments_tierlists":[
            {"set":19,"stage":"All","tier":{"S":["DA_LatentForge","DA_KeepingTempo"],"C":["DA_Nope"]}},
            {"set":19,"stage":"2-1","tier":{"C":["DA_LatentForge"]}},
            {"set":18,"stage":"All","tier":{"C":["DA_LatentForge"]}}]}"#;
        let scores = academy_augments(raw, &Lookup::new(&embedded())).unwrap();
        let expected = [("DA_LatentForge", 5.0), ("DA_Steamroll", 5.0)];
        assert_eq!(
            scores,
            expected.map(|(id, score)| (id.to_owned(), score)).into()
        );
    }

    #[test]
    fn item_fits_compare_with_the_usual_placement() {
        let raw = br#"{"tft_set":"TFTSet19","results":[
            {"count":9,"place":40},
            {"itemName":"DA_Artifact_Dawncore","count":4000,"place":15200},
            {"unit":"DA_Lulu19","count":10000,"place":45000},
            {"unit":"DA_Jax19","count":10000,"place":45000},
            {"unit":"DA_Mel19","count":10000,"place":40000},
            {"unit":"DA_Lulu19","itemName":"DA_Artifact_Dawncore","count":850,"place":3400},
            {"unit":"DA_Jax19","itemName":"DA_Artifact_Dawncore","count":10,"place":10},
            {"unit":"DA_Mel19","itemName":"DA_Artifact_Dawncore","count":850,"place":4250},
            {"unit":"DA_Lulu19","itemName":"DA_Component_BFSword","count":850,"place":3400}]}"#;
        let lookup = Lookup::new(&embedded());
        let fits = metatft_items(raw, &lookup).unwrap();
        // Too few games, a worse result and a component are left out.
        assert_eq!(fits.len(), 1);
        let fit = &fits["Dawncore"][..];
        assert_eq!(fit.len(), 1);
        assert_eq!(fit[0].unit, "Lulu");
        assert!((fit[0].average - 4.0).abs() < 0.01 && (fit[0].gain - 0.425).abs() < 0.01);
    }

    #[test]
    fn the_patch_keeps_its_hotfix_letter() {
        let raw =
            |letter: &str| format!(r#"{{"patch":"19.2","b_patch_version":{letter},"count":1}}"#);
        assert_eq!(metatft_patch(raw("\"b\"").as_bytes()).unwrap(), "19.2b");
        assert_eq!(metatft_patch(raw("null").as_bytes()).unwrap(), "19.2");
    }

    #[test]
    fn reads_pro_guides_with_missing_parts() {
        let raw = br##"{"content":{"comps":[
             {"data":{"$ref":"#/comp/a"},"tier":"S"},{"data":{"$ref":"#/comp/b"},"tier":"X"},{}]},
            "refs":[
             {"content_id":"a","content":{"setKey":"TFTSet19","notes":"- Win early;\n\n- Roll at 6",
              "unit_positions":{"1":{"apiName":"DA_Jax19","items":["x","y"]},"2":{"apiName":"DA_Lulu19"},"3":{}},
              "variations":[
               {"type":"tierlist","tiers":[{"label":"S","content":[{"apiName":"DA_SoloPlate"},{"apiName":"DA_Nope"}]},{"label":"?"}]},
               {"type":"comp","notes":"- Roll at 6","unit_positions":[]}]}},
             {"content_id":"b","content":{"setKey":"TFTSet19"}},
             {"content_id":"c","content":{"setKey":"TFTSet18"}}]}"##;
        let guides = metatft_pro(raw, &Lookup::new(&embedded())).unwrap();
        assert_eq!(guides.len(), 1);
        let guide = &guides[0];
        assert_eq!(guide.notes, ["Win early;", "Roll at 6"]);
        assert_eq!(
            guide.augments,
            [("DA_SoloPlate".to_owned(), Tier::S)].into()
        );
        let board = ["Jax".to_owned(), "Mel".to_owned()].into();
        assert!((guide.likeness("Jax", &board) - 1.0 / 3.0).abs() < 0.01);
        assert_eq!(guide.likeness("Lulu", &board), 0.0);
        assert!(metatft_pro(b"{}", &Lookup::new(&embedded())).is_err());
    }

    #[test]
    fn rejects_metatft_list_for_another_set() {
        let raw = |set| {
            format!(
                r#"{{"tft_set":"{set}","content":{{"content":{{"tierList":[
                {{"label":"D","content":[{{"id":"DA_LatentForge","type":"augment"}}]}}]}}}}}}"#
            )
        };
        let lookup = Lookup::new(&embedded());
        let scores = metatft_augments(raw("TFTSet19").as_bytes(), &lookup).unwrap();
        assert_eq!(scores["DA_LatentForge"], 1.0);
        assert!(metatft_augments(raw("TFTSet20").as_bytes(), &lookup).is_err());
        assert!(metatft_augments(b"<html>", &lookup).is_err());
    }

    #[test]
    fn converts_academy_comps() {
        let raw = br#"{"guides":[
            {"title":"Test","set":19,"tier":"X","isPublic":true,"compSlug":"test","style":"Fast 9",
             "finalComp":[
              {"apiName":"DA_Qiyana19","boardIndex":0,"items":["DA_Deathblade"],"stars":3},
              {"apiName":"DA_Leona19","boardIndex":27,"items":[],"stars":2},
              {"apiName":"TFT19_Demonvision_InfernalIdol","boardIndex":3}],
             "maxCap":[{"apiName":"DA_KSante19","predecessors":["DA_Leona19"]}],
             "mainChampion":{"apiName":"DA_Qiyana19","cost":2},
             "earlyComp":[{"apiName":"DA_Ekko19","items":["DA_HandOfJustice"],"stars":2}],
             "carousel":[{"apiName":"DA_Component_BFSword"}],
             "augments":[{"apiName":"DA_SoloPlate","disabled":false},{"apiName":"DA_Nope"}],
             "overlayAugments":[{"apiName":"DA_TradeSector"}],
             "tips":[{"stage":"Stage 2","tip":"Win"}]},
            {"title":"Draft","set":19,"tier":"S","isPublic":false,"compSlug":"d","finalComp":[]}]}"#;
        let comps = academy_comps(raw, &Lookup::new(&embedded())).unwrap();
        assert_eq!(comps.len(), 1);
        let comp = &comps[0];
        assert_eq!((comp.tier, comp.tempo.as_deref()), (None, Some("fast")));
        assert_eq!(comp.board.len(), 2);
        assert_eq!(comp.board[0].items, ["Deathblade"]);
        assert_eq!((comp.board[1].row, comp.board[1].col), (3, 6));
        assert_eq!(comp.board[1].alternatives, ["K'Sante"]);
        assert_eq!(comp.notes[0].get(), "Stage 2: Win");
        assert_eq!(comp.carry.as_deref(), Some("Qiyana"));
        assert_eq!(comp.early[0].items, ["Hand Of Justice"]);
        assert_eq!(comp.carousel, ["B.F. Sword"]);
        assert_eq!(comp.augments, ["DA_SoloPlate"]);
        assert_eq!(comp.good_augments, ["DA_TradeSector"]);
    }

    #[test]
    fn stats_must_come_from_the_requested_queue() {
        let raw = br#"{"tft_set":"TFTSet19","queue_id":1160,"results":{"data":{"cluster_details":{
            "1":{"units_string":"DA_Qiyana19, DA_Qiyana19, DA_Nope","overall":{"count":10,"avg":4.1}}}}}}"#;
        let lookup = Lookup::new(&embedded());
        let stats = metatft_comps(raw, 1160, &lookup).unwrap();
        assert_eq!(stats[0].units, ["Qiyana"]);
        assert_eq!(stats[0].games, 10);
        assert!(metatft_comps(raw, 1100, &lookup).is_err());
    }
}
