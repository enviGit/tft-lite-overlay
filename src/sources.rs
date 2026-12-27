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
    Storage::Streams::DataReader,
    Web::Http::HttpClient,
    Win32::System::WinRT::{RO_INIT_MULTITHREADED, RoInitialize},
    core::HSTRING,
};

use crate::model::{BOARD_COLS, BOARD_ROWS, BoardUnit, Comp, CompOrigin, DataSet, Tier};

const ACADEMY_AUGMENTS: &str = "https://tftacademy.com/api/tierlist/augments";
const ACADEMY_COMPS: &str = "https://tftacademy.com/api/tierlist/comps";
const METATFT_AUGMENTS: &str = "https://api-hc.metatft.com/tft-stat-api/augments_tiers";
const MAX_AGE_SECS: u64 = 12 * 60 * 60;

/// Augment id to its score, see [`Tier::score`].
pub type Scores = BTreeMap<String, f32>;

/// Local copy, stored as `sources.json` next to the user settings.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Synced {
    pub set: u32,
    /// Unix time of the last attempt that brought anything.
    pub fetched: u64,
    pub academy: Scores,
    pub metatft: Scores,
    pub comps: Vec<Comp>,
}

impl Synced {
    pub fn is_stale(&self, set: u32) -> bool {
        self.set != set || now().saturating_sub(self.fetched) > MAX_AGE_SECS
    }
}

pub fn now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_secs())
}

pub struct SyncResult {
    pub academy: Result<Scores, String>,
    pub metatft: Result<Scores, String>,
    pub comps: Result<Vec<Comp>, String>,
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

pub fn spawn(lookup: Lookup, done: impl FnOnce(SyncResult) + Send + 'static) -> Result<(), String> {
    thread::Builder::new()
        .name("sync".into())
        .spawn(move || {
            // SAFETY: affects only this thread, which owns no COM objects yet.
            unsafe {
                let _ = RoInitialize(RO_INIT_MULTITHREADED);
            }
            done(SyncResult {
                academy: get(ACADEMY_AUGMENTS).and_then(|raw| academy_augments(&raw, &lookup)),
                metatft: get(METATFT_AUGMENTS).and_then(|raw| metatft_augments(&raw, &lookup)),
                comps: get(ACADEMY_COMPS).and_then(|raw| academy_comps(&raw, &lookup)),
            });
        })
        .map(|_| ())
        .map_err(|e| e.to_string())
}

/// Uses the HTTP client built into Windows, so no TLS library is shipped.
fn get(url: &str) -> Result<Vec<u8>, String> {
    let download = || -> windows::core::Result<Vec<u8>> {
        let client = HttpClient::new()?;
        client.DefaultRequestHeaders()?.TryAppendWithoutValidation(
            &HSTRING::from("User-Agent"),
            &HSTRING::from("tft-lite-overlay"),
        )?;
        let uri = Uri::CreateUri(&HSTRING::from(url))?;
        let buffer = client.GetBufferAsync(&uri)?.join()?;
        let mut bytes = vec![0; buffer.Length()? as usize];
        DataReader::FromBuffer(&buffer)?.ReadBytes(&mut bytes)?;
        Ok(bytes)
    };
    download().map_err(|e| e.message().trim().to_owned())
}

fn decode<T: DeserializeOwned>(raw: &[u8]) -> Result<T, String> {
    serde_json::from_slice(raw).map_err(|e| format!("zmienił się format danych: {e}"))
}

fn non_empty(scores: Scores) -> Result<Scores, String> {
    if scores.is_empty() {
        Err("brak ocen dla tego setu".into())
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
        return Err(format!("lista dotyczy {}", response.tft_set));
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
                items: unit
                    .items
                    .iter()
                    .filter_map(|id| lookup.items.get(id).cloned())
                    .collect(),
                alternatives: guide
                    .max_cap
                    .iter()
                    .filter(|late| late.predecessors.contains(&unit.api_name))
                    .filter_map(|late| Some(lookup.champions.get(&late.api_name)?.0.clone()))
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
                .map(|tip| format!("{}: {}", tip.stage, tip.tip))
                .collect(),
        });
    }
    if comps.is_empty() {
        return Err("brak kompozycji dla tego setu".into());
    }
    // Situational comps have no letter tier and go last.
    comps.sort_by_key(|comp| (comp.tier.is_none(), comp.tier));
    Ok(comps)
}

fn tempo_for(style: &str) -> Option<&'static str> {
    match style {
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
        assert_eq!(comp.notes, ["Stage 2: Win"]);
    }
}
