use std::sync::Arc;
use std::sync::mpsc::{TryRecvError, channel};

use eframe::egui;

use super::{Built, NegCacheKey, PreviewCache, set_texture};
use crate::app::gpu;
use crate::engine::decode::{self, SourceImage};
use crate::engine::pipeline::{self, Negative};
use crate::engine::settings::Settings;
use crate::session::jobs::Jobs;

impl PreviewCache {
    pub(in crate::app::editor) fn invalidate(&mut self) {
        self.neg_key = None;
        self.dirty = true;
    }

    /// Take the pool's finished work: a rebuilt negative, and the GPU mode's
    /// CPU copy for the histogram, readout and clipping overlay. Both keep
    /// showing the previously installed state until they land.
    pub(super) fn poll_jobs(&mut self, ctx: &egui::Context) {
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

    pub(super) fn prep_source(&mut self, src: &Arc<SourceImage>, low: bool) -> Arc<SourceImage> {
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
    pub(super) fn ensure_negative(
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
