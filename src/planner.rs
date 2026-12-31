//! Codes that the game's own Team Planner can paste, and the clipboard they
//! travel through.

use std::{ptr, thread, time::Duration};

use windows::Win32::{
    Foundation::{GlobalFree, HANDLE},
    System::{
        DataExchange::{CloseClipboard, EmptyClipboard, OpenClipboard, SetClipboardData},
        Memory::{GMEM_MOVEABLE, GlobalAlloc, GlobalLock, GlobalUnlock},
    },
};

use crate::{
    capture::overlay,
    lang::tr,
    model::{Champion, Comp, DataSet},
};

/// As many champions as a code has room for.
const SLOTS: usize = 10;

/// The comp as a code. It holds only champions: no places, stars or items.
/// None when a champion's number is not known, as the code would leave it out.
pub fn code(data: &DataSet, comp: &Comp) -> Option<String> {
    let mut numbers = Vec::new();
    for unit in &comp.board {
        let named = data.champions.iter().filter(|c| c.name == unit.name);
        // Something that is on the board but is no champion has no number.
        let Some(champion) = named.max_by_key(|c| shared_traits(data, comp, c)) else {
            continue;
        };
        let number = champion.planner?;
        if !numbers.contains(&number) {
            numbers.push(number);
        }
    }
    if numbers.is_empty() {
        return None;
    }
    numbers.resize(SLOTS, 0);
    let digits: String = numbers.iter().map(|n| format!("{n:03x}")).collect();
    Some(format!("02{digits}TFTSet{}", data.set))
}

/// Two champions can share a name (Akali); the one that shares traits with the
/// rest of the board is meant.
fn shared_traits(data: &DataSet, comp: &Comp, champion: &Champion) -> usize {
    comp.board
        .iter()
        .filter(|unit| unit.name != champion.name)
        .filter_map(|unit| data.champions.iter().find(|c| c.name == unit.name))
        .flat_map(|other| &other.traits)
        .filter(|name| champion.traits.contains(name))
        .count()
}

const CF_UNICODETEXT: u32 = 13;

/// Puts text into the clipboard.
pub fn copy(text: &str) -> Result<(), String> {
    let failed = || tr("schowek jest zajęty", "the clipboard is in use").to_owned();
    // Another program may be using it for a moment.
    for _ in 0..5 {
        if try_copy(text).is_ok() {
            return Ok(());
        }
        thread::sleep(Duration::from_millis(10));
    }
    Err(failed())
}

fn try_copy(text: &str) -> windows::core::Result<()> {
    let wide: Vec<u16> = text.encode_utf16().chain([0]).collect();
    // SAFETY: the block is as large as `wide` and is filled before Windows takes
    // it over. If Windows does not, it is freed here. An opened clipboard is
    // closed on all paths.
    unsafe {
        OpenClipboard(overlay())?;
        let result = (|| {
            EmptyClipboard()?;
            let block = GlobalAlloc(GMEM_MOVEABLE, size_of_val(wide.as_slice()))?;
            let target = GlobalLock(block).cast::<u16>();
            if !target.is_null() {
                ptr::copy_nonoverlapping(wide.as_ptr(), target, wide.len());
                let _ = GlobalUnlock(block);
            }
            SetClipboardData(CF_UNICODETEXT, Some(HANDLE(block.0)))
                .map(drop)
                .inspect_err(|_| {
                    let _ = GlobalFree(Some(block));
                })
        })();
        let _ = CloseClipboard();
        result
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::store::Store;

    #[test]
    fn a_comp_becomes_the_code_the_game_reads() {
        let store = Store::for_tests();
        let comp = |name: &str| store.comps.iter().find(|comp| comp.name == name).unwrap();
        // Qiyana, Gragas, K'Sante, Ekko, Evelynn, Kennen, Graves, Aurora.
        assert_eq!(
            code(&store.data, comp("Qiyana Evelynn Reroll")).unwrap(),
            "024214034113fc3fe40f4493f3000000TFTSet19"
        );
        for comp in &store.comps {
            let code = code(&store.data, comp).unwrap();
            assert_eq!(code.len(), 40, "{}", comp.name);
        }
    }

    #[test]
    fn a_shared_name_follows_the_traits_of_the_board() {
        let store = Store::for_tests();
        let number = |id: &str| {
            let found = store.data.champions.iter().find(|c| c.id == id).unwrap();
            found.planner.unwrap()
        };
        let with = |trait_name: &str| {
            let mut comp = store.comps[0].clone();
            comp.board.truncate(1);
            comp.board[0].name = "Akali".into();
            let friends =
                store.data.champions.iter().filter(|c| {
                    c.name != "Akali" && c.traits.iter().any(|name| name == trait_name)
                });
            for friend in friends.take(3) {
                let mut unit = comp.board[0].clone();
                unit.name.clone_from(&friend.name);
                comp.board.push(unit);
            }
            let code = code(&store.data, &comp).unwrap();
            u16::from_str_radix(&code[2..5], 16).unwrap()
        };
        assert_eq!(with("K/DA"), number("DA_AkaliKDA19"));
        assert_eq!(with("True Damage"), number("DA_Akali_TrueDamage19"));
    }

    #[test]
    fn an_unknown_number_gives_no_code() {
        let mut store = Store::for_tests();
        for champion in &mut store.data.champions {
            champion.planner = None;
        }
        assert_eq!(code(&store.data, &store.comps[0]), None);
    }
}
