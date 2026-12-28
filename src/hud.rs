//! Small texts of the game's interface that plain OCR often misses: the round
//! and the rows of the trait panel. Places are fractions of the screen, taken
//! from recorded games.

use crate::{
    capture::Image,
    model::{Roi, Round},
    ocr::{Line, Ocr, find_placed},
    odds::{LEVELS, Purse},
    store::NameIndex,
};

pub const ROUND: Roi = Roi::new(0.388, 0.0, 0.04, 0.036);
/// Longest side of the picture on a 1080p screen; more pixels bring nothing.
pub const ROUND_SIDE: u32 = 77;
/// Tightly around the digits, as a part of `ROUND`.
const ROUND_DIGITS: Roi = Roi::new(0.1, 0.11, 0.8, 0.83);

/// "Lvl. 7" with the XP next to it, and the gold in the middle.
pub const LEVEL: Roi = Roi::new(0.14, 0.812, 0.10, 0.036);
pub const GOLD: Roi = Roi::new(0.478, 0.812, 0.05, 0.036);
pub const LEVEL_SIDE: u32 = 192;
pub const GOLD_SIDE: u32 = 96;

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

/// `xp` is the XP each level needs, to check what was read.
pub fn read_purse(ocr: &Ocr, level: &Image, gold: &Image, xp: &[u32]) -> Result<Purse, String> {
    let all = Roi::new(0.0, 0.0, 1.0, 1.0);
    let mut purse = Purse::default();
    for scale in [3, 2, 4] {
        let lines = ocr.read(&level.clear_text(all, scale, PADDING))?;
        let words: Vec<&str> = lines.iter().flatten().map(|word| &*word.text).collect();
        let (found, points) = level_and_xp(&words, xp);
        purse.level = purse.level.or(found);
        purse.xp = purse.xp.or(points);
        if purse.level.is_some() && purse.xp.is_some() {
            break;
        }
    }
    for scale in [3, 4] {
        let Some(number) = repeat_number(&gold.clear_text(all, scale, 0)) else {
            continue;
        };
        let lines = ocr.read(&number)?;
        let words = lines.iter().flatten().map(|word| &*word.text);
        purse.gold = one_of_three(&words.collect::<String>());
        if purse.gold.is_some() {
            break;
        }
    }
    Ok(purse)
}

/// OCR does not see a single digit, but it does see three of them. The coin in
/// front and the border around are left out. `image` is dark on white.
fn repeat_number(image: &Image) -> Option<Image> {
    const TIMES: usize = 3;
    let (width, height) = (image.width as usize, image.height as usize);
    let dark = |at: usize| image.pixels[at * 4] < 145;
    let mut seen = vec![false; width * height];
    // Connected shapes: left and right end, and their pixels.
    let mut shapes: Vec<(usize, usize, Vec<usize>)> = Vec::new();
    for start in 0..width * height {
        if seen[start] || !dark(start) {
            continue;
        }
        seen[start] = true;
        let mut shape = vec![start];
        let mut next = 0;
        while let Some(at) = shape.get(next).copied() {
            next += 1;
            let (x, y) = (at % width, at / width);
            let around = [
                (x > 0).then(|| at - 1),
                (x + 1 < width).then(|| at + 1),
                (y > 0).then(|| at - width),
                (y + 1 < height).then(|| at + width),
            ];
            for other in around.into_iter().flatten() {
                if !seen[other] && dark(other) {
                    seen[other] = true;
                    shape.push(other);
                }
            }
        }
        let span = |of: fn(usize, usize) -> usize| {
            let all = shape.iter().map(|at| of(*at, width));
            (all.clone().min().unwrap_or(0), all.max().unwrap_or(0))
        };
        let ((left, right), (top, bottom)) = (span(|at, w| at % w), span(|at, w| at / w));
        let inside = left > 0 && top > 0 && right + 1 < width && bottom + 1 < height;
        if inside && (bottom - top) * 10 >= height * 3 {
            shapes.push((left, right, shape));
        }
    }
    // Digits stand close together, the coin a little further to the left.
    shapes.sort();
    let mut digits: Vec<(usize, usize, Vec<usize>)> = Vec::new();
    for shape in shapes {
        if digits
            .last()
            .is_some_and(|last| shape.0 > last.1 + height / 10)
        {
            digits.clear();
        }
        digits.push(shape);
    }
    let left = digits.first()?.0;
    let right = digits.iter().map(|digit| digit.1).max()?;

    let padding = PADDING as usize;
    let step = right - left + 1 + 10;
    let (full_w, full_h) = (TIMES * step + 2 * padding, height + 2 * padding);
    let mut pixels = vec![255; full_w * full_h * 4];
    for at in digits.iter().flat_map(|digit| &digit.2) {
        for time in 0..TIMES {
            let x = at % width - left + time * step + padding;
            let to = ((at / width + padding) * full_w + x) * 4;
            pixels[to..to + 3].copy_from_slice(&image.pixels[at * 4..at * 4 + 3]);
        }
    }
    Some(Image {
        width: full_w as u32,
        height: full_h as u32,
        pixels,
    })
}

/// "646464" is 64. Anything that does not repeat was misread.
fn one_of_three(text: &str) -> Option<u32> {
    let digits: String = text.chars().filter(char::is_ascii_digit).collect();
    let (first, rest) = digits.split_at(digits.len() / 3);
    let same = !first.is_empty() && rest == first.repeat(2);
    same.then(|| first.parse().ok())?
        .filter(|gold| *gold <= 300)
}

/// From words such as "Lvl.", "7", "6/60".
fn level_and_xp(words: &[&str], needed: &[u32]) -> (Option<u8>, Option<u32>) {
    let level = words
        .iter()
        .filter_map(|word| word.trim_end_matches('.').parse::<u8>().ok())
        .find(|level| LEVELS.contains(level));
    let xp = words.iter().find_map(|word| {
        let (have, need) = word.split_once('/')?;
        let (have, need): (u32, u32) = (have.parse().ok()?, need.parse().ok()?);
        let expected = *needed.get(usize::from(level?) - 1)?;
        (need == expected && have < need).then_some(have)
    });
    (level, xp)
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

/// Reads the names in all rows at once, then the rows that gave none again on
/// their own. A call of the OCR engine costs far more than the size of a picture.
pub fn read_traits(ocr: &Ocr, image: &Image, index: &NameIndex) -> Result<TraitRows, String> {
    const SCALE: u32 = 3;
    const GAP: u32 = 12;
    let clear = |row: usize, scale: u32, padding: u32| {
        let height = 1.0 / ROWS as f32;
        let area = Roi::new(0.0, row as f32 * height, 1.0, height * NAME_HEIGHT);
        image.clear_text(area, scale, padding)
    };
    // From the padded picture back to the screen.
    let place = |(name, left): (usize, f32), scale: u32, padding: u32| {
        let (wide, padding) = ((image.width * scale) as f32, padding as f32);
        let left = (left * (wide + 2.0 * padding) - padding) / wide;
        (name, TRAIT_ROWS.x + left * TRAIT_ROWS.w)
    };

    let pictures: Vec<Image> = (0..ROWS).map(|row| clear(row, SCALE, GAP)).collect();
    let lines = ocr.read(&Image::stack(&pictures))?;
    let mut rows: Vec<Option<(usize, f32)>> = (0..ROWS)
        .map(|row| {
            let here: Vec<Line> = lines
                .iter()
                .filter(|line| {
                    let y = line.first().map_or(0.0, |word| word.y);
                    ((y * ROWS as f32) as usize).min(ROWS - 1) == row
                })
                .cloned()
                .collect();
            let found = find_placed(&here, index).first().copied()?;
            Some(place(found, SCALE, GAP))
        })
        .collect();

    // One row past the last known one may hold a name too.
    let last = rows.iter().rposition(Option::is_some);
    let Some(last) = last else {
        return Ok(settle(&rows));
    };
    for (row, name) in rows.iter_mut().enumerate().take(last + 2) {
        for scale in [2, 4] {
            if name.is_none() {
                let lines = ocr.read(&clear(row, scale, PADDING))?;
                let found = find_placed(&lines, index).first().copied();
                *name = found.map(|found| place(found, scale, PADDING));
            }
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
    fn level_and_xp_are_checked_against_each_other() {
        let xp = [2, 2, 6, 10, 20, 36, 60, 68, 68];
        let read = |words: &[&str]| level_and_xp(words, &xp);
        assert_eq!(read(&["Lvl.", "7", "6/60"]), (Some(7), Some(6)));
        assert_eq!(read(&["LVI.", "6", "0/36"]), (Some(6), Some(0)));
        // The slash was read as a digit, or the numbers do not belong together.
        assert_eq!(read(&["Lvl.", "8", "6168"]), (Some(8), None));
        assert_eq!(read(&["Lvl.", "8", "6/60"]), (Some(8), None));
        // No XP leads past level 10, so there is nothing to check it with.
        assert_eq!(read(&["Lvl.", "11", "6/60"]), (Some(11), None));
        assert_eq!(read(&["Lvl.", "12"]), (None, None));
        assert_eq!(read(&["6/60"]), (None, None));
        assert_eq!(read(&[]), (None, None));
    }

    #[test]
    fn a_number_is_cut_out_and_repeated() {
        // A border line, a coin, and two narrow digits.
        let (width, height) = (60_usize, 30_usize);
        let mut pixels = vec![255_u8; width * height * 4];
        let mut fill = |x: std::ops::Range<usize>, y: std::ops::Range<usize>| {
            for at in y.flat_map(|y| x.clone().map(move |x| (y * width + x) * 4)) {
                pixels[at..at + 3].fill(0);
            }
        };
        fill(0..60, 0..2);
        fill(5..15, 10..21);
        fill(25..30, 8..22);
        fill(32..37, 8..22);
        let image = Image {
            width: width as u32,
            height: height as u32,
            pixels,
        };
        let number = repeat_number(&image).unwrap();
        // 12 wide and 10 apart, three times.
        assert_eq!(number.width, 3 * 22 + 2 * PADDING);
        let dark = number
            .pixels
            .as_chunks::<4>()
            .0
            .iter()
            .filter(|p| p[0] == 0);
        assert_eq!(dark.count(), 3 * 2 * 5 * 14);

        assert_eq!(one_of_three("50 50 50"), Some(50));
        assert_eq!(one_of_three("666"), Some(6));
        assert_eq!(one_of_three("e 64 64 6"), None);
        assert_eq!(one_of_three("999999999"), None);
        assert_eq!(one_of_three(""), None);
    }

    #[test]
    fn gaps_in_the_panel_are_unread_traits() {
        let rows = [Some((3, 0.07)), None, Some((5, 0.06)), None, None];
        let read = settle(&rows);
        assert_eq!(read.names.len(), 2);
        assert_eq!(read.unread, 1);
        assert_eq!(settle(&[None, None]).unread, 0);
    }
}
