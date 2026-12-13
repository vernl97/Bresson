//! Proxies and thumbnails: requesting them, converting the source and
//! feeding the per-frame render caches.

use std::sync::Arc;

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
        let cap = jobs::proxy_concurrency();
        let mut loading = self
            .frames
            .iter()
            .filter(|f| matches!(f.proxy, ProxyState::Loading))
            .count();
        if loading >= cap {
            return;
        }
        let rest = (0..self.frames.len()).filter(|i| !visible.contains(i));
        let order: Vec<usize> = visible.iter().copied().chain(rest).collect();
        for i in order {
            if loading >= cap {
                break;
            }
            if matches!(
                self.frames.get(i).map(|f| &f.proxy),
                Some(ProxyState::NotLoaded)
            ) {
                self.request_proxy(i);
                loading += 1;
            }
        }
    }

    pub fn request_proxy(&mut self, i: usize) {
        let f = &mut self.frames[i];
        if !matches!(f.proxy, ProxyState::NotLoaded) {
            return;
        }
        f.proxy = ProxyState::Loading;
        let path = f.path.clone();
        self.jobs.spawn(move || {
            let result = jobs::load_proxy_and_thumb(&path)
                .map(|(p, t)| (Arc::new(p), t))
                .map_err(|e| format!("{e:#}"));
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

    /// Set the scan source of a frame without saved settings from its file
    /// (raw → digital camera, bitmap → TIF scan).
    pub fn auto_source(&mut self, i: usize, src: &SourceImage) {
        let mut invalidate = false;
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
                f.thumb_dirty = true;
                invalidate = self.editor_path.as_ref() == Some(&f.path);
            }
        }
        if invalidate {
            self.push_event(SessionEvent::InvalidateEditor);
        }
    }

    /// Start rendering the dirty thumbnails on the pool, a few at a time.
    pub fn render_thumbs(&mut self) {
        const MAX_IN_FLIGHT: usize = 8;
        let mut in_flight = self.frames.iter().filter(|f| f.thumb_rendering).count();
        let mut jobs = Vec::new();
        let mut cleared = Vec::new();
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
        }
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
        let mut in_flight = self.frames.iter().filter(|f| f.thumb_neg_rendering).count();
        let mut jobs = Vec::new();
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
        }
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
