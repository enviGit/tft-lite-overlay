//! Downloads pro tier lists. Runs once in the background when the local copy
//! is old, or when the user asks. Nothing is polled during a game.

use std::{
    collections::{BTreeMap, BTreeSet, HashMap},
    thread,
    time::{SystemTime, UNIX_EPOCH},
};

use serde::{Deserialize, Serialize, de::DeserializeOwned};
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
    model::{BOARD_COLS, BOARD_ROWS, BoardUnit, Comp, CompOrigin, DataSet, Tier, UnitItems},
};

const ACADEMY_AUGMENTS: &str = "https://tftacademy.com/api/tierlist/augments";
const ACADEMY_ITEMS: &str = "https://tftacademy.com/api/tierlist/items";
const ACADEMY_COMPS: &str = "https://tftacademy.com/api/tierlist/comps";
/// The data file of this project, so names can change without a new release.
const GAME_DATA: &str =
    "https://raw.githubusercontent.com/enviGit/tft-lite-overlay/main/data/set19.json";
/// Raised when more is kept, so that older copies are downloaded again.
pub const FORMAT: u32 = 5;
const MAX_AGE_SECS: u64 = 12 * 60 * 60;

/// Augment id to its score, see [`Tier::score`].
pub type Scores = BTreeMap<String, f32>;

/// Local copy, stored as `sources.json` next to the user settings.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Synced {
    pub format: u32,
    pub set: u32,
    /// Unix time of the last attempt that brought anything.
    pub fetched: u64,
    pub academy: Scores,
    /// Name of an emblem to its score.
    pub emblems: Scores,
    pub comps: Vec<Comp>,
    /// Patch at the time of the download, see [`DataSet::patch`].
    pub patch: String,
    /// How things stood when the patch before this one ended.
    pub before: Option<Before>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Before {
    pub patch: String,
    /// Rating per augment.
    pub augments: Scores,
    /// Tier per comp, see [`Tier::score`].
    pub comps: Scores,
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
    pub emblems: Result<Scores, String>,
    pub comps: Result<Vec<Comp>, String>,
    /// Text of the data file, not checked yet.
    pub game_data: Result<String, String>,
}

/// Translates the ids used by the sites into the names used here.
pub struct Lookup {
    set: u32,
    augments: HashMap<String, String>,
    champions: HashMap<String, (String, Vec<String>)>,
    items: HashMap<String, String>,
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
    SyncResult {
        academy: get(ACADEMY_AUGMENTS).and_then(|raw| academy_augments(&raw, lookup)),
        emblems: get(ACADEMY_ITEMS).and_then(|raw| academy_emblems(&raw, lookup)),
        game_data: get(GAME_DATA).and_then(|raw| String::from_utf8(raw).map_err(|e| e.to_string())),
        comps: get(ACADEMY_COMPS).and_then(|raw| academy_comps(&raw, lookup)),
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
    let mut stages: BTreeMap<&str, Vec<f32>> = BTreeMap::new();
    for list in response
        .augments_tierlists
        .iter()
        .filter(|list| list.set == lookup.set)
    {
        for (label, ids) in &list.tier {
            let Some(tier) = Tier::from_label(label) else {
                continue;
            };
            for id in ids.iter().filter_map(|id| lookup.augments.get(id)) {
                if list.stage == "All" {
                    scores.insert(id.clone(), tier.score());
                } else {
                    stages.entry(id).or_default().push(tier.score());
                }
            }
        }
    }
    // The overview gives the letter. An augment that is better or worse at
    // some stages gets a plus or minus, never another letter.
    for (id, score) in &mut scores {
        if let Some(stages) = stages.get(id.as_str()) {
            let mean = stages.iter().sum::<f32>() / stages.len() as f32;
            *score += (mean - *score).clamp(-1.0, 1.0) / 3.0;
        }
    }
    non_empty(scores)
}

/// The site keeps older lists of a set too, so the last one changed counts.
fn academy_emblems(raw: &[u8], lookup: &Lookup) -> Result<Scores, String> {
    #[derive(Deserialize)]
    struct Response {
        items_tierlists: Vec<List>,
    }
    #[derive(Deserialize)]
    struct List {
        set: u32,
        #[serde(rename = "type")]
        kind: String,
        updated: String,
        tier: BTreeMap<String, Vec<String>>,
    }
    let response: Response = decode(raw)?;
    let lists = response.items_tierlists.into_iter();
    let latest = lists
        .filter(|list| list.set == lookup.set && list.kind == "emblems")
        .max_by(|a, b| a.updated.cmp(&b.updated));
    let mut scores = Scores::new();
    for (label, ids) in latest.iter().flat_map(|list| &list.tier) {
        if let Some(tier) = Tier::from_label(label) {
            let names = ids.iter().filter_map(|id| lookup.items.get(id));
            scores.extend(names.map(|name| (name.clone(), tier.score())));
        }
    }
    non_empty(scores)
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
        main_item: Option<Id>,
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
        #[serde(default)]
        augment_types: Vec<String>,
        #[serde(default)]
        augments_tip: String,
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
        // Advice for the start is shown with the early board, not with the rest.
        let advice = guide.tips.iter().filter(|tip| !tip.tip.trim().is_empty());
        let (opening, later): (Vec<&Tip>, Vec<&Tip>) =
            advice.partition(|tip| matches!(tip.stage.as_str(), "Stage 1" | "Stage 2"));
        let text = |tip: &Tip| format!("{}: {}", tip.stage, tip.tip.trim());
        let opening: Vec<String> = opening.into_iter().map(text).collect();
        let general = guide.augments_tip.trim();
        let general = (!general.is_empty()).then(|| format!("General: {general}"));
        let notes = general.into_iter().chain(later.into_iter().map(text));
        let notes = notes.map(Text::english).collect();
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
            notes,
            opening: (!opening.is_empty()).then(|| Text::english(opening.join("\n"))),
            augment_kinds: guide.augment_types,
            carry: guide.main_champion.and_then(|id| champion(&id.api_name)),
            main_item: guide
                .main_item
                .and_then(|id| lookup.items.get(&id.api_name).cloned()),
            early: with_items(&guide.early_comp),
            alt_builds: with_items(&guide.alt_builds),
            augments: augments(&guide.augments),
            good_augments: augments(&guide.overlay_augments),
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
        let expected = [("DA_LatentForge", 5.0 - 1.0 / 3.0), ("DA_Steamroll", 5.0)];
        assert_eq!(
            scores,
            expected.map(|(id, score)| (id.to_owned(), score)).into()
        );
    }

    #[test]
    fn reads_the_latest_emblem_list() {
        let raw = br#"{"items_tierlists":[
            {"set":19,"type":"emblems","updated":"2026-11-21","tier":{"S":["DA_KDA19_Emblem"]}},
            {"set":19,"type":"emblems","updated":"2026-12-30","tier":{"B":["DA_KDA19_Emblem","DA_Nope"]}},
            {"set":19,"type":"ornns","updated":"2026-12-31","tier":{"S":["DA_Artifact_Dawncore"]}},
            {"set":18,"type":"emblems","updated":"2026-12-31","tier":{"C":["DA_KDA19_Emblem"]}}]}"#;
        let scores = academy_emblems(raw, &Lookup::new(&embedded())).unwrap();
        assert_eq!(scores, [("K/DA Emblem".to_owned(), Tier::B.score())].into());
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
             "mainItem":{"apiName":"DA_KDA19_Emblem"},"augmentTypes":["ECON","ITEMS"],"augmentsTip":"Slam items.",
             "tips":[{"stage":"Stage 2","tip":"Win"},{"stage":"Stage 3","tip":"Roll"},{"stage":"Stage 4","tip":""}]},
            {"title":"Draft","set":19,"tier":"S","isPublic":false,"compSlug":"d","finalComp":[]}]}"#;
        let comps = academy_comps(raw, &Lookup::new(&embedded())).unwrap();
        assert_eq!(comps.len(), 1);
        let comp = &comps[0];
        assert_eq!((comp.tier, comp.tempo.as_deref()), (None, Some("fast")));
        assert_eq!(comp.board.len(), 2);
        assert_eq!(comp.board[0].items, ["Deathblade"]);
        assert_eq!((comp.board[1].row, comp.board[1].col), (3, 6));
        assert_eq!(comp.board[1].alternatives, ["K'Sante"]);
        assert_eq!(comp.opening.as_ref().unwrap().get(), "Stage 2: Win");
        let notes: Vec<&str> = comp.notes.iter().map(Text::get).collect();
        assert_eq!(notes, ["General: Slam items.", "Stage 3: Roll"]);
        assert_eq!(comp.augment_kinds, ["ECON", "ITEMS"]);
        assert_eq!(comp.main_item.as_deref(), Some("K/DA Emblem"));
        assert_eq!(comp.carry.as_deref(), Some("Qiyana"));
        assert_eq!(comp.early[0].items, ["Hand Of Justice"]);
        assert_eq!(comp.carousel, ["B.F. Sword"]);
        assert_eq!(comp.augments, ["DA_SoloPlate"]);
        assert_eq!(comp.good_augments, ["DA_TradeSector"]);
    }
}
