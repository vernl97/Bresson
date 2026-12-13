//! Cached negative density, GPU textures, CPU fallback textures, and histogram
//! state for the single-frame editor.

use std::sync::Arc;
use std::sync::mpsc::Receiver;

use eframe::egui;

use super::heal::SpotMap;
use crate::app::gpu;
use crate::engine::decode::SourceImage;
use crate::engine::pipeline::Negative;
use crate::engine::settings::{AnalysisKey, BurnStroke, HealSpot, Settings};

mod cache;
mod display;
#[cfg(test)]
mod tests;

#[derive(Clone, PartialEq)]
pub(super) struct NegCacheKey {
    pub analysis: AnalysisKey,
    pub crop: [i32; 4],
    pub straighten: i32,
    pub rotation: u8,
    pub flip_h: bool,
    pub base: [i32; 3],
    pub low: bool,
    pub heal: Vec<HealSpot>,
}

impl NegCacheKey {
    fn from_settings(s: &Settings, base: [f32; 3], low: bool) -> Self {
        Self {
            analysis: s.analysis_key(),
            crop: s.crop.map(|v| (v * 100.0).round() as i32),
            straighten: (s.straighten * 100.0).round() as i32,
            rotation: s.rotation,
            flip_h: s.flip_h,
            base: base.map(|v| (v * 1e5) as i32),
            low,
            heal: s.heal.clone(),
        }
    }
}

/// A full-size negative rebuilt on the pool, with the keys it was built for.
struct Built {
    /// The editor image it was prepared from (see `PreviewCache::neg_origin`).
    origin: Arc<SourceImage>,
    key: NegCacheKey,
    dkey: (NegCacheKey, i32),
    neg_raw: Negative,
    neg: Negative,
    gpu_neg: Option<Arc<gpu::NegData>>,
}

/// The GPU mode's 1024 px CPU copy: output pixels for the readout, their
/// histogram, and the clipping overlay when it is being shown.
struct HistCopy {
    px: Vec<[f32; 3]>,
    w: usize,
    h: usize,
    hist: [[u32; 256]; 3],
    clip: Option<egui::ColorImage>,
}

pub(in crate::app) struct PreviewCache {
    pub(super) neg: Option<Negative>,
    neg_small: Option<Arc<Negative>>,
    neg_key: Option<NegCacheKey>,
    neg_raw: Option<Negative>,
    denoise_key: Option<(NegCacheKey, i32)>,
    src_low: Option<(Arc<SourceImage>, Arc<SourceImage>)>,
    /// The auto base of the editor source it was computed from, so an
    /// unconverted frame doesn't re-estimate it on every preview update.
    own_base: Option<(Arc<SourceImage>, [f32; 3])>,
    neg_pre: Option<(NegCacheKey, Negative)>,
    pub(super) tex: Option<egui::TextureHandle>,
    pub(super) size: Option<[usize; 2]>,
    pub(super) gpu_neg: Option<Arc<gpu::NegData>>,
    pub(super) gpu_view: Option<Arc<gpu::ViewData>>,
    pub(super) gpu_before: Option<Arc<gpu::ViewData>>,
    local_key: Option<(NegCacheKey, i32, Vec<BurnStroke>)>,
    gpu_local: Option<Arc<gpu::LocalData>>,
    pub(super) spot_map: Option<SpotMap>,
    pub(super) burn_tex: Option<egui::TextureHandle>,
    pub(super) clip_tex: Option<egui::TextureHandle>,
    pub(super) before_tex: Option<egui::TextureHandle>,
    pub(super) px: Vec<[f32; 3]>,
    pub(super) px_size: [usize; 2],
    pub(super) hist: [[u32; 256]; 3],
    pub(super) hist_frozen: bool,
    pub(super) curves: Vec<[f32; 4]>,
    pub(super) dirty: bool,
    /// A full-size negative being rebuilt on the pool; its [`Built`] lands in
    /// `neg_ready`.
    neg_job: Option<Receiver<Built>>,
    /// A finished pool rebuild, installed by [`Self::ensure_negative`] if its
    /// key is still current.
    neg_ready: Option<Built>,
    /// The last rebuild crashed: build synchronously until one succeeds.
    neg_job_failed: bool,
    /// The editor image the installed negative was prepared from (for the
    /// low-res drag copy, the image it was shrunk from). A rebuild runs on
    /// the pool only for the same image: another image (a new frame, a
    /// reloaded source) is prepared at once, never shown with a stale one.
    neg_origin: Option<Arc<SourceImage>>,
    /// The GPU mode's 1024 px copy being rendered on the pool for the
    /// histogram, readout and clipping overlay.
    hist_job: Option<Receiver<HistCopy>>,
    /// Settings changed while a copy was rendering: render again when it lands.
    hist_again: bool,
}

impl Default for PreviewCache {
    fn default() -> Self {
        Self {
            neg: None,
            neg_small: None,
            neg_key: None,
            neg_raw: None,
            denoise_key: None,
            src_low: None,
            own_base: None,
            neg_pre: None,
            tex: None,
            size: None,
            gpu_neg: None,
            gpu_view: None,
            gpu_before: None,
            local_key: None,
            gpu_local: None,
            spot_map: None,
            burn_tex: None,
            clip_tex: None,
            before_tex: None,
            px: Vec::new(),
            px_size: [0, 0],
            hist: [[0; 256]; 3],
            hist_frozen: false,
            curves: Vec::new(),
            dirty: true,
            neg_job: None,
            neg_ready: None,
            neg_job_failed: false,
            neg_origin: None,
            hist_job: None,
            hist_again: false,
        }
    }
}

fn set_texture(
    ctx: &egui::Context,
    slot: &mut Option<egui::TextureHandle>,
    name: &str,
    img: egui::ColorImage,
) {
    match slot {
        Some(t) => t.set(img, egui::TextureOptions::LINEAR),
        None => *slot = Some(ctx.load_texture(name, img, egui::TextureOptions::LINEAR)),
    }
}
