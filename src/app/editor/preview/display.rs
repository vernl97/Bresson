use std::sync::Arc;
use std::sync::mpsc::channel;

use eframe::egui::{self, Color32};

use super::{HistCopy, set_texture};
use crate::app::{NlpApp, gpu, to_color_image};
use crate::engine::pipeline::{self, Renderer};
use crate::engine::settings::OutputSpace;

impl NlpApp {
    /// (Re)render the preview if needed. With wgpu the full-size preview is
    /// drawn by the GPU on every frame, and the CPU only renders a 1024 px
    /// copy for the histogram, readout and clipping view; without it the
    /// CPU renders the preview itself (from the 1024 px copy while a slider
    /// is dragged). Rebuilding the negative and that 1024 px copy run on the
    /// pool, each keeping the previously installed state on screen meanwhile.
    pub(in crate::app::editor) fn update_preview(
        &mut self,
        ctx: &egui::Context,
        i: usize,
        dragging: bool,
    ) {
        let Some(src) = self.editor.src().cloned() else {
            return;
        };
        self.editor.preview.poll_jobs(ctx);
        if !self.editor.preview.dirty && self.editor.preview.size.is_some() {
            return;
        }
        let s = self.preview_settings(i);
        let base_s = (self.editor.before || self.editor.split)
            .then(|| self.session.baseline_settings(i, &s));
        // `auto_base` costs ~18 ms on the editor source and depends only on its
        // pixels, so an unconverted frame reuses its estimate across preview
        // updates instead of recomputing it on every slider change.
        let (analysis_base, roll_base) = {
            let f = &self.session.frames[i];
            (
                f.sc.analysis.as_ref().map(|a| a.base),
                f.is_roll().then(|| f.sc.roll.as_ref().unwrap().base),
            )
        };
        let base = match analysis_base {
            Some(a) => a,
            None => {
                let settings = &self.session.frames[i].sc.settings;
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
        let f = &self.session.frames[i];
        // Dragging the angle re-straightens on every frame, so do it on a
        // small copy and redo it at full size once the drag ends.
        let low = dragging
            && self.editor.crop().is_some()
            && s.flat_field.is_none()
            && src.long_edge() > 1100;
        let prep_src = self.editor.preview.prep_source(&src, low);
        self.editor
            .preview
            .ensure_negative(&prep_src, &s, base, low, self.gpu, &self.session.jobs);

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
                    self.session.jobs.spawn_detached(move || {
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
