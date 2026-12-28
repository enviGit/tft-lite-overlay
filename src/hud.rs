//! Small texts of the game's interface that plain OCR often misses: the round
//! and the rows of the trait panel. Places are fractions of the screen, taken
//! from recorded games.

use crate::{
    capture::Image,
    model::{Roi, Round},
    ocr::{Line, Ocr, find_placed},
    store::NameIndex,
};

pub const ROUND: Roi = Roi::new(0.388, 0.0, 0.04, 0.036);
/// Longest side of the picture on a 1080p screen; more pixels bring nothing.
pub const ROUND_SIDE: u32 = 77;
/// Tightly around the digits, as a part of `ROUND`.
const ROUND_DIGITS: Roi = Roi::new(0.1, 0.11, 0.8, 0.83);

/// Names of the traits, without their icons.
pub const TRAIT_ROWS: Roi = Roi::new(0.057, 0.2415, 0.073, 0.4518);
pub const ROWS_SIDE: u32 = 488;
const ROWS: usize = 9;
/// The upper part of a row; below are the steps of the trait.
const NAME_HEIGHT: f32 = 0.62;
/// Empty space around the text, in pixels. OCR misses text at the very edge.
const PADDING: u32 = 30;

/// Sizes are tried until one gives a round.
pub fn read_round(ocr: &Ocr, image: &Image) -> Result<Option<Round>, String> {
    for scale in [3, 5, 2] {
        let lines = ocr.read(&image.clear_text(ROUND_DIGITS, scale, PADDING))?;
        if let Some(round) = lines.iter().find_map(|line| Round::find(&text(line))) {
            return Ok(Some(round));
        }
    }
    // The tight cut assumes the usual interface size.
    let lines = ocr.read(&image.clear_text(Roi::new(0.0, 0.0, 1.0, 1.0), 3, PADDING))?;
    Ok(lines.iter().find_map(|line| Round::find(&text(line))))
}

fn text(line: &Line) -> String {
    let words: Vec<&str> = line.iter().map(|word| word.text.as_str()).collect();
    words.join(" ")
}

pub struct TraitRows {
    /// Trait and the left edge of its name as a fraction of the screen width.
    pub names: Vec<(usize, f32)>,
    /// Rows with something in them that could not be read.
    pub unread: usize,
}

/// Reads the trait panel one row at a time.
pub fn read_traits(ocr: &Ocr, image: &Image, index: &NameIndex) -> Result<TraitRows, String> {
    let mut rows: Vec<Option<(usize, f32)>> = Vec::new();
    for row in 0..ROWS {
        let height = 1.0 / ROWS as f32;
        let area = Roi::new(0.0, row as f32 * height, 1.0, height * NAME_HEIGHT);
        let mut found = None;
        for scale in [2, 3, 4] {
            let lines = ocr.read(&image.clear_text(area, scale, PADDING))?;
            found = find_placed(&lines, index).first().copied();
            if found.is_some() {
                // Back from the padded picture to the screen.
                let wide = (image.width * scale) as f32;
                let padding = PADDING as f32;
                found = found.map(|(name, left)| {
                    let left = (left * (wide + 2.0 * padding) - padding) / wide;
                    (name, TRAIT_ROWS.x + left * TRAIT_ROWS.w)
                });
                break;
            }
            // Nothing at all at the first size: most likely past the last row.
            if lines.is_empty() && scale > 2 {
                break;
            }
        }
        rows.push(found);
        // One unreadable name may be in the way, two are the end of the list.
        if matches!(rows[..], [.., None, None]) {
            break;
        }
    }
    Ok(settle(&rows))
}

/// The panel has no gaps, so an unread row above a read one is a trait too.
fn settle(rows: &[Option<(usize, f32)>]) -> TraitRows {
    let last = rows
        .iter()
        .rposition(Option::is_some)
        .map_or(0, |at| at + 1);
    let names: Vec<(usize, f32)> = rows.iter().flatten().copied().collect();
    TraitRows {
        unread: last - names.len(),
        names,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn gaps_in_the_panel_are_unread_traits() {
        let rows = [Some((3, 0.07)), None, Some((5, 0.06)), None, None];
        let read = settle(&rows);
        assert_eq!(read.names.len(), 2);
        assert_eq!(read.unread, 1);
        assert_eq!(settle(&[None, None]).unread, 0);
    }
}
