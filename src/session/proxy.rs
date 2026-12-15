//! Proxies and thumbnails: requesting them, converting the source and
//! feeding the per-frame render caches.

use super::Session;
use super::events::SessionEvent;
use super::jobs::{self, JobResult};
use super::types::{ConvertTicket, Frame, ProxyState, RenderedImage};
use crate::engine::decode::SourceImage;
use crate::engine::pipeline::{self, Renderer};
use crate::engine::settings::OutputSpace;

impl Session {
    /// What a conversion of frame `i` needs, with a new ticket that makes any
    /// conversion of it still running stale.
    pub fn convert_item(&mut self, i: usize, auto: bool) -> jobs::ConvertItem {
        static NEXT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(1);
        let id = NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        let f = &mut self.frames[i];
        f.convert_ticket = Some(ConvertTicket {
            id,
            crop: f.sc.settings.crop,
            straighten: f.sc.settings.straighten,
            auto,
        });
        jobs::ConvertItem {
            path: f.path.clone(),
            proxy: f.proxy(),
            settings: f.sc.settings.clone(),
            ticket: id,
            auto,
        }
    }

    /// Start proxy loads for the frames the grid shows first, then the rest in
    /// order, keeping only a few decodes in flight at once. Called every frame.
    pub fn pump_proxies(&mut self, visible: &[usize]) {
        self.ensure_work();
        let cap = jobs::proxy_concurrency();
        if self.work.proxy_loading >= cap || self.work.proxy_unloaded == 0 {
            return;
        }
        for &i in visible {
            if self.work.proxy_loading >= cap || self.work.proxy_unloaded == 0 {
                return;
            }
            if matches!(
                self.frames.get(i).map(|f| &f.proxy),
                Some(ProxyState::NotLoaded)
            ) {
                self.request_proxy(i);
            }
        }
        for i in 0..self.frames.len() {
            if self.work.proxy_loading >= cap || self.work.proxy_unloaded == 0 {
                return;
            }
            if visible.contains(&i) {
                continue;
            }
            if matches!(self.frames[i].proxy, ProxyState::NotLoaded) {
                self.request_proxy(i);
            }
        }
    }

    pub fn request_proxy(&mut self, i: usize) {
        if !matches!(self.frames[i].proxy, ProxyState::NotLoaded) {
            return;
        }
        self.transition_proxy(i, ProxyState::Loading);
        let path = self.frames[i].path.clone();
        self.jobs.spawn(move || {
            let result = jobs::load_proxy_and_thumb(&path).map_err(|e| format!("{e:#}"));
            JobResult::Proxy { path, result }
        });
    }

    /// Read the cached thumbnail source of a frame. These jobs are cheap, so
    /// they are queued ahead of the proxies and the grid fills in first.
    pub fn request_thumb(&self, i: usize) {
        let path = self.frames[i].path.clone();
        self.jobs.spawn(move || {
            let thumb = jobs::read_thumb(&path);
            JobResult::Thumb { path, thumb }
        });
    }

    fn pump_thumb_at(&mut self, i: usize, budget: &mut usize) {
        if *budget == 0 {
            return;
        }
        let Some(f) = self.frames.get(i) else {
            return;
        };
        let path = f.path.clone();
        if !self.thumbs_requested.insert(path.clone()) {
            return;
        }
        if self.frames[i].thumb_src.is_some() {
            return;
        }
        *budget -= 1;
        self.jobs.spawn(move || {
            let thumb = jobs::read_thumb(&path);
            JobResult::Thumb { path, thumb }
        });
    }

    /// Request cached grid thumbnails a bounded number per tick, visible
    /// frames first, so folder load does not flood the pool with one job per
    /// frame.
    pub fn pump_thumbs(&mut self, visible: &[usize]) {
        if self.frames.is_empty() || self.thumbs_requested.len() >= self.frames.len() {
            return;
        }
        const PER_TICK: usize = 32;
        let mut budget = PER_TICK;
        for &i in visible {
            if budget == 0 {
                return;
            }
            self.pump_thumb_at(i, &mut budget);
        }
        for i in 0..self.frames.len() {
            if budget == 0 {
                return;
            }
            if visible.contains(&i) {
                continue;
            }
            self.pump_thumb_at(i, &mut budget);
        }
    }

    /// Set the scan source of a frame without saved settings from its file
    /// (raw → digital camera, bitmap → TIF scan).
    pub fn auto_source(&mut self, i: usize, src: &SourceImage) {
        let mut invalidate = false;
        let mut thumb_changed = false;
        {
            let f = &mut self.frames[i];
            if !f.source_auto {
                return;
            }
            f.source_auto = false;
            let detected = pipeline::detect_source(src);
            if f.sc.settings.source != detected {
                f.sc.settings.source = detected;
                f.sc.settings.film_base = detected.default_film_base();
                thumb_changed = true;
                invalidate = self.editor_path.as_ref() == Some(&f.path);
            }
        }
        if thumb_changed {
            self.set_thumb_dirty(i);
        }
        if invalidate {
            self.push_event(SessionEvent::InvalidateEditor);
        }
    }

    /// Start rendering the dirty thumbnails on the pool, a few at a time.
    pub fn render_thumbs(&mut self) {
        const MAX_IN_FLIGHT: usize = 8;
        self.ensure_work();
        if self.work.thumb_rendering >= MAX_IN_FLIGHT || self.work.thumb_dirty == 0 {
            return;
        }
        let mut in_flight = self.work.thumb_rendering;
        let mut scheduled = 0;
        let mut neg_added = 0;
        let mut jobs = Vec::with_capacity(MAX_IN_FLIGHT);
        let mut cleared = Vec::with_capacity(MAX_IN_FLIGHT);
        for f in self.frames.iter_mut() {
            if in_flight >= MAX_IN_FLIGHT {
                break;
            }
            if !f.thumb_dirty || f.thumb_rendering {
                continue;
            }
            let Some(src) = &f.thumb_src else { continue };
            let base = f.base_for(src);
            f.thumb_dirty = false;
            f.thumb_rendering = true;
            if f.thumb_neg_ready && !f.thumb_neg_rendering {
                neg_added += 1;
            }
            f.thumb_neg_ready = false;
            cleared.push((f.path.clone(), f.thumb_neg_id.take()));
            jobs.push((
                f.path.clone(),
                src.clone(),
                f.sc.settings.clone(),
                f.sc.analysis.clone(),
                f.sc.roll.clone(),
                base,
            ));
            in_flight += 1;
            scheduled += 1;
        }
        self.work.thumb_dirty = self.work.thumb_dirty.saturating_sub(scheduled);
        self.work.thumb_rendering = in_flight;
        self.work.neg_pending += neg_added;
        for (path, id) in cleared {
            if let Some(id) = id {
                self.images.release(id);
            }
            self.push_event(SessionEvent::ClearNegativeThumb { path });
        }
        for (path, src, settings, analysis, roll, base) in jobs {
            self.jobs.spawn(move || {
                let neg = pipeline::prepare_negative(&src, &settings, base);
                let levels = pipeline::levels_for(&settings, analysis.as_ref(), roll.as_ref());
                let r = Renderer::new(&settings, levels.as_ref(), OutputSpace::Srgb);
                let px = r.render(&neg, 0.0);
                let image = RenderedImage::from_linear_rgb(&px, neg.width, neg.height);
                JobResult::ThumbRendered {
                    path,
                    negative: false,
                    image,
                }
            });
        }
    }

    /// Start rendering the negative thumbnails the grid needs on the pool.
    pub fn render_negative_thumbs(&mut self, negatives_shown: bool) {
        if !negatives_shown {
            return;
        }
        const MAX_IN_FLIGHT: usize = 8;
        self.ensure_work();
        if self.work.neg_rendering >= MAX_IN_FLIGHT || self.work.neg_pending == 0 {
            return;
        }
        let mut in_flight = self.work.neg_rendering;
        let mut scheduled = 0;
        let mut jobs = Vec::with_capacity(MAX_IN_FLIGHT);
        for f in self.frames.iter_mut() {
            if in_flight >= MAX_IN_FLIGHT {
                break;
            }
            if f.thumb_neg_ready || f.thumb_neg_rendering {
                continue;
            }
            let Some(src) = &f.thumb_src else { continue };
            let base = f.base_for(src);
            f.thumb_neg_rendering = true;
            jobs.push((f.path.clone(), src.clone(), f.sc.settings.clone(), base));
            in_flight += 1;
            scheduled += 1;
        }
        self.work.neg_pending = self.work.neg_pending.saturating_sub(scheduled);
        self.work.neg_rendering = in_flight;
        for (path, src, settings, base) in jobs {
            self.jobs.spawn(move || {
                let neg = pipeline::prepare_negative(&src, &settings, base);
                let px = Renderer::new(&settings, None, OutputSpace::Srgb).render(&neg, 0.0);
                let image = RenderedImage::from_linear_rgb(&px, neg.width, neg.height);
                JobResult::ThumbRendered {
                    path,
                    negative: true,
                    image,
                }
            });
        }
    }
}

/// Render a frame at thumbnail scale from a loaded source.
pub fn render_frame_preview(frame: &Frame, src: &SourceImage) -> RenderedImage {
    let s = &frame.sc.settings;
    let neg = pipeline::prepare_negative(src, s, frame.base_for(src));
    let levels = pipeline::levels_for(s, frame.sc.analysis.as_ref(), frame.sc.roll.as_ref());
    let r = Renderer::new(s, levels.as_ref(), OutputSpace::Srgb);
    RenderedImage::from_linear_rgb(&r.render(&neg, 0.0), neg.width, neg.height)
}

impl Session {
    /// The grid's quick-look image: the frame rendered from its loaded
    /// 1024 px proxy, or `None` while the proxy is still loading. The cost is
    /// the same as the desktop app's inline render, so a UI calls it only
    /// when its cached copy is stale (the frame or its settings changed).
    pub fn quicklook_image(&self, i: usize) -> Option<RenderedImage> {
        let f = self.frames.get(i)?;
        let src = f.proxy()?;
        Some(render_frame_preview(f, &src))
    }
}
