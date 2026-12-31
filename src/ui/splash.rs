//! Splash art behind headers and in cards, faded into them.

use eframe::egui::{Color32, Mesh, Painter, Pos2, Rect, Shape, TextureId, pos2};

use super::View;
use crate::art::{HEIGHT, WIDTH};

/// Faces are to the right of the middle, in the upper half of the picture.
const FACE: f32 = 0.36;
/// Fits the corners of the cards.
const RADIUS: f32 = 8.0;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Side {
    /// At the left edge of a card, fading to the right.
    Left,
    /// At the right edge, fading to the left.
    Right,
    /// The whole card.
    Full,
}

impl View<'_> {
    /// Returns false while there is no picture.
    pub fn splash(
        &self,
        painter: &Painter,
        rect: Rect,
        champion: &str,
        side: Side,
        strength: f32,
    ) -> bool {
        // More pictures out of sight than fit in memory would push each other
        // out and load for ever.
        if !painter.clip_rect().intersects(rect) {
            return false;
        }
        let id = self.store.id_of(champion);
        let Some(picture) = id.and_then(|id| self.art.get(id)) else {
            return false;
        };
        painter.add(Shape::mesh(mesh(picture.id(), rect, side, strength)));
        true
    }
}

/// The part of the picture that a card of this shape shows.
fn window(rect: Rect, side: Side) -> Rect {
    let shape = rect.width() / rect.height();
    let picture = WIDTH as f32 / HEIGHT as f32;
    let widest: f32 = match side {
        Side::Left => 0.62,
        Side::Right => 1.0,
        Side::Full => 0.9,
    };
    let width = widest.min(shape / picture);
    let height = width * picture / shape;
    // Narrow windows look at the face, not at the edge.
    let right = 1.0 - (1.0 - width) * 0.12;
    let top = (FACE - height / 2.0).clamp(0.0, (1.0 - height).max(0.0));
    Rect::from_min_max(pos2(right - width, top), pos2(right, top + height))
}

fn mesh(texture: TextureId, rect: Rect, side: Side, strength: f32) -> Mesh {
    let part = window(rect, side);
    let mut mesh = Mesh::with_texture(texture);
    // Closer together in the corners, which have to be round.
    let edge = [0.0, 0.5, 1.5, 3.0, 5.0, RADIUS];
    let middle = (1..12_u8).map(|step| {
        let room = rect.width() - 2.0 * RADIUS;
        RADIUS + room * f32::from(step) / 12.0
    });
    let columns: Vec<f32> = edge
        .into_iter()
        .chain(middle)
        .chain(edge.into_iter().rev().map(|x| rect.width() - x))
        .collect();
    for (index, x) in columns.iter().enumerate() {
        let across = x / rect.width();
        let light = match side {
            Side::Left => smooth((1.0 - across) / 0.55),
            Side::Right => smooth(across / 0.6),
            Side::Full => 1.0,
        };
        let from_edge = match side {
            Side::Left => *x,
            Side::Right => rect.width() - x,
            Side::Full => x.min(rect.width() - x),
        };
        let inside = (RADIUS - from_edge).max(0.0);
        let inset = RADIUS - (RADIUS * RADIUS - inside * inside).max(0.0).sqrt();
        let alpha = (light * strength * 255.0) as u8;
        // The same in all channels: a see-through picture, not a dark one.
        let color = Color32::from_rgba_premultiplied(alpha, alpha, alpha, alpha);
        for y in [rect.top() + inset, rect.bottom() - inset] {
            let down = (y - rect.top()) / rect.height();
            mesh.vertices.push(eframe::egui::epaint::Vertex {
                pos: Pos2::new(rect.left() + x, y),
                uv: pos2(
                    part.left() + across * part.width(),
                    part.top() + down * part.height(),
                ),
                color,
            });
        }
        if index > 0 {
            let last = index as u32 * 2;
            mesh.add_triangle(last - 2, last - 1, last);
            mesh.add_triangle(last - 1, last, last + 1);
        }
    }
    mesh
}

fn smooth(value: f32) -> f32 {
    let value = value.clamp(0.0, 1.0);
    value * value * (3.0 - 2.0 * value)
}

#[cfg(test)]
mod tests {
    use super::*;
    use eframe::egui::vec2;

    #[test]
    fn pictures_stay_in_their_card_and_fade_out() {
        for (side, size) in [
            (Side::Left, vec2(92.0, 54.0)),
            (Side::Left, vec2(84.0, 40.0)),
            (Side::Right, vec2(230.0, 100.0)),
            (Side::Right, vec2(300.0, 62.0)),
            (Side::Full, vec2(94.0, 58.0)),
            (Side::Full, vec2(40.0, 90.0)),
        ] {
            let rect = Rect::from_min_size(pos2(10.0, 20.0), size);
            let mesh = mesh(TextureId::default(), rect, side, 0.8);
            assert!(mesh.is_valid());
            for vertex in &mesh.vertices {
                assert!(rect.expand(0.01).contains(vertex.pos), "{side:?} {size:?}");
                let whole = Rect::from_min_max(Pos2::ZERO, pos2(1.0, 1.0));
                assert!(whole.expand(0.001).contains(vertex.uv), "{side:?} {size:?}");
            }
            // Not stretched.
            let part = window(rect, side);
            let shape = part.width() * WIDTH as f32 / (part.height() * HEIGHT as f32);
            assert!((shape - size.x / size.y).abs() < 0.02);
            let first = mesh.vertices.first().unwrap().color.a();
            let last = mesh.vertices.last().unwrap().color.a();
            match side {
                Side::Left => assert!(first > 200 && last == 0),
                Side::Right => assert!(first == 0 && last > 200),
                Side::Full => assert_eq!(first, last),
            }
        }
    }
}
