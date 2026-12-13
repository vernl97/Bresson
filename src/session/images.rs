//! Session-owned image storage keyed by image id.

use std::collections::HashMap;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};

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
    /// values. `width * height` should match `px.len()`.
    pub fn from_linear_rgb(px: &[[f32; 3]], width: usize, height: usize) -> Self {
        let rgb = px
            .iter()
            .flat_map(|p| p.iter().map(|v| (v.clamp(0.0, 1.0) * 255.0 + 0.5) as u8))
            .collect();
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
