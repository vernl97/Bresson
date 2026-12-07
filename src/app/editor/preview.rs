//! Cached negative density, GPU textures, CPU fallback textures, and histogram
//! state for the single-frame editor.

use std::sync::Arc;

use eframe::egui::{self, Color32};

use super::heal::SpotMap;
use crate::app::{NlpApp, gpu, to_color_image};
use crate::engine::decode::{self, SourceImage};
use crate::engine::pipeline::{self, Negative, Renderer};
use crate::engine::settings::{AnalysisKey, BurnStroke, HealSpot, OutputSpace, Settings};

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

pub(in crate::app) struct PreviewCache {
    pub(super) neg: Option<Negative>,
    neg_small: Option<Negative>,
    neg_key: Option<NegCacheKey>,
    neg_raw: Option<Negative>,
    denoise_key: Option<(NegCacheKey, i32)>,
    src_low: Option<(Arc<SourceImage>, Arc<SourceImage>)>,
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
        }
    }
}

impl PreviewCache {
    pub(super) fn invalidate(&mut self) {
        self.neg_key = None;
        self.dirty = true;
    }

    fn prep_source(&mut self, src: &Arc<SourceImage>, low: bool) -> Arc<SourceImage> {
        if !low {
            return src.clone();
        }
        if !self
            .src_low
            .as_ref()
            .is_some_and(|(from, _)| Arc::ptr_eq(from, src))
        {
            let (data, width, height) = decode::downscale(&src.data, src.width, src.height, 1024);
            let small = SourceImage {
                width,
                height,
                data,
                ..(**src).clone()
            };
            self.src_low = Some((src.clone(), Arc::new(small)));
        }
        self.src_low.as_ref().unwrap().1.clone()
    }

    fn ensure_negative(
        &mut self,
        prep_src: &SourceImage,
        s: &Settings,
        base: [f32; 3],
        low: bool,
        gpu: bool,
    ) {
        let key = NegCacheKey::from_settings(s, base, low);
        if self.neg_key.as_ref() != Some(&key) || self.neg_raw.is_none() {
            let neg = if low {
                let pre_key = NegCacheKey {
                    straighten: 0,
                    ..key.clone()
                };
                if self.neg_pre.as_ref().map(|(k, _)| k) != Some(&pre_key) {
                    let mut flat = s.clone();
                    flat.straighten = 0.0;
                    let n = pipeline::prepare_density(prep_src, &flat, base);
                    self.neg_pre = Some((pre_key, n));
                }
                let pre = &self.neg_pre.as_ref().unwrap().1;
                let (data, width, height) =
                    decode::straighten(&pre.data, pre.width, pre.height, s.straighten);
                Negative::new(width, height, data)
            } else {
                self.neg_pre = None;
                pipeline::prepare_density(prep_src, s, base)
            };
            self.neg_raw = Some(neg);
            self.neg_key = Some(key.clone());
            self.denoise_key = None;
        }
        let denoise_tenths = (s.chroma_denoise * 10.0).round() as i32;
        let dkey = (key, denoise_tenths);
        if self.denoise_key.as_ref() != Some(&dkey) || self.neg.is_none() {
            let mut neg = self.neg_raw.clone().unwrap();
            pipeline::denoise_chroma(&mut neg, prep_src, s);
            self.gpu_neg = gpu.then(|| gpu::NegData::new(&neg));
            self.neg = Some(neg);
            self.denoise_key = Some(dkey.clone());
            self.spot_map = None;
            self.local_key = None;
        }
        // Dodge & burn: only the map is made again, so a stroke shows as it is painted.
        let lkey = (dkey.0, dkey.1, s.burn.clone());
        if self.local_key.as_ref() != Some(&lkey) || self.neg_small.is_none() {
            let neg = self.neg.as_mut().unwrap();
            pipeline::attach_local(neg, prep_src, s);
            self.neg_small = Some(neg.downscaled(1024));
            self.gpu_local = gpu.then(|| gpu::LocalData::new(neg)).flatten();
            self.local_key = Some(lkey);
            self.burn_tex = None;
        }
    }
}

impl NlpApp {
    /// (Re)render the preview if needed. With wgpu the full-size preview is
    /// drawn by the GPU on every frame, and the CPU only renders a 1024 px
    /// copy for the histogram, readout and clipping view; without it the
    /// CPU renders the preview itself (from the 1024 px copy while a slider
    /// is dragged).
    pub(super) fn update_preview(&mut self, ctx: &egui::Context, i: usize, dragging: bool) {
        let Some(src) = self.editor.src().cloned() else {
            return;
        };
        if !self.editor.preview.dirty && self.editor.preview.size.is_some() {
            return;
        }
        let s = self.preview_settings(i);
        let base_s =
            (self.editor.before || self.editor.split).then(|| self.baseline_settings(i, &s));
        let f = &self.frames[i];
        let base = f.base_for(&src);
        // Dragging the angle re-straightens on every frame, so do it on a
        // small copy and redo it at full size once the drag ends.
        let low = dragging
            && self.editor.crop().is_some()
            && s.flat_field.is_none()
            && src.long_edge() > 1100;
        let prep_src = self.editor.preview.prep_source(&src, low);
        self.editor
            .preview
            .ensure_negative(&prep_src, &s, base, low, self.gpu);

        let full = self.editor.preview.neg.as_ref().unwrap();
        let small = self.editor.preview.neg_small.as_ref().unwrap();
        let use_small = !self.gpu && dragging && full.width.max(full.height) > 1100;
        let cpu_neg = if self.gpu || use_small { small } else { full };

        // Before shows the frame without its slider edits, not the negative.
        let render_s = if self.editor.before {
            base_s.as_ref().unwrap_or(&s)
        } else {
            &s
        };
        let origins = pipeline::levels_for(render_s, f.sc.analysis.as_ref(), f.sc.roll.as_ref());
        let mp = (src.info.full_width * src.info.full_height) as f32 / 1e6;
        let mut r =
            Renderer::new(render_s, origins.as_ref(), OutputSpace::Srgb).with_megapixels(mp);
        if self.editor.before {
            r = r.without_local();
        }
        let full_long = src.info.full_width.max(src.info.full_height).max(1) as f32;
        let crop_frac = 1.0 - (s.crop[0] + s.crop[2]).max(s.crop[1] + s.crop[3]) / 100.0;
        let scale = cpu_neg.width.max(cpu_neg.height) as f32 / (full_long * crop_frac.max(0.1));

        // The GPU draws the preview, so while the angle is dragged the CPU
        // copy for histogram and readout is left as it was (and shown dimmed).
        let frozen = low && self.gpu && !self.editor.preview.px.is_empty();
        self.editor.preview.hist_frozen = frozen;
        let px = if frozen {
            Vec::new()
        } else {
            let px = r.render(cpu_neg, scale.min(1.0));
            let mut hist = [[0u32; 256]; 3];
            let step = if self.gpu { 1 } else { 3 };
            for p in px.iter().step_by(step) {
                for c in 0..3 {
                    hist[c][(p[c].clamp(0.0, 1.0) * 255.0) as usize] += 1;
                }
            }
            self.editor.preview.hist = hist;
            self.editor.preview.curves = r.curve_lut().map(|l| l.sample(96)).unwrap_or_default();
            px
        };
        let (w, h) = (cpu_neg.width, cpu_neg.height);
        if self.gpu {
            let local = self
                .editor
                .preview
                .gpu_local
                .clone()
                .filter(|_| !self.editor.before);
            self.editor.preview.gpu_view = Some(gpu::ViewData::new(&r, local));
            self.editor.preview.tex = None;
        } else {
            set_texture(
                ctx,
                &mut self.editor.preview.tex,
                "editor-preview",
                to_color_image(&px, w, h),
            );
        }
        let cropping = self.editor.crop().is_some();
        if self.editor.clip_view && !self.editor.before && !cropping {
            let img = clip_image(&px, w, h);
            set_texture(
                ctx,
                &mut self.editor.preview.clip_tex,
                "editor-clipping",
                img,
            );
        } else {
            self.editor.preview.clip_tex = None;
        }
        self.editor.preview.gpu_before = None;
        self.editor.preview.before_tex = None;
        if self.editor.split && !self.editor.before && !cropping {
            let b = base_s.as_ref().unwrap_or(&s);
            let b_levels = pipeline::levels_for(b, f.sc.analysis.as_ref(), f.sc.roll.as_ref());
            let before = Renderer::new(b, b_levels.as_ref(), OutputSpace::Srgb)
                .with_megapixels(mp)
                .without_local();
            if self.gpu {
                self.editor.preview.gpu_before = Some(gpu::ViewData::new(&before, None));
            } else {
                let img = to_color_image(&before.render(cpu_neg, scale.min(1.0)), w, h);
                set_texture(
                    ctx,
                    &mut self.editor.preview.before_tex,
                    "editor-before",
                    img,
                );
            }
        }
        self.editor.preview.size = Some([full.width, full.height]);
        if !frozen {
            self.editor.preview.px = px;
            self.editor.preview.px_size = [w, h];
        }
        self.editor.preview.dirty = use_small || low;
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

/// Overlay marking clipped pixels: red where a channel is blown, blue where
/// every channel is blocked.
fn clip_image(px: &[[f32; 3]], w: usize, h: usize) -> egui::ColorImage {
    let pixels = px
        .iter()
        .map(|p| {
            if p.iter().any(|v| *v >= 0.999) {
                Color32::from_rgb(255, 40, 40)
            } else if p.iter().all(|v| *v <= 0.002) {
                Color32::from_rgb(40, 110, 255)
            } else {
                Color32::TRANSPARENT
            }
        })
        .collect();
    egui::ColorImage::new([w, h], pixels)
}
