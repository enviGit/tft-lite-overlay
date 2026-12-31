//! Prepares what is drawn on the game itself.

use super::{
    View,
    theme::{cost_color, tier_color},
};
use crate::{
    lang::tr,
    marks::{Drawing, Grade, Placed},
};
use eframe::egui::Color32;

fn rgb(color: Color32) -> [u8; 3] {
    [color.r(), color.g(), color.b()]
}

/// The final board of a comp, or a note when there is no comp yet.
pub fn board(view: &View, comp: Option<usize>) -> Drawing {
    let store = view.store;
    let keys = &store.settings.keys;
    let Some((index, comp)) = comp.and_then(|index| Some((index, store.comps.get(index)?))) else {
        let text = tr("Najpierw wybierz kompozycję", "Choose a comp first");
        return Drawing::Board {
            caption: format!("{text} ({})", keys.state.label()),
            units: Vec::new(),
            icons: None,
        };
    };
    let id = |name: &String| store.id_of(name).map(str::to_owned);
    let units = comp.board.iter().map(|unit| Placed {
        row: unit.row,
        col: unit.col,
        color: rgb(cost_color(store.champion_cost(&unit.name).unwrap_or(1))),
        name: unit.name.clone(),
        id: id(&unit.name),
        items: unit.items.iter().filter_map(id).collect(),
        stars: unit.stars.unwrap_or_default(),
    });
    Drawing::Board {
        caption: format!(
            "{}   ({} {})",
            store.comp_name(index),
            keys.board.label(),
            tr("chowa", "hides"),
        ),
        units: units.collect(),
        icons: store.cache_dir().map(std::path::Path::to_path_buf),
    }
}

/// The grades of the three cards on offer.
pub fn grades(view: &View, cards: [Option<usize>; 3], comp: Option<usize>) -> Drawing {
    let store = view.store;
    let best = store.best_augment(cards, comp);
    let mut slot = 0;
    Drawing::Grades(cards.map(|card| {
        let best = best == Some(slot);
        slot += 1;
        let card = card?;
        // Without a grade there is nothing to say.
        let rating = store.rating(card)?;
        let fit = comp.map_or(0.0, |comp| store.augment_fit(comp, card));
        let note = if best {
            Some(tr("najlepszy wybór", "best pick"))
        } else if fit > 0.0 {
            Some(tr("pasuje do planu", "fits the plan"))
        } else {
            None
        };
        Some(Grade {
            text: rating.grade().into(),
            color: rgb(tier_color(rating.tier)),
            note: note.map(str::to_owned),
            best,
        })
    }))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{art::Gallery, store::Store};

    #[test]
    fn every_comp_fits_on_the_board_of_the_game() {
        let store = Store::for_tests();
        let (art, icons) = (Gallery::default(), None);
        let view = View {
            store: &store,
            icons,
            art: &art,
        };
        for (index, comp) in store.comps.iter().enumerate() {
            let Drawing::Board { units, caption, .. } = board(&view, Some(index)) else {
                panic!("not a board");
            };
            assert_eq!(units.len(), comp.board.len());
            assert!(units.iter().all(|unit| unit.id.is_some()), "{caption}");
            assert!(caption.contains("F11"));
        }
        let Drawing::Board { units, caption, .. } = board(&view, None) else {
            panic!("not a board");
        };
        assert!(units.is_empty() && caption.contains("F10"));
    }

    #[test]
    fn cards_without_a_grade_stay_clean() {
        let mut store = Store::for_tests();
        let id = |index: usize| store.data.augments[index].id.clone();
        let scores = [(id(0), 5.0), (id(1), 3.0)];
        store.synced.academy = scores.into();
        let art = Gallery::default();
        let view = View {
            store: &store,
            icons: None,
            art: &art,
        };
        let Drawing::Grades(found) = grades(&view, [Some(0), Some(1), Some(2)], None) else {
            panic!("not grades");
        };
        let [Some(first), Some(second), None] = found else {
            panic!("{found:?}");
        };
        assert_eq!((first.text.as_str(), first.best), ("S", true));
        assert_eq!((second.text.as_str(), second.note), ("B", None));
    }
}
