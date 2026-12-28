//! Windows' built-in OCR plus turning its lines into known names.

use std::collections::BTreeSet;

use windows::{
    Globalization::Language,
    Graphics::Imaging::{BitmapPixelFormat, SoftwareBitmap},
    Media::Ocr::OcrEngine,
    Storage::Streams::DataWriter,
    core::HSTRING,
};

use crate::{capture::Image, lang::tr, store::NameIndex};

#[derive(Clone)]
pub struct Word {
    pub text: String,
    /// Horizontal centre as a fraction of the image width.
    pub x: f32,
    /// Left edge, in the same unit.
    pub left: f32,
    /// Vertical centre as a fraction of the image height.
    pub y: f32,
}

pub type Line = Vec<Word>;

/// Names closer than this, as a fraction of the shop, are on the same card.
const SAME_CARD: f32 = 0.08;

pub struct Ocr {
    engine: OcrEngine,
    pub max_side: u32,
}

impl Ocr {
    pub fn new() -> Result<Self, String> {
        let engine = OcrEngine::TryCreateFromUserProfileLanguages()
            .or_else(|_| {
                let english = Language::CreateLanguage(&HSTRING::from("en-US"))?;
                OcrEngine::TryCreateFromLanguage(&english)
            })
            .map_err(|_| {
                tr(
                    "brak pakietu OCR w Windows (Ustawienia > Czas i język > Język)",
                    "Windows has no OCR language pack (Settings > Time & language > Language)",
                )
                .to_owned()
            })?;
        let max_side = OcrEngine::MaxImageDimension().map_err(|e| e.message())?;
        Ok(Self { engine, max_side })
    }

    pub fn read(&self, image: &Image) -> Result<Vec<Line>, String> {
        self.read_inner(image)
            .map_err(|e| format!("OCR: {}", e.message()))
    }

    fn read_inner(&self, image: &Image) -> windows::core::Result<Vec<Line>> {
        let writer = DataWriter::new()?;
        writer.WriteBytes(&image.pixels)?;
        let bitmap = SoftwareBitmap::CreateCopyFromBuffer(
            &writer.DetachBuffer()?,
            BitmapPixelFormat::Bgra8,
            image.width as i32,
            image.height as i32,
        )?;
        let result = self.engine.RecognizeAsync(&bitmap)?.join()?;
        let mut lines = Vec::new();
        for line in result.Lines()? {
            let mut words = Vec::new();
            for word in line.Words()? {
                let rect = word.BoundingRect()?;
                words.push(Word {
                    text: word.Text()?.to_string_lossy(),
                    x: (rect.X + rect.Width / 2.0) / image.width as f32,
                    left: rect.X / image.width as f32,
                    y: (rect.Y + rect.Height / 2.0) / image.height as f32,
                });
            }
            lines.push(words);
        }
        Ok(lines)
    }
}

/// Finds one augment per card. OCR may glue text from neighbouring cards into
/// one line, so words are first split into three columns.
pub fn find_augments(lines: &[Line], index: &NameIndex) -> [Option<usize>; 3] {
    std::array::from_fn(|column| {
        let texts: Vec<String> = lines
            .iter()
            .map(|line| {
                line.iter()
                    .filter(|word| ((word.x * 3.0) as usize).min(2) == column)
                    .map(|word| word.text.as_str())
                    .collect::<Vec<_>>()
                    .join(" ")
            })
            .filter(|text| !text.is_empty())
            .collect();
        // Long names wrap onto a second line.
        let wrapped = texts.windows(2).map(|pair| pair.join(" "));
        let mut best: Option<(usize, f64)> = None;
        for text in texts.iter().cloned().chain(wrapped) {
            if let Some(hit) = index.best(&text)
                && best.is_none_or(|(_, score)| hit.1 > score)
            {
                best = Some(hit);
            }
        }
        best.map(|(found, _)| found)
    })
}

/// Champions in the shop from left to right, repeats included. The lines may
/// come from several reads of the same shop.
pub fn find_cards(lines: &[Line], index: &NameIndex) -> Vec<usize> {
    let mut cards: Vec<(usize, f32)> = Vec::new();
    for (name, left) in find_every(lines, index) {
        if cards
            .iter()
            .all(|(_, other)| (other - left).abs() > SAME_CARD)
        {
            cards.push((name, left));
        }
    }
    cards.sort_by(|a, b| a.1.total_cmp(&b.1));
    cards.into_iter().map(|(name, _)| name).collect()
}

/// All names in the lines with the left edge of each. No name repeats.
pub fn find_placed(lines: &[Line], index: &NameIndex) -> Vec<(usize, f32)> {
    let mut found = find_every(lines, index);
    let mut known = BTreeSet::new();
    found.retain(|(name, _)| known.insert(*name));
    found
}

/// Tries runs of up to three words.
fn find_every(lines: &[Line], index: &NameIndex) -> Vec<(usize, f32)> {
    let mut found: Vec<(usize, f32)> = Vec::new();
    for line in lines {
        let mut start = 0;
        while start < line.len() {
            // A count in front of a name is not a part of it.
            if !line[start].text.chars().any(char::is_alphabetic) {
                start += 1;
                continue;
            }
            let longest = (line.len() - start).min(3);
            let hit = (1..=longest).rev().find_map(|count| {
                let text = line[start..start + count]
                    .iter()
                    .map(|word| word.text.as_str())
                    .collect::<Vec<_>>()
                    .join(" ");
                Some((index.best(&text)?.0, count))
            });
            match hit {
                Some((name, count)) => {
                    found.push((name, line[start].left));
                    start += count;
                }
                None => start += 1,
            }
        }
    }
    found
}

#[cfg(test)]
mod tests {
    use super::*;

    fn line(words: &[(&str, f32)]) -> Line {
        words
            .iter()
            .map(|(text, x)| Word {
                text: (*text).to_owned(),
                x: *x,
                left: *x,
                y: 0.0,
            })
            .collect()
    }

    #[test]
    fn splits_glued_cards_and_joins_wrapped_names() {
        let index = NameIndex::new([
            ("Latent Forge", None),
            ("Branching Out", None),
            ("Death By A Thousand Cuts", None),
        ]);
        let lines = [
            line(&[
                ("Latent", 0.1),
                ("Forge", 0.2),
                ("Branching", 0.45),
                ("Out", 0.55),
                ("Death", 0.75),
                ("By", 0.8),
                ("A", 0.85),
            ]),
            line(&[("Thousand", 0.78), ("Cuts", 0.88)]),
            line(&[("Gain", 0.1), ("gold", 0.2)]),
        ];
        assert_eq!(find_augments(&lines, &index), [Some(0), Some(1), Some(2)]);
        assert_eq!(find_augments(&[], &index), [None; 3]);
    }

    #[test]
    fn finds_multi_word_names_in_a_row() {
        let index = NameIndex::new([("Twisted Fate", None), ("Vi", None), ("Jax", None)]);
        let lines = [line(&[
            ("Twisted", 0.1),
            ("Fate", 0.2),
            ("4", 0.25),
            ("Jax", 0.4),
        ])];
        assert_eq!(find_cards(&lines, &index), [0, 2]);
        assert_eq!(find_placed(&lines, &index), [(0, 0.1), (2, 0.4)]);
    }

    #[test]
    fn cards_repeat_but_a_second_read_does_not_add_any() {
        let index = NameIndex::new([("Jhin", None), ("Graves", None)]);
        let first = line(&[("Graves", 0.44), ("Jhin", 0.05)]);
        let second = line(&[("Jhin", 0.06), ("Jhin", 0.25), ("Graves", 0.45)]);
        assert_eq!(find_cards(&[first, second], &index), [0, 0, 1]);
    }

    /// Draws text with GDI and reads it back through the real Windows engine.
    #[test]
    fn windows_ocr_reads_rendered_names() {
        use windows::Win32::{
            Foundation::{COLORREF, RECT},
            Graphics::Gdi::*,
        };
        use windows::core::w;

        let ocr = match Ocr::new() {
            Ok(ocr) => ocr,
            Err(e) => {
                println!("SKIPPED, no OCR engine: {e}");
                return;
            }
        };
        let (width, height) = (1200i32, 200i32);
        let mut pixels = vec![0u8; (width * height * 4) as usize];
        let mut header = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER {
                biSize: size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: width,
                biHeight: -height,
                biPlanes: 1,
                biBitCount: 32,
                ..Default::default()
            },
            ..Default::default()
        };
        // SAFETY: test-only drawing into an owned bitmap; buffer matches `header`.
        unsafe {
            let screen = GetDC(None);
            let dc = CreateCompatibleDC(Some(screen));
            let bitmap = CreateCompatibleBitmap(screen, width, height);
            let previous = SelectObject(dc, bitmap.into());
            let font = CreateFontW(
                40,
                0,
                0,
                0,
                600,
                0,
                0,
                0,
                DEFAULT_CHARSET,
                OUT_DEFAULT_PRECIS,
                CLIP_DEFAULT_PRECIS,
                ANTIALIASED_QUALITY,
                0,
                w!("Segoe UI"),
            );
            let old_font = SelectObject(dc, font.into());
            SetBkColor(dc, COLORREF(0x0030_2018));
            SetTextColor(dc, COLORREF(0x00FF_FFFF));
            let mut all = RECT {
                right: width,
                bottom: height,
                ..Default::default()
            };
            let brush = CreateSolidBrush(COLORREF(0x0030_2018));
            FillRect(dc, &all, brush);
            for (slot, name) in ["Latent Forge", "Branching Out", "Portable Forge"]
                .iter()
                .enumerate()
            {
                all.left = slot as i32 * 400;
                all.right = all.left + 400;
                let mut text: Vec<u16> = name.encode_utf16().collect();
                DrawTextW(
                    dc,
                    &mut text,
                    &mut all,
                    DT_CENTER | DT_VCENTER | DT_SINGLELINE,
                );
            }
            SelectObject(dc, old_font);
            SelectObject(dc, previous);
            let lines = GetDIBits(
                dc,
                bitmap,
                0,
                height as u32,
                Some(pixels.as_mut_ptr().cast()),
                &mut header,
                DIB_RGB_COLORS,
            );
            assert_eq!(lines, height);
            let _ = DeleteObject(brush.into());
            let _ = DeleteObject(font.into());
            let _ = DeleteObject(bitmap.into());
            let _ = DeleteDC(dc);
            ReleaseDC(None, screen);
        }
        pixels
            .as_chunks_mut::<4>()
            .0
            .iter_mut()
            .for_each(|p| p[3] = 255);
        let image = Image {
            width: width as u32,
            height: height as u32,
            pixels,
        };
        let lines = ocr.read(&image).unwrap();
        let index = NameIndex::new([
            ("Latent Forge", None),
            ("Branching Out", None),
            ("Portable Forge", None),
        ]);
        assert_eq!(find_augments(&lines, &index), [Some(0), Some(1), Some(2)]);
        println!("Windows OCR verified");
    }
}
