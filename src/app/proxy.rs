//! Proxies and thumbnails: requesting them, converting the source and
//! feeding the per-frame render caches.

use std::sync::Arc;

use eframe::egui;

use super::frame::{ConvertTicket, ProxyState};
use super::jobs::{self, JobResult};
use super::{NlpApp, folder, to_color_image};
use crate::engine::decode::SourceImage;
use crate::engine::pipeline::{self, Renderer};
use crate::engine::settings::OutputSpace;

impl NlpApp {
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
    pub(super) fn pump_proxies(&mut self) {
        let cap = jobs::proxy_concurrency();
        let mut loading = self
            .frames
            .iter()
            .filter(|f| matches!(f.proxy, ProxyState::Loading))
            .count();
        if loading >= cap {
            return;
        }
        let visible: Vec<usize> = self
            .jobs
            .ctx()
            .data(|d| d.get_temp(egui::Id::new(folder::GRID_VISIBLE)))
            .unwrap_or_default();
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
    pub(super) fn request_thumb(&self, i: usize) {
        let path = self.frames[i].path.clone();
        self.jobs.spawn(move || {
            let thumb = jobs::read_thumb(&path);
            JobResult::Thumb { path, thumb }
        });
    }

    /// Set the scan source of a frame without saved settings from its file
    /// (raw → digital camera, bitmap → TIF scan).
    pub(super) fn auto_source(&mut self, i: usize, src: &SourceImage) {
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
            if self.editor.path.as_ref() == Some(&f.path) {
                self.editor.invalidate();
            }
        }
    }

    /// Render a few dirty thumbnails per frame.
    pub(super) fn render_thumbs(&mut self, ctx: &egui::Context) {
        let mut budget = 4;
        for f in self.frames.iter_mut() {
            if budget == 0 {
                ctx.request_repaint();
                break;
            }
            if !f.thumb_dirty {
                continue;
            }
            let Some(src) = &f.thumb_src else { continue };
            f.thumb_dirty = false;
            budget -= 1;
            let s = &f.sc.settings;
            let base = f.base_for(src);
            let neg = pipeline::prepare_negative(src, s, base);
            let levels = pipeline::levels_for(s, f.sc.analysis.as_ref(), f.sc.roll.as_ref());
            let r = Renderer::new(s, levels.as_ref(), OutputSpace::Srgb);
            let px = r.render(&neg, 0.0);
            f.thumb_neg = None;
            let img = to_color_image(&px, neg.width, neg.height);
            match &mut f.thumb {
                Some(t) => t.set(img, egui::TextureOptions::LINEAR),
                None => {
                    f.thumb = Some(ctx.load_texture(
                        format!("thumb-{}", f.path.display()),
                        img,
                        egui::TextureOptions::LINEAR,
                    ))
                }
            }
        }
    }
}
