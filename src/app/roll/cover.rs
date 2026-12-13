//! Projects-list covers: the card mosaic painting and the pure layout
//! helpers behind it.

use eframe::egui::{self, vec2};

use super::{CARD_GAP, CARD_MIN_W, CARD_PAD, META_H, MOSAIC_GAP, NAME_H, TEXT_GAP};

/// How many columns fit in `width`, and the size of a card that fills its column.
pub(super) fn grid_layout(width: f32) -> (usize, egui::Vec2) {
    let cols = (((width + CARD_GAP) / (CARD_MIN_W + CARD_GAP)).floor() as usize).max(1);
    let w = (width - CARD_GAP * (cols - 1) as f32) / cols as f32;
    let inner = w - CARD_PAD * 2.0;
    // Three frames make squares: the large one the mosaic's height, two small beside it.
    let picture = (inner - MOSAIC_GAP / 2.0) / 1.5;
    let h = CARD_PAD * 2.0 + picture + TEXT_GAP + NAME_H + META_H;
    (cols, vec2(w, h))
}

/// Where `n` frames sit in a card's picture.
pub(super) fn mosaic(rect: egui::Rect, n: usize) -> Vec<egui::Rect> {
    let rect_at = |x: f32, y: f32, w: f32, h: f32| {
        egui::Rect::from_min_size(rect.min + vec2(x, y), vec2(w, h))
    };
    let (w, h) = (rect.width(), rect.height());
    match n {
        0 => Vec::new(),
        1 => vec![rect],
        2 => {
            let half = (w - MOSAIC_GAP) / 2.0;
            vec![
                rect_at(0.0, 0.0, half, h),
                rect_at(half + MOSAIC_GAP, 0.0, half, h),
            ]
        }
        _ => {
            let small = (h - MOSAIC_GAP) / 2.0;
            let x = w - small;
            vec![
                rect_at(0.0, 0.0, x - MOSAIC_GAP, h),
                rect_at(x, 0.0, small, small),
                rect_at(x, small + MOSAIC_GAP, small, small),
            ]
        }
    }
}

/// The centred part of a `[w, h]` image with the shape of `target`.
fn cover_uv([w, h]: [usize; 2], target: egui::Vec2) -> egui::Rect {
    let image = w.max(1) as f32 / h.max(1) as f32;
    let shape = target.x / target.y.max(1.0);
    let size = if image > shape {
        vec2(shape / image, 1.0)
    } else {
        vec2(1.0, image / shape)
    };
    egui::Rect::from_center_size(egui::pos2(0.5, 0.5), size)
}

pub(super) mod cards;

#[cfg(test)]
mod tests;
