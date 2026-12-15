//! Session-owned image storage keyed by image id.

use std::collections::HashMap;
use std::path::Path;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};

use super::Session;

static NEXT_IMAGE_ID: AtomicU64 = AtomicU64::new(1);

pub fn next_image_id() -> u64 {
    NEXT_IMAGE_ID.fetch_add(1, Ordering::Relaxed)
}

/// A finished image ready for display: 8-bit RGB rows.
#[derive(Clone, Debug)]
pub struct RenderedImage {
    pub id: u64,
    pub width: usize,
    pub height: usize,
    pub rgb: Vec<u8>,
}

impl RenderedImage {
    /// Quantise linear RGB pixels to 8-bit channels, clamping out-of-range
    /// values. `width * height` must match `px.len()`.
    pub fn from_linear_rgb(px: &[[f32; 3]], width: usize, height: usize) -> Self {
        let expected = width
            .checked_mul(height)
            .expect("RenderedImage::from_linear_rgb: width * height overflows usize");
        assert_eq!(
            px.len(),
            expected,
            "RenderedImage::from_linear_rgb: {width}x{height} image needs {expected} pixels, got {}",
            px.len()
        );
        let mut rgb = Vec::with_capacity(px.len() * 3);
        for p in px {
            rgb.extend_from_slice(&[
                (p[0].clamp(0.0, 1.0) * 255.0 + 0.5) as u8,
                (p[1].clamp(0.0, 1.0) * 255.0 + 0.5) as u8,
                (p[2].clamp(0.0, 1.0) * 255.0 + 0.5) as u8,
            ]);
        }
        Self {
            id: next_image_id(),
            width,
            height,
            rgb,
        }
    }
}

/// Unmultiplied RGBA8 pixel buffer (overlays such as clipping or dodge/burn).
#[derive(Clone, Debug)]
pub struct RgbaImage {
    pub id: u64,
    pub width: usize,
    pub height: usize,
    pub rgba: Vec<u8>,
}

impl RgbaImage {
    pub fn new(width: usize, height: usize, rgba: Vec<u8>) -> Self {
        let expected = width
            .checked_mul(height)
            .and_then(|n| n.checked_mul(4))
            .expect("RgbaImage::new: width * height * 4 overflows usize");
        assert_eq!(
            rgba.len(),
            expected,
            "RgbaImage::new: {width}x{height} RGBA image needs {expected} bytes, got {}",
            rgba.len()
        );
        Self {
            id: next_image_id(),
            width,
            height,
            rgba,
        }
    }
}

pub enum StoredImage {
    Rgb(Arc<RenderedImage>),
    Rgba(Arc<RgbaImage>),
}

#[derive(Default)]
pub struct ImageRegistry {
    entries: HashMap<u64, StoredImage>,
}

impl ImageRegistry {
    pub fn insert_rgb(&mut self, img: RenderedImage) -> u64 {
        let id = img.id;
        self.entries.insert(id, StoredImage::Rgb(Arc::new(img)));
        id
    }

    pub fn insert_rgba(&mut self, img: RgbaImage) -> u64 {
        let id = img.id;
        self.entries.insert(id, StoredImage::Rgba(Arc::new(img)));
        id
    }

    pub fn get_rgb(&self, id: u64) -> Option<Arc<RenderedImage>> {
        match self.entries.get(&id) {
            Some(StoredImage::Rgb(img)) => Some(img.clone()),
            _ => None,
        }
    }

    pub fn get_rgba(&self, id: u64) -> Option<Arc<RgbaImage>> {
        match self.entries.get(&id) {
            Some(StoredImage::Rgba(img)) => Some(img.clone()),
            _ => None,
        }
    }

    pub fn release(&mut self, id: u64) -> bool {
        self.entries.remove(&id).is_some()
    }

    pub fn clear(&mut self) {
        self.entries.clear();
    }

    pub fn len(&self) -> usize {
        self.entries.len()
    }

    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }
}

impl Session {
    /// Install a project's cover images, releasing the ones they replace.
    pub fn set_covers(&mut self, dir: &Path, ids: Vec<u64>) {
        let old = self.covers.insert(dir.to_path_buf(), ids);
        for id in old.into_iter().flatten() {
            self.images.release(id);
        }
    }

    /// Drop a project's cover images, releasing them.
    pub fn clear_covers(&mut self, dir: &Path) {
        for id in self.covers.remove(dir).into_iter().flatten() {
            self.images.release(id);
        }
    }

    /// Drop every project's cover images, releasing them.
    pub fn clear_all_covers(&mut self) {
        for (_, ids) in self.covers.drain() {
            for id in ids {
                self.images.release(id);
            }
        }
    }

    /// A frame's thumbnail finished: store it and release the one it replaces.
    pub fn set_thumb(&mut self, i: usize, negative: bool, image_id: u64) {
        let f = &mut self.frames[i];
        let slot = if negative {
            f.thumb_neg_rendering = false;
            f.thumb_neg_ready = true;
            &mut f.thumb_neg_id
        } else {
            f.thumb_rendering = false;
            &mut f.thumb_id
        };
        if let Some(old) = slot.replace(image_id) {
            self.images.release(old);
        }
    }
}
