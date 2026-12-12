//! Cached negative density, GPU textures, CPU fallback textures, and histogram
//! state for the single-frame editor.

use std::sync::Arc;
use std::sync::mpsc::{Receiver, TryRecvError, channel};

use eframe::egui::{self, Color32};

use super::heal::SpotMap;
use crate::app::jobs::Jobs;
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

impl PreviewCache {
    pub(super) fn invalidate(&mut self) {
        self.neg_key = None;
        self.dirty = true;
    }

    /// Take the pool's finished work: a rebuilt negative, and the GPU mode's
    /// CPU copy for the histogram, readout and clipping overlay. Both keep
    /// showing the previously installed state until they land.
    fn poll_jobs(&mut self, ctx: &egui::Context) {
        if let Some(rx) = &self.neg_job {
            match rx.try_recv() {
                Ok(b) => {
                    self.neg_ready = Some(b);
                    self.neg_job = None;
                    self.dirty = true;
                }
                Err(TryRecvError::Disconnected) => {
                    self.neg_job = None;
                    self.neg_job_failed = true;
                    self.dirty = true;
                }
                Err(TryRecvError::Empty) => {}
            }
        }
        if let Some(rx) = &self.hist_job {
            match rx.try_recv() {
                Ok(c) => {
                    self.px = c.px;
                    self.px_size = [c.w, c.h];
                    self.hist = c.hist;
                    match c.clip {
                        Some(img) => {
                            set_texture(ctx, &mut self.clip_tex, "editor-clipping", img);
                        }
                        None => self.clip_tex = None,
                    }
                    self.hist_job = None;
                    if self.hist_again {
                        self.hist_again = false;
                        self.dirty = true;
                    }
                }
                Err(TryRecvError::Disconnected) => {
                    self.hist_job = None;
                    self.dirty = true;
                }
                Err(TryRecvError::Empty) => {}
            }
        }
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

    /// Make the installed negative match `s`. Once a negative is installed,
    /// a non-drag rebuild runs on the pool and the previous negative keeps
    /// being shown meanwhile; the first negative and the low-res drag path
    /// are still built here so the editor never starts blank.
    fn ensure_negative(
        &mut self,
        prep_src: &Arc<SourceImage>,
        s: &Settings,
        base: [f32; 3],
        low: bool,
        gpu: bool,
        jobs: &Jobs,
    ) {
        let key = NegCacheKey::from_settings(s, base, low);
        let denoise_tenths = (s.chroma_denoise * 10.0).round() as i32;
        let dkey = (key.clone(), denoise_tenths);
        let origin = self
            .src_low
            .as_ref()
            .filter(|(_, small)| Arc::ptr_eq(small, prep_src))
            .map_or_else(|| prep_src.clone(), |(from, _)| from.clone());
        let same_image = self
            .neg_origin
            .as_ref()
            .is_some_and(|o| Arc::ptr_eq(o, &origin));
        // A rebuild of this image for the current settings replaces the
        // installed negative; one for older settings or another image is dropped.
        if let Some(b) = self
            .neg_ready
            .take()
            .filter(|b| b.dkey == dkey && Arc::ptr_eq(&b.origin, &origin))
        {
            self.neg_origin = Some(b.origin);
            self.neg_raw = Some(b.neg_raw);
            self.neg_key = Some(b.key);
            self.neg = Some(b.neg);
            self.denoise_key = Some(b.dkey);
            self.gpu_neg = b.gpu_neg;
            self.neg_pre = None;
            self.spot_map = None;
            self.local_key = None;
        }
        if self.neg_key.as_ref() != Some(&key)
            || self.denoise_key.as_ref() != Some(&dkey)
            || self.neg.is_none()
        {
            if !low && same_image && self.neg.is_some() && !self.neg_job_failed {
                // One job in flight at a time: when older settings land they
                // are dropped and the next update spawns for the latest ones,
                // which debounces the burst of slider changes.
                if self.neg_job.is_none() {
                    let (tx, rx) = channel();
                    let prep_src = prep_src.clone();
                    let s = s.clone();
                    let built_key = key.clone();
                    let built_dkey = dkey.clone();
                    let built_origin = origin.clone();
                    jobs.spawn_detached(move || {
                        let neg_raw = pipeline::prepare_density(&prep_src, &s, base);
                        let mut neg = neg_raw.clone();
                        pipeline::denoise_chroma(&mut neg, &prep_src, &s);
                        let gpu_neg = gpu.then(|| gpu::NegData::new(&neg));
                        let _ = tx.send(Built {
                            origin: built_origin,
                            key: built_key,
                            dkey: built_dkey,
                            neg_raw,
                            neg,
                            gpu_neg,
                        });
                    });
                    self.neg_job = Some(rx);
                }
            } else {
                self.neg_job_failed = false;
                if !same_image {
                    // `invalidate` cleared `neg_key`; a new image must not
                    // reuse the previous one's density or its straightening.
                    self.neg_key = None;
                    self.neg_pre = None;
                }
                self.neg_origin = Some(origin.clone());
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
                if self.denoise_key.as_ref() != Some(&dkey) || self.neg.is_none() {
                    let mut neg = self.neg_raw.clone().unwrap();
                    pipeline::denoise_chroma(&mut neg, prep_src, s);
                    self.gpu_neg = gpu.then(|| gpu::NegData::new(&neg));
                    self.neg = Some(neg);
                    self.denoise_key = Some(dkey.clone());
                    self.spot_map = None;
                    self.local_key = None;
                }
            }
        }
        // Dodge & burn: only the map is made again, so a stroke shows as it is
        // painted. Keyed on the installed negative, so a pending rebuild does
        // not re-attach the map every frame.
        let installed = self.denoise_key.clone().unwrap();
        let lkey = (installed.0, installed.1, s.burn.clone());
        if self.local_key.as_ref() != Some(&lkey) || self.neg_small.is_none() {
            let neg = self.neg.as_mut().unwrap();
            pipeline::attach_local(neg, prep_src, s);
            self.neg_small = Some(Arc::new(neg.downscaled(1024)));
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
    /// is dragged). Rebuilding the negative and that 1024 px copy run on the
    /// pool, each keeping the previously installed state on screen meanwhile.
    pub(super) fn update_preview(&mut self, ctx: &egui::Context, i: usize, dragging: bool) {
        let Some(src) = self.editor.src().cloned() else {
            return;
        };
        self.editor.preview.poll_jobs(ctx);
        if !self.editor.preview.dirty && self.editor.preview.size.is_some() {
            return;
        }
        let s = self.preview_settings(i);
        let base_s =
            (self.editor.before || self.editor.split).then(|| self.baseline_settings(i, &s));
        // `auto_base` costs ~18 ms on the editor source and depends only on its
        // pixels, so an unconverted frame reuses its estimate across preview
        // updates instead of recomputing it on every slider change.
        let (analysis_base, roll_base) = {
            let f = &self.frames[i];
            (
                f.sc.analysis.as_ref().map(|a| a.base),
                f.is_roll().then(|| f.sc.roll.as_ref().unwrap().base),
            )
        };
        let base = match analysis_base {
            Some(a) => a,
            None => {
                let settings = &self.frames[i].sc.settings;
                let cache = &mut self.editor.preview.own_base;
                pipeline::resolve_base_with(settings, roll_base, || {
                    if let Some((_, base)) =
                        cache.as_ref().filter(|(from, _)| Arc::ptr_eq(from, &src))
                    {
                        return *base;
                    }
                    let base = pipeline::auto_base(&src, settings);
                    *cache = Some((src.clone(), base));
                    base
                })
            }
        };
        let f = &self.frames[i];
        // Dragging the angle re-straightens on every frame, so do it on a
        // small copy and redo it at full size once the drag ends.
        let low = dragging
            && self.editor.crop().is_some()
            && s.flat_field.is_none()
            && src.long_edge() > 1100;
        let prep_src = self.editor.preview.prep_source(&src, low);
        self.editor
            .preview
            .ensure_negative(&prep_src, &s, base, low, self.gpu, &self.jobs);

        let full = self.editor.preview.neg.as_ref().unwrap();
        let small = self.editor.preview.neg_small.as_ref().unwrap().clone();
        let use_small = !self.gpu && dragging && full.width.max(full.height) > 1100;
        let cpu_neg = if self.gpu || use_small { &small } else { full };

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
        let cropping = self.editor.crop().is_some();
        let px = if frozen {
            Vec::new()
        } else {
            self.editor.preview.curves = r.curve_lut().map(|l| l.sample(96)).unwrap_or_default();
            if self.gpu {
                // The histogram, readout and clipping overlay need output
                // pixels even in GPU mode: render that 1024 px copy on the
                // pool and keep the installed one until it lands.
                let want_clip = self.editor.clip_view && !self.editor.before && !cropping;
                if self.editor.preview.hist_job.is_some() {
                    self.editor.preview.hist_again = true;
                } else {
                    let (tx, rx) = channel();
                    let r = r.clone();
                    let neg = small.clone();
                    let scale = scale.min(1.0);
                    let (w, h) = (neg.width, neg.height);
                    self.jobs.spawn_detached(move || {
                        let px = r.render(&neg, scale);
                        let mut hist = [[0u32; 256]; 3];
                        for p in &px {
                            for c in 0..3 {
                                hist[c][(p[c].clamp(0.0, 1.0) * 255.0) as usize] += 1;
                            }
                        }
                        let clip = want_clip.then(|| clip_image(&px, w, h));
                        let _ = tx.send(HistCopy {
                            px,
                            w,
                            h,
                            hist,
                            clip,
                        });
                    });
                    self.editor.preview.hist_job = Some(rx);
                }
                Vec::new()
            } else {
                let px = r.render(cpu_neg, scale.min(1.0));
                let mut hist = [[0u32; 256]; 3];
                for p in px.iter().step_by(3) {
                    for c in 0..3 {
                        hist[c][(p[c].clamp(0.0, 1.0) * 255.0) as usize] += 1;
                    }
                }
                self.editor.preview.hist = hist;
                px
            }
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
        if self.editor.clip_view && !self.editor.before && !cropping {
            // In GPU mode the copy this would mark is on the pool: keep the
            // installed overlay until it lands.
            if !px.is_empty() {
                let img = clip_image(&px, w, h);
                set_texture(
                    ctx,
                    &mut self.editor.preview.clip_tex,
                    "editor-clipping",
                    img,
                );
            }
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
        // In GPU mode `px` belongs to the pool's copy: leave the installed one
        // until `poll_jobs` takes the new one.
        if !frozen && !self.gpu {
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

#[cfg(test)]
mod tests {
    use std::sync::Arc;
    use std::time::{Duration, Instant};

    use eframe::egui;

    use super::PreviewCache;
    use crate::app::jobs::Jobs;
    use crate::engine::decode::SourceImage;
    use crate::engine::pipeline;
    use crate::engine::settings::Settings;

    /// A deterministic 64x48 source; `seed` picks different pixels.
    fn source(seed: usize) -> Arc<SourceImage> {
        let (width, height) = (64, 48);
        let data = (0..width * height)
            .map(|i| {
                let t = ((i * 7 + seed * 13) % 97) as f32 / 97.0;
                [
                    0.05 + t * 0.8,
                    0.05 + (t * 3.0).fract() * 0.8,
                    0.05 + (t * 7.0).fract() * 0.8,
                ]
            })
            .collect();
        Arc::new(SourceImage {
            width,
            height,
            data,
            to_melissa: [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]],
            as_shot_wb: [1.0; 3],
            is_raw: false,
            info: Default::default(),
        })
    }

    /// The density `ensure_negative` must install for `src` with `s` (the
    /// dodge & burn map is ignored).
    fn expected(src: &SourceImage, s: &Settings, base: [f32; 3]) -> Vec<[f32; 3]> {
        let mut neg = pipeline::prepare_density(src, s, base);
        pipeline::denoise_chroma(&mut neg, src, s);
        neg.data
    }

    /// Poll like the app does until the in-flight rebuild lands.
    fn wait(cache: &mut PreviewCache, ctx: &egui::Context) {
        let start = Instant::now();
        while start.elapsed() < Duration::from_secs(5) {
            cache.poll_jobs(ctx);
            if cache.neg_ready.is_some() || cache.neg_job.is_none() {
                return;
            }
            std::thread::sleep(Duration::from_millis(5));
        }
        panic!("the pool did not finish the negative rebuild in time");
    }

    fn installed(cache: &PreviewCache) -> Vec<[f32; 3]> {
        cache
            .neg
            .as_ref()
            .expect("a negative is installed")
            .data
            .clone()
    }

    #[test]
    fn first_negative_is_built_at_once() {
        let ctx = egui::Context::default();
        let jobs = Jobs::new(ctx.clone());
        let a = source(1);
        let s = Settings::default();
        let base = [0.9, 0.7, 0.5];
        let gpu = false;

        let mut cache = PreviewCache::default();
        cache.ensure_negative(&a, &s, base, false, gpu, &jobs);
        assert_eq!(installed(&cache), expected(&a, &s, base));
        assert!(cache.neg_job.is_none(), "the first negative is built here");
    }

    #[test]
    fn a_new_image_never_shows_the_previous_one() {
        let ctx = egui::Context::default();
        let jobs = Jobs::new(ctx.clone());
        let a = source(1);
        let b = source(2);
        let s = Settings::default();
        let base = [0.9, 0.7, 0.5];
        let gpu = false;

        let mut cache = PreviewCache::default();
        cache.ensure_negative(&a, &s, base, false, gpu, &jobs);
        assert_eq!(installed(&cache), expected(&a, &s, base));

        cache.invalidate();
        cache.ensure_negative(&b, &s, base, false, gpu, &jobs);
        assert_eq!(installed(&cache), expected(&b, &s, base));
        assert!(cache.neg_job.is_none(), "a new image is prepared at once");
    }

    #[test]
    fn same_image_rebuilds_on_the_pool() {
        let ctx = egui::Context::default();
        let jobs = Jobs::new(ctx.clone());
        let a = source(1);
        let s = Settings::default();
        let base = [0.9, 0.7, 0.5];
        let gpu = false;

        let mut cache = PreviewCache::default();
        cache.ensure_negative(&a, &s, base, false, gpu, &jobs);

        let mut s2 = s.clone();
        s2.chroma_denoise += 40.0;
        cache.ensure_negative(&a, &s2, base, false, gpu, &jobs);
        assert_eq!(
            installed(&cache),
            expected(&a, &s, base),
            "the old negative is shown while the new one renders"
        );
        assert!(cache.neg_job.is_some(), "the rebuild runs on the pool");

        wait(&mut cache, &ctx);
        cache.ensure_negative(&a, &s2, base, false, gpu, &jobs);
        assert_eq!(installed(&cache), expected(&a, &s2, base));
    }

    #[test]
    fn stale_rebuild_is_dropped() {
        let ctx = egui::Context::default();
        let jobs = Jobs::new(ctx.clone());
        let a = source(1);
        let s = Settings::default();
        let base = [0.9, 0.7, 0.5];
        let gpu = false;

        let mut cache = PreviewCache::default();
        cache.ensure_negative(&a, &s, base, false, gpu, &jobs);

        let mut s2 = s.clone();
        s2.chroma_denoise += 40.0;
        let mut s3 = s.clone();
        s3.chroma_denoise += 20.0;
        cache.ensure_negative(&a, &s2, base, false, gpu, &jobs);
        assert!(cache.neg_job.is_some());
        cache.ensure_negative(&a, &s3, base, false, gpu, &jobs);
        assert!(
            cache.neg_job.is_some(),
            "a rebuild is already in flight: no second job"
        );
        assert!(cache.neg_ready.is_none());

        wait(&mut cache, &ctx);
        cache.ensure_negative(&a, &s3, base, false, gpu, &jobs);
        let want3 = expected(&a, &s3, base);
        let now = installed(&cache);
        if now != want3 {
            assert_eq!(
                now,
                expected(&a, &s, base),
                "the s2 rebuild must not be installed"
            );
            assert!(
                cache.neg_job.is_some(),
                "the latest settings spawn a rebuild"
            );
        }

        wait(&mut cache, &ctx);
        cache.ensure_negative(&a, &s3, base, false, gpu, &jobs);
        assert_eq!(installed(&cache), want3);
    }

    #[test]
    fn invalidate_on_same_settings_rebuilds() {
        let ctx = egui::Context::default();
        let jobs = Jobs::new(ctx.clone());
        let a = source(1);
        let s = Settings::default();
        let base = [0.9, 0.7, 0.5];
        let gpu = false;

        let mut cache = PreviewCache::default();
        cache.ensure_negative(&a, &s, base, false, gpu, &jobs);

        cache.invalidate();
        cache.ensure_negative(&a, &s, base, false, gpu, &jobs);
        assert_eq!(installed(&cache), expected(&a, &s, base));

        wait(&mut cache, &ctx);
        cache.ensure_negative(&a, &s, base, false, gpu, &jobs);
        assert_eq!(installed(&cache), expected(&a, &s, base));
    }
}
