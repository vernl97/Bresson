//! Roll metadata (`NLP/roll.json`), the Projects screen's per-roll summaries,
//! and the pure helpers behind a roll's cover and metadata line.

mod session;

use std::path::Path;

use super::jobs::{self};
use super::types::{RenderedImage, RollState, RollSummary};
use crate::engine::pipeline::{self, Renderer};
use crate::engine::settings::OutputSpace;
use crate::engine::sidecar::{Flag, RollInfo, Sidecar};

/// Frames on a roll's card: one large, two small.
pub const COVER_FRAMES: usize = 3;

impl RollState {
    pub fn set_summary(
        &mut self,
        dir: &Path,
        exists: bool,
        info: Option<RollInfo>,
        count: usize,
        edited: Option<u64>,
    ) {
        if let Some(c) = self.summaries.get_mut(dir) {
            c.exists = exists;
            c.info = info;
            c.count = count;
            c.edited = edited;
            c.loaded = true;
        }
    }
}

pub fn folder_name(dir: &Path) -> String {
    dir.file_name()
        .map(|n| n.to_string_lossy().to_string())
        .unwrap_or_else(|| dir.display().to_string())
}

pub fn roll_name(dir: &Path, info: Option<&RollInfo>) -> String {
    info.map(|i| i.name.clone())
        .filter(|n| !n.trim().is_empty())
        .unwrap_or_else(|| folder_name(dir))
}

pub fn pick_cover(frames: &[(Flag, bool)], n: usize) -> Vec<usize> {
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

pub fn pick_leads(picked: &mut [usize], frames: &[(Flag, bool)]) {
    if let Some(p) = picked.iter().position(|&i| frames[i].0 == Flag::Pick) {
        picked[..=p].rotate_right(1);
    }
}

/// A frame as the grid renders it, from its cached thumbnail source, or for
/// the `large` spot from its cached proxy when there is one.
pub fn render_cover_frame(image: &Path, sc: &Sidecar, large: bool) -> Option<RenderedImage> {
    let src = large
        .then(|| jobs::read_cached_proxy(image))
        .flatten()
        .or_else(|| jobs::read_thumb(image))?;
    let analysis = sc.analysis.as_ref()?;
    let neg = pipeline::prepare_negative(&src, &sc.settings, analysis.base);
    let levels = pipeline::levels_for(&sc.settings, Some(analysis), sc.roll.as_ref());
    let r = Renderer::new(&sc.settings, levels.as_ref(), OutputSpace::Srgb);
    Some(RenderedImage::from_linear_rgb(
        &r.render(&neg, 0.0),
        neg.width,
        neg.height,
    ))
}

pub fn time_ago(secs: u64) -> String {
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

pub fn row_meta(c: &RollSummary, now: u64) -> String {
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
