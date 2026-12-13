//! GPU textures owned by the UI layer: grid thumbnails, negative
//! thumbnails, roll covers and the quick-look render. The session renders
//! pixels on the pool and hands them over as [`RenderedImage`]s queued here;
//! [`TextureStore::flush`] uploads them once per frame.

use std::collections::HashMap;
use std::path::{Path, PathBuf};

use eframe::egui;

use crate::engine::settings::Settings;
use crate::session::RenderedImage;

#[derive(Default)]
pub struct TextureStore {
    thumbs: HashMap<PathBuf, egui::TextureHandle>,
    thumbs_neg: HashMap<PathBuf, egui::TextureHandle>,
    roll_covers: HashMap<PathBuf, Vec<egui::TextureHandle>>,
    pub quick_look: Option<(PathBuf, Settings, egui::TextureHandle)>,
    pending_thumbs: Vec<(PathBuf, bool, RenderedImage)>,
    pending_covers: Vec<(PathBuf, Vec<RenderedImage>)>,
}

impl TextureStore {
    pub fn thumb(&self, path: &Path) -> Option<&egui::TextureHandle> {
        self.thumbs.get(path)
    }

    pub fn thumb_neg(&self, path: &Path) -> Option<&egui::TextureHandle> {
        self.thumbs_neg.get(path)
    }

    pub fn roll_cover(&self, dir: &Path) -> Option<&[egui::TextureHandle]> {
        self.roll_covers.get(dir).map(|frames| frames.as_slice())
    }

    pub fn queue_thumb(&mut self, path: PathBuf, negative: bool, image: RenderedImage) {
        self.pending_thumbs.push((path, negative, image));
    }

    pub fn queue_roll_cover(&mut self, dir: PathBuf, frames: Vec<RenderedImage>) {
        self.pending_covers.push((dir, frames));
    }

    pub fn clear_neg_thumb(&mut self, path: &Path) {
        self.thumbs_neg.remove(path);
        self.pending_thumbs
            .retain(|(p, negative, _)| !*negative || p != path);
    }

    pub fn clear_roll_cover(&mut self, dir: &Path) {
        self.roll_covers.remove(dir);
        self.pending_covers.retain(|(d, _)| d != dir);
    }

    pub fn clear_all_roll_covers(&mut self) {
        self.roll_covers.clear();
        self.pending_covers.clear();
    }

    pub fn clear_all_frames(&mut self) {
        self.thumbs.clear();
        self.thumbs_neg.clear();
        self.quick_look = None;
        self.pending_thumbs.clear();
    }

    pub fn flush(&mut self, ctx: &egui::Context) {
        let pending_thumbs = std::mem::take(&mut self.pending_thumbs);
        for (path, negative, image) in pending_thumbs {
            let img = from_rendered_image(image);
            if negative {
                let tex = ctx.load_texture(
                    format!("thumb-neg-{}", path.display()),
                    img,
                    egui::TextureOptions::LINEAR,
                );
                self.thumbs_neg.insert(path, tex);
            } else {
                match self.thumbs.get_mut(&path) {
                    Some(t) => t.set(img, egui::TextureOptions::LINEAR),
                    None => {
                        let tex = ctx.load_texture(
                            format!("thumb-{}", path.display()),
                            img,
                            egui::TextureOptions::LINEAR,
                        );
                        self.thumbs.insert(path, tex);
                    }
                }
            }
        }
        let pending_covers = std::mem::take(&mut self.pending_covers);
        for (dir, frames) in pending_covers {
            let opts =
                egui::TextureOptions::LINEAR.with_mipmap_mode(Some(egui::TextureFilter::Linear));
            let handles = frames
                .into_iter()
                .enumerate()
                .map(|(i, img)| {
                    ctx.load_texture(
                        format!("cover-{}-{i}", dir.display()),
                        from_rendered_image(img),
                        opts,
                    )
                })
                .collect();
            self.roll_covers.insert(dir, handles);
        }
    }
}

pub fn from_rendered_image(img: RenderedImage) -> egui::ColorImage {
    egui::ColorImage::from_rgb([img.width, img.height], &img.rgb)
}

pub fn from_rgba_image(img: crate::session::RgbaImage) -> egui::ColorImage {
    egui::ColorImage::from_rgba_unmultiplied([img.width, img.height], &img.rgba)
}
