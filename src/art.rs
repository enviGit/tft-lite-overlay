//! Splash art of champions for headers and cards. A picture is downloaded when
//! it is first needed and kept on disk for the patch; in memory stay only the
//! ones that were on show lately.

use std::{
    cell::RefCell,
    collections::HashMap,
    fs,
    path::{Path, PathBuf},
    sync::mpsc::Sender,
};

use eframe::egui::{ColorImage, Context, TextureHandle, TextureOptions};
use windows::Storage::Streams::{DataWriter, IBuffer};

use crate::{
    hotkey::Event,
    icons::decode,
    sources::{self, Http, bytes_of},
};

pub const WIDTH: usize = 256;
pub const HEIGHT: usize = 152;
/// About 6 MB of texture memory.
const KEPT: usize = 40;

#[derive(Default)]
struct Shelf {
    /// None while a picture is on its way, or when there is none.
    pictures: HashMap<String, (Option<TextureHandle>, u64)>,
    wanted: Vec<String>,
    loading: bool,
    /// Counts requests, to know what was on show last.
    clock: u64,
}

#[derive(Default)]
pub struct Gallery(RefCell<Shelf>);

impl Gallery {
    /// The picture of a champion. The first call only orders it.
    pub fn get(&self, id: &str) -> Option<TextureHandle> {
        let shelf = &mut *self.0.borrow_mut();
        shelf.clock += 1;
        if let Some((picture, used)) = shelf.pictures.get_mut(id) {
            *used = shelf.clock;
            return picture.clone();
        }
        shelf.pictures.insert(id.to_owned(), (None, shelf.clock));
        shelf.wanted.push(id.to_owned());
        None
    }

    /// Fetches what was ordered while drawing. Does nothing in most frames.
    pub fn load(&self, ctx: &Context, dir: Option<&Path>, version: &str, sender: &Sender<Event>) {
        let shelf = &mut *self.0.borrow_mut();
        if shelf.loading || shelf.wanted.is_empty() {
            return;
        }
        let wanted = std::mem::take(&mut shelf.wanted);
        let dir = dir.map(|dir| dir.join("art"));
        let (ctx, sender, version) = (ctx.clone(), sender.clone(), version.to_owned());
        let started = sources::spawn("art", move || {
            let http = Http::new();
            if let Some(dir) = &dir {
                forget_old(dir, &version);
            }
            let last = wanted.len().saturating_sub(1);
            for (index, id) in wanted.into_iter().enumerate() {
                let file = dir.as_ref().map(|dir| dir.join(&version).join(&id));
                let pixels = fetch(http.as_ref().ok(), file, &version, &id);
                let event = Event::Art {
                    id,
                    pixels,
                    last: index == last,
                };
                if sender.send(event).is_err() {
                    return;
                }
                ctx.request_repaint();
            }
        });
        shelf.loading = started.is_ok();
    }

    pub fn receive(&self, ctx: &Context, id: String, pixels: Option<Vec<u8>>, last: bool) {
        let shelf = &mut *self.0.borrow_mut();
        shelf.loading &= !last;
        let picture = pixels.map(|pixels| {
            let image = ColorImage::from_rgba_unmultiplied([WIDTH, HEIGHT], &pixels);
            ctx.load_texture(format!("art {id}"), image, TextureOptions::LINEAR)
        });
        shelf.pictures.insert(id, (picture, shelf.clock));
        while shelf.pictures.len() > KEPT {
            let ready = shelf.pictures.iter().filter(|(_, (p, _))| p.is_some());
            let Some(oldest) = ready.min_by_key(|(_, (_, used))| *used) else {
                break;
            };
            let oldest = oldest.0.clone();
            shelf.pictures.remove(&oldest);
        }
    }
}

/// Pictures of earlier patches are of no use any more.
fn forget_old(dir: &Path, version: &str) {
    for folder in fs::read_dir(dir).into_iter().flatten().flatten() {
        if folder.file_name() != version {
            let _ = fs::remove_dir_all(folder.path());
        }
    }
}

/// From disk, or from Data Dragon. RGBA pixels.
fn fetch(http: Option<&Http>, file: Option<PathBuf>, version: &str, id: &str) -> Option<Vec<u8>> {
    let from_disk = || {
        let bytes = fs::read(file.as_ref()?).ok()?;
        pixels(&buffer_of(&bytes).ok()?)
    };
    from_disk().or_else(|| {
        let url = format!(
            "https://ddragon.leagueoflegends.com/cdn/{version}/img/tft-champion/{id}_Splash.png"
        );
        let picture = http?.buffer(&url).ok()?;
        let pixels = pixels(&picture)?;
        // A copy that cannot be saved is only downloaded again.
        if let (Some(file), Ok(bytes)) = (&file, bytes_of(&picture)) {
            let _ = file.parent().map(fs::create_dir_all);
            let _ = fs::write(file, bytes);
        }
        Some(pixels)
    })
}

fn pixels(picture: &IBuffer) -> Option<Vec<u8>> {
    decode(picture, WIDTH, HEIGHT)
        .ok()
        .filter(|pixels| pixels.len() == WIDTH * HEIGHT * 4)
}

fn buffer_of(bytes: &[u8]) -> windows::core::Result<IBuffer> {
    let writer = DataWriter::new()?;
    writer.WriteBytes(bytes)?;
    writer.DetachBuffer()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keeps_only_the_pictures_on_show_lately() {
        let ctx = Context::default();
        let gallery = Gallery::default();
        assert!(gallery.get("first").is_none());
        assert_eq!(gallery.0.borrow().wanted, ["first"]);
        assert!(gallery.get("first").is_none());
        assert_eq!(gallery.0.borrow().wanted.len(), 1, "ordered only once");
        let picture = || Some(vec![9; WIDTH * HEIGHT * 4]);
        gallery.receive(&ctx, "first".into(), picture(), false);
        for index in 0..KEPT + 5 {
            assert!(gallery.get("first").is_some());
            gallery.receive(&ctx, format!("other {index}"), picture(), true);
        }
        assert_eq!(gallery.0.borrow().pictures.len(), KEPT);
        assert!(gallery.get("first").is_some());
        // One that does not exist is not asked for again and again.
        gallery.receive(&ctx, "missing".into(), None, true);
        gallery.0.borrow_mut().wanted.clear();
        assert!(gallery.get("missing").is_none());
        assert!(gallery.0.borrow().wanted.is_empty());
    }

    #[test]
    fn old_patches_are_cleaned_up() {
        let dir = std::env::temp_dir().join(format!("tft-lite-art-{}", std::process::id()));
        for version in ["1.0", "2.0"] {
            fs::create_dir_all(dir.join(version)).unwrap();
            fs::write(dir.join(version).join("a"), "x").unwrap();
        }
        forget_old(&dir, "2.0");
        assert!(!dir.join("1.0").exists() && dir.join("2.0").join("a").exists());
        fs::remove_dir_all(dir).unwrap();
    }
}
