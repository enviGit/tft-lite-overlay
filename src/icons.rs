//! Small icons packed into one texture. They are downloaded once per game
//! patch and kept on disk as raw pixels, so starting up decodes nothing.

use std::{
    collections::{HashMap, HashSet},
    fs,
    io::{Read, Seek, SeekFrom},
    path::Path,
};

use eframe::egui::{
    Color32, ColorImage, Context, Mesh, Painter, Pos2, Rect, TextureHandle, TextureOptions, Vec2,
    epaint::RectShape, pos2, vec2,
};
use serde::{Deserialize, Serialize};
use windows::{
    Graphics::Imaging::{
        BitmapAlphaMode, BitmapDecoder, BitmapInterpolationMode, BitmapPixelFormat,
        BitmapTransform, ColorManagementMode, ExifOrientationMode,
    },
    Storage::Streams::{IBuffer, InMemoryRandomAccessStream},
};

use crate::{bench::Component, model::DataSet, sources::Http};

pub const CELL: usize = 40;
const COLUMNS: usize = 32;
const CELL_BYTES: usize = CELL * CELL * 4;

/// Icons as they are stored on disk: one CELL x CELL RGBA block after another.
#[derive(Serialize, Deserialize)]
struct Index {
    version: String,
    ids: Vec<String>,
}

pub struct Pack {
    index: Index,
    pixels: Vec<u8>,
}

impl Pack {
    pub fn load(dir: &Path, version: &str) -> Option<Self> {
        let index: Index =
            serde_json::from_str(&fs::read_to_string(dir.join("icons.json")).ok()?).ok()?;
        let pixels = fs::read(dir.join("icons.bin")).ok()?;
        (index.version == version && pixels.len() == index.ids.len() * CELL_BYTES)
            .then_some(Self { index, pixels })
    }

    fn save(&self, dir: &Path) -> std::io::Result<()> {
        fs::create_dir_all(dir)?;
        fs::write(dir.join("icons.bin"), &self.pixels)?;
        fs::write(
            dir.join("icons.json"),
            serde_json::to_string(&self.index).map_err(std::io::Error::other)?,
        )
    }

    /// Some icons from disk as RGBA pixels, for drawing outside the window.
    /// The pack is not kept in memory.
    pub fn pick(dir: &Path, ids: &HashSet<&str>) -> HashMap<String, Vec<u8>> {
        let read = || -> Option<HashMap<String, Vec<u8>>> {
            let index = fs::read_to_string(dir.join("icons.json")).ok()?;
            let index: Index = serde_json::from_str(&index).ok()?;
            let mut file = fs::File::open(dir.join("icons.bin")).ok()?;
            let mut found = HashMap::new();
            for (cell, id) in index.ids.into_iter().enumerate() {
                if !ids.contains(id.as_str()) {
                    continue;
                }
                let mut pixels = vec![0; CELL_BYTES];
                let start = SeekFrom::Start((cell * CELL_BYTES) as u64);
                file.seek(start).ok()?;
                file.read_exact(&mut pixels).ok()?;
                found.insert(id, pixels);
            }
            Some(found)
        };
        read().unwrap_or_default()
    }

    /// Templates for reading the item bench.
    pub fn components(&self, data: &DataSet) -> Vec<Component> {
        data.items
            .iter()
            .filter(|item| item.kind().is_some())
            .filter_map(|item| {
                let cell = self.index.ids.iter().position(|id| *id == item.id)?;
                let pixels = self.pixels.as_chunks::<CELL_BYTES>().0.get(cell)?;
                Some(Component::new(item.name.clone(), CELL, pixels))
            })
            .collect()
    }

    /// Downloads every icon from Data Dragon. Must run on a WinRT thread.
    pub fn download(jobs: &Jobs, dir: Option<&Path>) -> Result<Self, String> {
        let http = Http::new()?;
        let mut pack = Self {
            index: Index {
                version: jobs.version.clone(),
                ids: Vec::new(),
            },
            pixels: Vec::with_capacity(jobs.icons.len() * CELL_BYTES),
        };
        let mut missing = 0;
        for (id, url) in &jobs.icons {
            let picture = http.buffer(url);
            match picture.and_then(|picture| decode(&picture, CELL, CELL)) {
                Ok(pixels) if pixels.len() == CELL_BYTES => {
                    pack.index.ids.push(id.clone());
                    pack.pixels.extend_from_slice(&pixels);
                }
                _ => missing += 1,
            }
            // Offline: give up early instead of trying hundreds of files.
            if missing > 40 && missing > pack.index.ids.len() {
                return Err("Data Dragon: offline?".into());
            }
        }
        if let Some(dir) = dir {
            pack.save(dir).map_err(|e| e.to_string())?;
        }
        Ok(pack)
    }
}

/// What to download, detached from the store so a thread can own it.
pub struct Jobs {
    version: String,
    /// Id and address of each icon.
    icons: Vec<(String, String)>,
}

impl Jobs {
    /// Changes with the patch, and when icons from elsewhere are added.
    pub fn version(data: &DataSet) -> String {
        let extra = data.augments.iter().filter(|a| a.icon.is_some()).count();
        format!("{}+{extra}", data.data_version)
    }

    pub fn new(data: &DataSet) -> Self {
        let official = |kind: &str, id: &String| {
            // A plus would be read as a space.
            let url = format!(
                "https://ddragon.leagueoflegends.com/cdn/{}/img/{kind}/{}.png",
                data.data_version,
                id.replace('+', "%2B")
            );
            (id.clone(), url)
        };
        let augments = data.augments.iter().map(|a| match &a.icon {
            Some(url) => (a.id.clone(), url.clone()),
            None => official("tft-augment", &a.id),
        });
        let champions = data
            .champions
            .iter()
            .map(|c| official("tft-champion", &c.id));
        let items = data.items.iter().map(|i| official("tft-item", &i.id));
        Self {
            version: Self::version(data),
            icons: champions.chain(items).chain(augments).collect(),
        }
    }
}

/// RGBA pixels of a picture file, scaled to the given size.
pub fn decode(picture: &IBuffer, width: usize, height: usize) -> windows::core::Result<Vec<u8>> {
    let stream = InMemoryRandomAccessStream::new()?;
    stream.WriteAsync(picture)?.join()?;
    stream.Seek(0)?;
    let transform = BitmapTransform::new()?;
    transform.SetScaledWidth(width as u32)?;
    transform.SetScaledHeight(height as u32)?;
    transform.SetInterpolationMode(BitmapInterpolationMode::Fant)?;
    let pixels = BitmapDecoder::CreateAsync(&stream)?
        .join()?
        .GetPixelDataTransformedAsync(
            BitmapPixelFormat::Rgba8,
            BitmapAlphaMode::Straight,
            &transform,
            ExifOrientationMode::IgnoreExifOrientation,
            ColorManagementMode::DoNotColorManage,
        )?
        .join()?
        .DetachPixelData()?;
    Ok(pixels.to_vec())
}

/// The pack uploaded to the GPU; the pixels are not kept in RAM.
pub struct Icons {
    texture: TextureHandle,
    cells: HashMap<String, usize>,
    rows: usize,
}

impl Icons {
    pub fn upload(ctx: &Context, pack: Pack) -> Option<Self> {
        let count = pack.index.ids.len();
        if count == 0 {
            return None;
        }
        let rows = count.div_ceil(COLUMNS);
        let width = COLUMNS * CELL;
        let mut image = vec![Color32::TRANSPARENT; width * rows * CELL];
        for (cell, pixels) in pack.pixels.as_chunks::<CELL_BYTES>().0.iter().enumerate() {
            let (left, top) = (cell % COLUMNS * CELL, cell / COLUMNS * CELL);
            for (at, [r, g, b, a]) in pixels.as_chunks::<4>().0.iter().enumerate() {
                let (x, y) = (left + at % CELL, top + at / CELL);
                image[y * width + x] = Color32::from_rgba_unmultiplied(*r, *g, *b, *a);
            }
        }
        let image = ColorImage::new([width, rows * CELL], image);
        Some(Self {
            texture: ctx.load_texture("icons", image, TextureOptions::LINEAR),
            cells: pack
                .index
                .ids
                .into_iter()
                .enumerate()
                .map(|(cell, id)| (id, cell))
                .collect(),
            rows,
        })
    }

    fn uv(&self, id: &str) -> Option<Rect> {
        let cell = *self.cells.get(id)?;
        let size = vec2(1.0 / COLUMNS as f32, 1.0 / self.rows as f32);
        let min = pos2(
            (cell % COLUMNS) as f32 * size.x,
            (cell / COLUMNS) as f32 * size.y,
        );
        // Half a pixel in, so neighbours do not bleed through the filter.
        Some(Rect::from_min_size(min, size).shrink2(size * (0.5 / CELL as f32)))
    }

    /// Returns false when there is no such icon.
    pub fn paint(&self, painter: &Painter, id: &str, rect: Rect) -> bool {
        let Some(uv) = self.uv(id) else {
            return false;
        };
        painter
            .add(RectShape::filled(rect, 4.0, Color32::WHITE).with_texture(self.texture.id(), uv));
        true
    }

    /// Paints an icon cut to a convex polygon around `middle`.
    pub fn paint_polygon(
        &self,
        painter: &Painter,
        id: &str,
        middle: Pos2,
        points: &[Pos2],
    ) -> bool {
        let Some(uv) = self.uv(id) else {
            return false;
        };
        let radius = points
            .iter()
            .map(|point| point.distance(middle))
            .fold(1.0, f32::max);
        let at = |point: Pos2| -> Pos2 {
            let relative: Vec2 = (point - middle) / (2.0 * radius);
            uv.center() + relative * uv.size()
        };
        let mut mesh = Mesh::with_texture(self.texture.id());
        let vertex = |point: Pos2| eframe::egui::epaint::Vertex {
            pos: point,
            uv: at(point),
            color: Color32::WHITE,
        };
        mesh.vertices.push(vertex(middle));
        mesh.vertices
            .extend(points.iter().map(|point| vertex(*point)));
        let count = points.len() as u32;
        for corner in 0..count {
            mesh.add_triangle(0, corner + 1, (corner + 1) % count + 1);
        }
        painter.add(mesh);
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pack_survives_a_restart_and_rejects_another_patch() {
        let dir = std::env::temp_dir().join(format!("tft-lite-icons-{}", std::process::id()));
        let pack = Pack {
            index: Index {
                version: "1".into(),
                ids: vec!["a".into(), "b".into()],
            },
            pixels: [vec![7; CELL_BYTES], vec![8; CELL_BYTES]].concat(),
        };
        pack.save(&dir).unwrap();
        let picked = Pack::pick(&dir, &HashSet::from(["b", "other"]));
        assert_eq!(picked.len(), 1);
        assert_eq!(picked["b"], vec![8; CELL_BYTES]);
        assert_eq!(Pack::load(&dir, "1").unwrap().index.ids, ["a", "b"]);
        assert!(Pack::load(&dir, "2").is_none());
        fs::write(dir.join("icons.bin"), [0; 10]).unwrap();
        assert!(Pack::load(&dir, "1").is_none());
        fs::remove_dir_all(dir).unwrap();
    }
}
