//! Projects-list covers: which frames stand for a roll, the card mosaic
//! painting, and the pure layout helpers behind them.

use std::path::Path;

use eframe::egui::{self, vec2};

use super::jobs;
use super::{
    CARD_GAP, CARD_MIN_W, CARD_PAD, META_H, MOSAIC_GAP, NAME_H, RollCover, TEXT_GAP, folder_name,
};
use crate::engine::pipeline::{self, Renderer};
use crate::engine::settings::OutputSpace;
use crate::engine::sidecar::{Flag, RollInfo, Sidecar};

/// Which frames stand for a roll: `(flag, usable)` per frame, in roll order.
/// Picks come first, and the rest of the strip is filled evenly from the
/// unflagged frames. Rejected and unusable frames never show.
pub(super) fn pick_cover(frames: &[(Flag, bool)], n: usize) -> Vec<usize> {
    let of = |flag: Flag| -> Vec<usize> {
        frames
            .iter()
            .enumerate()
            .filter(|(_, (f, usable))| *usable && *f == flag)
            .map(|(i, _)| i)
            .collect()
    };
    let spaced = |v: &[usize], n: usize| -> Vec<usize> {
        if v.len() <= n {
            return v.to_vec();
        }
        (0..n).map(|k| v[k * v.len() / n]).collect()
    };
    let mut out = spaced(&of(Flag::Pick), n);
    out.extend(spaced(&of(Flag::None), n - out.len()));
    out.sort_unstable();
    out
}

/// Put the roll's first pick in the card's large spot.
pub(super) fn pick_leads(picked: &mut [usize], frames: &[(Flag, bool)]) {
    if let Some(p) = picked.iter().position(|&i| frames[i].0 == Flag::Pick) {
        picked[..=p].rotate_right(1);
    }
}

/// A frame as the grid renders it, from its cached thumbnail source, or for
/// the `large` spot from its cached proxy when there is one. A card is never
/// worth decoding a RAW for, so a frame with neither is left out.
pub(super) fn render_cover_frame(
    image: &Path,
    sc: &Sidecar,
    large: bool,
) -> Option<egui::ColorImage> {
    let src = large
        .then(|| jobs::read_cached_proxy(image))
        .flatten()
        .or_else(|| jobs::read_thumb(image))?;
    let analysis = sc.analysis.as_ref()?;
    let neg = pipeline::prepare_negative(&src, &sc.settings, analysis.base);
    let levels = pipeline::levels_for(&sc.settings, Some(analysis), sc.roll.as_ref());
    let r = Renderer::new(&sc.settings, levels.as_ref(), OutputSpace::Srgb);
    Some(super::super::to_color_image(
        &r.render(&neg, 0.0),
        neg.width,
        neg.height,
    ))
}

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

pub(super) fn roll_name(dir: &Path, info: Option<&RollInfo>) -> String {
    info.map(|i| i.name.clone())
        .filter(|n| !n.trim().is_empty())
        .unwrap_or_else(|| folder_name(dir))
}

/// "Today", "3 days ago", … for a time `secs` ago.
fn time_ago(secs: u64) -> String {
    const DAY: u64 = 86_400;
    let plural = |n: u64, unit: &str| format!("{n} {unit}{} ago", if n == 1 { "" } else { "s" });
    match secs / DAY {
        0 => "Today".into(),
        1 => "Yesterday".into(),
        d @ 2..=13 => plural(d, "day"),
        d @ 14..=59 => plural(d / 7, "week"),
        d @ 60..=729 => plural(d / 30, "month"),
        d => plural(d / 365, "year"),
    }
}

/// The metadata line of a row.
pub(super) fn row_meta(c: &RollCover, now: u64) -> String {
    let mut parts: Vec<String> = Vec::new();
    if let Some(m) = c.info.as_ref().map(|i| &i.metadata) {
        if !m.film_stock.is_empty() {
            parts.push(m.film_stock.clone());
        }
        let cam = format!("{} {}", m.camera_make, m.camera_model);
        if !cam.trim().is_empty() {
            parts.push(cam.trim().to_string());
        }
    }
    if let Some(date) = c.info.as_ref().map(|i| &i.date).filter(|d| !d.is_empty()) {
        parts.push(date.clone());
    }
    parts.push(format!(
        "{} frame{}",
        c.count,
        if c.count == 1 { "" } else { "s" }
    ));
    if let Some(t) = c.edited {
        parts.push(time_ago(now.saturating_sub(t)));
    }
    parts.join(" · ")
}

pub(super) mod cards;

#[cfg(test)]
mod tests;
