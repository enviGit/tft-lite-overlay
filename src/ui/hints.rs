//! Says what the last scan found out about payouts and unlocks.

use super::{View, extras_tab::hand_name};
use crate::{hints::Hint, lang::tr};

/// The champion it is about, what to do, and a detail.
pub fn words<'a>(view: &View, hint: &'a Hint) -> (&'a str, String, String) {
    let store = view.store;
    match hint {
        Hint::Hand(hand) => (
            "Twisted Fate",
            format!(
                "{}: {}",
                tr("Układ w sklepie", "Hand in the shop"),
                hand_name(hand)
            ),
            tr(
                "Nie ruszaj sklepu do walki.",
                "Leave the shop as it is until combat.",
            )
            .into(),
        ),
        Hint::Unlock {
            champion,
            traits,
            level,
            ..
        } => {
            let traits: Vec<&str> = traits.iter().map(|name| store.local(name)).collect();
            let traits = traits.join(tr(" lub ", " or "));
            let level = level.map_or(String::new(), |level| {
                format!(", {} {level}+", tr("poziom", "level"))
            });
            (
                champion,
                format!("{} {}", tr("Odblokuj:", "Unlock"), store.local(champion)),
                format!(
                    "{}: {traits}{level}",
                    tr("Brakuje jednej postaci", "One more champion")
                ),
            )
        }
        Hint::Gold {
            champion,
            needed,
            have,
        } => (
            champion,
            format!("{} {}", tr("Odblokuj:", "Unlock"), store.local(champion)),
            format!(
                "{needed} g {} ({} {have})",
                tr("na koniec walki", "at the end of combat"),
                tr("masz", "you have")
            ),
        ),
    }
}

pub fn buy(hint: &Hint) -> &[String] {
    match hint {
        Hint::Unlock { buy, .. } => buy,
        _ => &[],
    }
}
