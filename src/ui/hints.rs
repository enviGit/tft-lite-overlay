//! Shows what the last scan says about payouts and unlocks.

use eframe::egui::{
    self, Align2, FontId, Label, Rect, RichText, Sense, Stroke, StrokeKind, pos2, vec2,
};

use super::{GOLD, View, extras_tab::hand_name, theme};
use crate::{hints::Hint, lang::tr};

const ICON: f32 = 26.0;

/// The champion it is about, what to do, and a detail.
fn words<'a>(view: &View, hint: &'a Hint) -> (&'a str, String, String) {
    let store = view.store;
    match hint {
        Hint::Hand(hand) => (
            "Twisted Fate",
            format!("{}: {}", tr("Układ w sklepie", "Hand in the shop"), hand_name(hand)),
            tr(
                "Zostaw sklep bez zmian do walki. Nagrody są w Smaczkach.",
                "Leave the shop as it is until combat. Rewards are in Extras.",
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

fn buy(hint: &Hint) -> &[String] {
    match hint {
        Hint::Unlock { buy, .. } => buy,
        _ => &[],
    }
}

/// Champions to buy get the same golden frame as everywhere else.
fn paint_buy(painter: &egui::Painter, view: &View, name: &str, rect: Rect) {
    view.paint(painter, name, rect);
    painter.rect_stroke(rect, 4.0, Stroke::new(2.0, GOLD), StrokeKind::Inside);
}

pub fn card(ui: &mut egui::Ui, view: &View, hints: &[Hint]) {
    if hints.is_empty() {
        return;
    }
    theme::list(ui, tr("Teraz w grze", "Right now"), |ui| {
        for (index, hint) in hints.iter().enumerate() {
            let (champion, title, detail) = words(view, hint);
            let size = vec2(ui.available_width(), 42.0);
            let (rect, _) = ui.allocate_exact_size(size, Sense::hover());
            let painter = ui.painter();
            if index > 0 {
                let line = [
                    pos2(rect.left() + 48.0, rect.top()),
                    pos2(rect.right(), rect.top()),
                ];
                painter.line_segment(line, Stroke::new(1.0, theme::LINE));
            }
            let middle = rect.center().y;
            let icon = pos2(rect.left() + 26.0, middle);
            view.paint(
                painter,
                champion,
                Rect::from_center_size(icon, vec2(ICON, ICON)),
            );
            let mut right = rect.right() - 12.0;
            for name in buy(hint).iter().take(3) {
                let center = pos2(right - ICON / 2.0, middle);
                paint_buy(
                    painter,
                    view,
                    name,
                    Rect::from_center_size(center, vec2(ICON, ICON)),
                );
                right -= ICON + 4.0;
            }
            let left = rect.left() + 48.0;
            let text = painter.with_clip_rect(rect.with_max_x(right - 4.0));
            text.text(
                pos2(left, middle - 8.0),
                Align2::LEFT_CENTER,
                title,
                theme::bold(13.0),
                theme::TEXT,
            );
            text.text(
                pos2(left, middle + 9.0),
                Align2::LEFT_CENTER,
                detail,
                FontId::proportional(11.5),
                theme::MUTED,
            );
        }
    });
}

/// The most important hint in one line, for the bar.
pub fn line(ui: &mut egui::Ui, view: &View, hints: &[Hint]) {
    let Some(hint) = hints.first() else {
        return;
    };
    let (champion, title, detail) = words(view, hint);
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 5.0;
        let size = vec2(18.0, 18.0);
        let (rect, _) = ui.allocate_exact_size(size, Sense::hover());
        view.paint(ui.painter(), champion, rect);
        for name in buy(hint).iter().take(2) {
            let (rect, _) = ui.allocate_exact_size(size, Sense::hover());
            paint_buy(ui.painter(), view, name, rect);
        }
        let text = match hint {
            Hint::Hand(_) => title,
            _ => format!("{title} - {detail}"),
        };
        ui.add(Label::new(RichText::new(text).small().color(GOLD)).truncate());
    });
}
