//! Cached negative density, GPU data, CPU fallback pixels, and histogram
//! state for the single-frame editor.

use std::sync::Arc;
use std::sync::mpsc::Receiver;

use crate::engine::decode::SourceImage;
use crate::engine::pipeline::Negative;
use crate::engine::settings::{AnalysisKey, BurnStroke, HealSpot, Settings};
use crate::session::gpu_data::{LocalData, NegData, ViewData};
use crate::session::types::{Frame, RenderedImage, RgbaImage};

mod cache;
mod poll;
mod render;
#[cfg(test)]
mod tests;

use render::RenderCache;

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
    /// The editor image it was prepared from (see `PreviewEngine::neg_origin`).
    origin: Arc<SourceImage>,
    key: NegCacheKey,
    dkey: (NegCacheKey, i32),
    neg_raw: Negative,
    neg: Negative,
    gpu_neg: Option<Arc<NegData>>,
}

/// The GPU mode's 1024 px CPU copy: output pixels for the readout, their
/// histogram, and the clipping overlay when it is being shown.
struct HistCopy {
    px: Vec<[f32; 3]>,
    w: usize,
    h: usize,
    hist: [[u32; 256]; 3],
    clip: Option<RgbaImage>,
}

/// What one preview update produced for the caller to upload or clear.
///
/// `clip` is tri-state: `Some(Some(img))` uploads a new clipping overlay,
/// `Some(None)` clears it, and `None` leaves the installed overlay alone
/// (a pool copy is still rendering, or nothing changed).
#[derive(Default)]
pub struct PreviewUpdate {
    /// CPU-mode preview image; `None` in GPU mode (see `gpu_view`).
    pub preview: Option<RenderedImage>,
    /// CPU-mode split "before" image.
    pub before: Option<RenderedImage>,
    /// No split is showing: drop the before image and its GPU view.
    pub clear_before: bool,
    /// Clipping overlay to upload (`Some(Some(img))`), clear
    /// (`Some(None)`), or keep (`None`).
    pub clip: Option<Option<RgbaImage>>,
    /// The heal spot map was invalidated by a new negative: drop it.
    pub clear_spot_map: bool,
    /// The dodge & burn overlay was invalidated by a re-attached map.
    pub clear_burn_overlay: bool,
}

/// Which clipping overlays to mark on the preview.
#[derive(Clone, Copy, Default, PartialEq, Eq, Debug)]
pub struct ClipView {
    /// Mark blocked shadows in blue.
    pub shadows: bool,
    /// Mark blown highlights in red.
    pub highlights: bool,
}

impl ClipView {
    pub fn any(self) -> bool {
        self.shadows || self.highlights
    }
}

/// Everything [`PreviewEngine::update`] needs for one frame, supplied by
/// the caller so the engine stays free of display concerns.
pub struct PreviewRequest<'a> {
    /// The editor source image for the frame.
    pub src: &'a Arc<SourceImage>,
    /// The frame being edited (its sidecar carries analysis and roll data).
    pub frame: &'a Frame,
    /// Settings the preview renders with.
    pub settings: &'a Settings,
    /// The frame without its slider edits; only set while Before or Split
    /// is showing, `None` otherwise.
    pub baseline: Option<&'a Settings>,
    /// A slider is being dragged.
    pub dragging: bool,
    /// The crop tool is open, so geometry is live-straightened.
    pub cropping: bool,
    /// Show the baseline instead of the edited settings.
    pub before: bool,
    /// Show the baseline beside the edited preview.
    pub split: bool,
    /// Clipped pixels to mark on the preview.
    pub clip_view: ClipView,
    /// Draw the preview with GPU data instead of CPU pixels.
    pub gpu: bool,
}

/// Cached negative, GPU data, CPU pixels and histogram for one editor
/// frame. Texture handles are not kept here: the caller uploads the
/// images named in [`PreviewUpdate`] and the GPU data fields.
pub struct PreviewEngine {
    pub neg: Option<Negative>,
    neg_small: Option<Arc<Negative>>,
    neg_key: Option<NegCacheKey>,
    neg_raw: Option<Negative>,
    denoise_key: Option<(NegCacheKey, i32)>,
    src_low: Option<(Arc<SourceImage>, Arc<SourceImage>)>,
    /// The auto base of the editor source it was computed from, so an
    /// unconverted frame doesn't re-estimate it on every preview update.
    pub own_base: Option<(Arc<SourceImage>, [f32; 3])>,
    neg_pre: Option<(NegCacheKey, Negative)>,
    pub size: Option<[usize; 2]>,
    pub gpu_neg: Option<Arc<NegData>>,
    pub gpu_view: Option<Arc<ViewData>>,
    pub gpu_before: Option<Arc<ViewData>>,
    local_key: Option<(NegCacheKey, i32, Vec<BurnStroke>)>,
    gpu_local: Option<Arc<LocalData>>,
    pub px: Vec<[f32; 3]>,
    pub px_size: [usize; 2],
    pub hist: [[u32; 256]; 3],
    pub hist_frozen: bool,
    pub curves: Vec<[f32; 4]>,
    pub dirty: bool,
    /// A full-size negative being rebuilt on the pool; its [`Built`] lands in
    /// `neg_ready`.
    neg_job: Option<Receiver<Built>>,
    /// A finished pool rebuild, installed by [`PreviewEngine::ensure_negative`]
    /// if its key is still current.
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
    /// Bumped whenever the preview state exposed in `EditorSnapshot`
    /// (histogram, curves, size, GPU ids, frozen flag) may have changed.
    pub epoch: u64,
    /// Reusable prepared renderers (curve tables + look) keyed on the
    /// settings that feed them.
    render_cache: RenderCache,
}

impl Default for PreviewEngine {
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
            size: None,
            gpu_neg: None,
            gpu_view: None,
            gpu_before: None,
            local_key: None,
            gpu_local: None,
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
            epoch: 0,
            render_cache: RenderCache::default(),
        }
    }
}

/// Overlay marking clipped pixels: red where a channel is blown (when
/// `clip_view.highlights`), blue where every channel is blocked (when
/// `clip_view.shadows`), transparent elsewhere.
pub fn clip_overlay(px: &[[f32; 3]], w: usize, h: usize, clip_view: ClipView) -> RgbaImage {
    let mut rgba = Vec::with_capacity(px.len() * 4);
    for p in px {
        let pixel: [u8; 4] = if clip_view.highlights && p.iter().any(|v| *v >= 0.999) {
            [255, 40, 40, 255]
        } else if clip_view.shadows && p.iter().all(|v| *v <= 0.002) {
            [40, 110, 255, 255]
        } else {
            [0, 0, 0, 0]
        };
        rgba.extend_from_slice(&pixel);
    }
    RgbaImage::new(w, h, rgba)
}
