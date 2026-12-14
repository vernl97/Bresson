use std::sync::Arc;
use std::sync::mpsc::{TryRecvError, channel};

use super::{
    Built, HistCopy, NegCacheKey, PreviewEngine, PreviewRequest, PreviewUpdate, clip_overlay,
};
use crate::engine::decode::{self, SourceImage};
use crate::engine::pipeline::{self, Negative, Renderer};
use crate::engine::settings::{OutputSpace, Settings};
use crate::session::gpu_data::{LocalData, NegData, ViewData};
use crate::session::jobs::Jobs;
use crate::session::types::RenderedImage;

impl PreviewEngine {
    pub fn invalidate(&mut self) {
        self.neg_key = None;
        self.dirty = true;
        self.epoch = self.epoch.wrapping_add(1);
    }

    /// Take the pool's finished work: a rebuilt negative, and the GPU mode's
    /// CPU copy for the histogram, readout and clipping overlay. Both keep
    /// showing the previously installed state until they land. A landed
    /// copy's clipping overlay is reported through `out.clip`.
    pub fn poll_jobs(&mut self, out: &mut PreviewUpdate) {
        if let Some(rx) = &self.neg_job {
            match rx.try_recv() {
                Ok(b) => {
                    self.neg_ready = Some(b);
                    self.neg_job = None;
                    self.dirty = true;
                    self.epoch = self.epoch.wrapping_add(1);
                }
                Err(TryRecvError::Disconnected) => {
                    self.neg_job = None;
                    self.neg_job_failed = true;
                    self.dirty = true;
                    self.epoch = self.epoch.wrapping_add(1);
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
                    out.clip = Some(c.clip);
                    self.hist_job = None;
                    if self.hist_again {
                        self.hist_again = false;
                        self.dirty = true;
                    }
                    self.epoch = self.epoch.wrapping_add(1);
                }
                Err(TryRecvError::Disconnected) => {
                    self.hist_job = None;
                    self.dirty = true;
                    self.epoch = self.epoch.wrapping_add(1);
                }
                Err(TryRecvError::Empty) => {}
            }
        }
    }

    pub fn prep_source(&mut self, src: &Arc<SourceImage>, low: bool) -> Arc<SourceImage> {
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
    /// are still built here so the editor never starts blank. Whenever the
    /// heal spot map or the dodge & burn overlay is invalidated by a new
    /// negative, the matching flag is set on `out` for the caller to drop
    /// its copy.
    #[allow(clippy::too_many_arguments)]
    pub fn ensure_negative(
        &mut self,
        prep_src: &Arc<SourceImage>,
        s: &Settings,
        base: [f32; 3],
        low: bool,
        gpu: bool,
        jobs: &Jobs,
        out: &mut PreviewUpdate,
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
            out.clear_spot_map = true;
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
                        let gpu_neg = gpu.then(|| NegData::new(&neg));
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
                    self.gpu_neg = gpu.then(|| NegData::new(&neg));
                    self.neg = Some(neg);
                    self.denoise_key = Some(dkey.clone());
                    out.clear_spot_map = true;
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
            self.gpu_local = gpu.then(|| LocalData::new(neg)).flatten();
            self.local_key = Some(lkey);
            out.clear_burn_overlay = true;
        }
    }

    /// (Re)render the preview if needed. With GPU rendering the full-size
    /// preview is drawn from `gpu_view`/`gpu_before` on every frame, and the
    /// CPU only renders a 1024 px copy for the histogram, readout and
    /// clipping view; without it the CPU renders the preview itself (from
    /// the 1024 px copy while a slider is dragged) and returns it in the
    /// update. Rebuilding the negative and that 1024 px copy run on the
    /// pool, each keeping the previously installed state meanwhile.
    pub fn update(&mut self, req: PreviewRequest<'_>, jobs: &Jobs) -> PreviewUpdate {
        let mut out = PreviewUpdate::default();
        let src = req.src;
        let s = req.settings;
        let frame = req.frame;
        self.poll_jobs(&mut out);
        if !self.dirty && self.size.is_some() {
            return out;
        }
        // `auto_base` costs ~18 ms on the editor source and depends only on its
        // pixels, so an unconverted frame reuses its estimate across preview
        // updates instead of recomputing it on every slider change.
        let (analysis_base, roll_base) = (
            frame.sc.analysis.as_ref().map(|a| a.base),
            frame
                .is_roll()
                .then(|| frame.sc.roll.as_ref().unwrap().base),
        );
        let base = match analysis_base {
            Some(a) => a,
            None => {
                let settings = &frame.sc.settings;
                pipeline::resolve_base_with(settings, roll_base, || {
                    if let Some((_, base)) = self
                        .own_base
                        .as_ref()
                        .filter(|(from, _)| Arc::ptr_eq(from, src))
                    {
                        return *base;
                    }
                    let base = pipeline::auto_base(src, settings);
                    self.own_base = Some((src.clone(), base));
                    base
                })
            }
        };
        // Dragging the angle re-straightens on every frame, so do it on a
        // small copy and redo it at full size once the drag ends.
        let low = req.dragging && req.cropping && s.flat_field.is_none() && src.long_edge() > 1100;
        let prep_src = self.prep_source(src, low);
        self.ensure_negative(&prep_src, s, base, low, req.gpu, jobs, &mut out);

        let full = self.neg.as_ref().unwrap();
        let small = self.neg_small.as_ref().unwrap().clone();
        let use_small = !req.gpu && req.dragging && full.width.max(full.height) > 1100;
        let cpu_neg = if req.gpu || use_small { &small } else { full };

        // Before shows the frame without its slider edits, not the negative.
        let render_s = if req.before {
            req.baseline.unwrap_or(s)
        } else {
            s
        };
        let origins =
            pipeline::levels_for(render_s, frame.sc.analysis.as_ref(), frame.sc.roll.as_ref());
        let mp = (src.info.full_width * src.info.full_height) as f32 / 1e6;
        let mut r =
            Renderer::new(render_s, origins.as_ref(), OutputSpace::Srgb).with_megapixels(mp);
        if req.before {
            r = r.without_local();
        }
        let full_long = src.info.full_width.max(src.info.full_height).max(1) as f32;
        let crop_frac = 1.0 - (s.crop[0] + s.crop[2]).max(s.crop[1] + s.crop[3]) / 100.0;
        let scale = cpu_neg.width.max(cpu_neg.height) as f32 / (full_long * crop_frac.max(0.1));

        // The GPU draws the preview, so while the angle is dragged the CPU
        // copy for histogram and readout is left as it was (and shown dimmed).
        let frozen = low && req.gpu && !self.px.is_empty();
        self.hist_frozen = frozen;
        let cropping = req.cropping;
        let px = if frozen {
            Vec::new()
        } else {
            self.curves = r.curve_lut().map(|l| l.sample(96)).unwrap_or_default();
            if req.gpu {
                // The histogram, readout and clipping overlay need output
                // pixels even in GPU mode: render that 1024 px copy on the
                // pool and keep the installed one until it lands.
                let want_clip = req.clip_view.any() && !req.before && !cropping;
                if self.hist_job.is_some() {
                    self.hist_again = true;
                } else {
                    let (tx, rx) = channel();
                    let r = r.clone();
                    let neg = small.clone();
                    let scale = scale.min(1.0);
                    let (w, h) = (neg.width, neg.height);
                    jobs.spawn_detached(move || {
                        let px = r.render(&neg, scale);
                        let mut hist = [[0u32; 256]; 3];
                        for p in &px {
                            for c in 0..3 {
                                hist[c][(p[c].clamp(0.0, 1.0) * 255.0) as usize] += 1;
                            }
                        }
                        let clip = want_clip.then(|| clip_overlay(&px, w, h, req.clip_view));
                        let _ = tx.send(HistCopy {
                            px,
                            w,
                            h,
                            hist,
                            clip,
                        });
                    });
                    self.hist_job = Some(rx);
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
                self.hist = hist;
                px
            }
        };
        let (w, h) = (cpu_neg.width, cpu_neg.height);
        if req.gpu {
            let local = self.gpu_local.clone().filter(|_| !req.before);
            self.gpu_view = Some(ViewData::new(&r, local));
        } else {
            out.preview = Some(RenderedImage::from_linear_rgb(&px, w, h));
        }
        if req.clip_view.any() && !req.before && !cropping {
            // In GPU mode the copy this would mark is on the pool: keep the
            // installed overlay until it lands.
            if !px.is_empty() {
                out.clip = Some(Some(clip_overlay(&px, w, h, req.clip_view)));
            }
        } else {
            out.clip = Some(None);
        }
        self.gpu_before = None;
        if req.split && !req.before && !cropping {
            let b = req.baseline.unwrap_or(s);
            let b_levels =
                pipeline::levels_for(b, frame.sc.analysis.as_ref(), frame.sc.roll.as_ref());
            let before = Renderer::new(b, b_levels.as_ref(), OutputSpace::Srgb)
                .with_megapixels(mp)
                .without_local();
            if req.gpu {
                self.gpu_before = Some(ViewData::new(&before, None));
            } else {
                out.before = Some(RenderedImage::from_linear_rgb(
                    &before.render(cpu_neg, scale.min(1.0)),
                    w,
                    h,
                ));
            }
        } else {
            out.clear_before = true;
        }
        self.size = Some([full.width, full.height]);
        // In GPU mode `px` belongs to the pool's copy: leave the installed one
        // until `poll_jobs` takes the new one.
        if !frozen && !req.gpu {
            self.px = px;
            self.px_size = [w, h];
        }
        self.dirty = use_small || low;
        self.epoch = self.epoch.wrapping_add(1);
        out
    }
}
