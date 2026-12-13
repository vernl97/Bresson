//! Thin egui texture wrapper over [`crate::session::preview::PreviewEngine`]:
//! the engine renders and owns the negative/GPU/CPU state; this layer only
//! uploads the images its [`PreviewUpdate`] names to egui textures.

use eframe::egui;

use super::super::NlpApp;
use super::heal::SpotMap;
use crate::app::textures::{from_rendered_image, from_rgba_image};
use crate::session::preview::{PreviewEngine, PreviewRequest, PreviewUpdate};

#[derive(Default)]
pub(in crate::app) struct PreviewCache {
    pub(super) engine: PreviewEngine,
    pub(super) tex: Option<egui::TextureHandle>,
    pub(super) spot_map: Option<SpotMap>,
    pub(super) burn_tex: Option<egui::TextureHandle>,
    pub(super) clip_tex: Option<egui::TextureHandle>,
    pub(super) before_tex: Option<egui::TextureHandle>,
}

impl PreviewCache {
    pub(in crate::app::editor) fn invalidate(&mut self) {
        self.engine.invalidate();
    }

    fn apply_update(&mut self, ctx: &egui::Context, upd: PreviewUpdate) {
        if upd.clear_spot_map {
            self.spot_map = None;
        }
        if upd.clear_burn_overlay {
            self.burn_tex = None;
        }
        match upd.preview {
            Some(img) => set_texture(
                ctx,
                &mut self.tex,
                "editor-preview",
                from_rendered_image(img),
            ),
            None if self.engine.gpu_view.is_some() => self.tex = None,
            None => {}
        }
        if upd.clear_before {
            self.before_tex = None;
        }
        if let Some(img) = upd.before {
            set_texture(
                ctx,
                &mut self.before_tex,
                "editor-before",
                from_rendered_image(img),
            );
        }
        match upd.clip {
            Some(Some(img)) => set_texture(
                ctx,
                &mut self.clip_tex,
                "editor-clipping",
                from_rgba_image(img),
            ),
            Some(None) => self.clip_tex = None,
            None => {}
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

impl NlpApp {
    pub(in crate::app::editor) fn update_preview(
        &mut self,
        ctx: &egui::Context,
        i: usize,
        dragging: bool,
    ) {
        if let Some(src) = self.editor.src().cloned() {
            let s = self.preview_settings(i);
            let base_s = (self.editor.before || self.editor.split)
                .then(|| self.session.baseline_settings(i, &s));
            let req = PreviewRequest {
                src: &src,
                frame: &self.session.frames[i],
                settings: &s,
                baseline: base_s.as_ref(),
                dragging,
                cropping: self.editor.crop().is_some(),
                before: self.editor.before,
                split: self.editor.split,
                clip_view: self.editor.clip_view,
                gpu: self.gpu,
            };
            let upd = self.editor.preview.engine.update(req, &self.session.jobs);
            self.editor.preview.apply_update(ctx, upd);
        }
    }
}
