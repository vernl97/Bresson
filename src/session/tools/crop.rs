//! Uncommitted crop and straighten state, and the pure crop geometry.

use crate::engine::decode::SourceImage;
use crate::engine::frame::{Detected, RollShapes};
use crate::engine::settings::{CropAspect, Settings};
use crate::session::types::{Frame, rotate_insets};

/// Which part of the crop rectangle is being dragged.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Handle {
    Move,
    L,
    R,
    T,
    B,
    TL,
    TR,
    BL,
    BR,
}

/// When the crop's rule-of-thirds grid shows.
#[derive(Clone, Copy, PartialEq, Eq, Default, Debug)]
pub enum CropGrid {
    #[default]
    Always,
    /// While the crop or the angle is being changed.
    Auto,
    Never,
}

impl CropGrid {
    pub const ALL: [Self; 3] = [Self::Always, Self::Auto, Self::Never];

    pub fn label(self) -> &'static str {
        match self {
            Self::Always => "Always",
            Self::Auto => "Auto",
            Self::Never => "Never",
        }
    }
}

/// The level tool: off, armed for the next drag, or drawing its line.
#[derive(Clone, Copy, Default, PartialEq, Debug)]
pub enum Level {
    #[default]
    Off,
    Armed,
    Drawing([[f32; 2]; 2]),
}

impl Level {
    pub fn on(self) -> bool {
        self != Self::Off
    }
}

/// Uncommitted crop / straighten state while crop mode is open.
#[derive(Clone, Copy, Debug)]
pub struct CropEdit {
    pub insets: [f32; 4],
    pub angle: f32,
    pub aspect: CropAspect,
    /// The shape the lock goes back to.
    pub locked_aspect: CropAspect,
    /// A fixed ratio turned the other way (portrait on a landscape frame).
    pub swapped: bool,
    /// Quarter turns and mirror, pending like the crop.
    pub rotation: u8,
    pub flip_h: bool,
    pub drag: Option<Handle>,
    /// The next drag draws a line that should be horizontal or vertical.
    pub level: Level,
    /// The Angle slider is being dragged.
    pub straightening: bool,
}

impl CropEdit {
    pub fn from_settings(s: &Settings, src: Option<&SourceImage>) -> Self {
        let mut c = Self {
            insets: s.crop,
            angle: s.straighten,
            aspect: s.crop_aspect,
            locked_aspect: if s.crop_aspect == CropAspect::Free {
                CropAspect::Original
            } else {
                s.crop_aspect
            },
            swapped: false,
            rotation: s.rotation,
            flip_h: s.flip_h,
            drag: None,
            level: Level::Off,
            straightening: false,
        };
        if let Some(src) = src {
            let frame = frame_aspect(src, c.rotation);
            // A fixed ratio saved the other way round reopens that way round.
            if let Some(r) = c.aspect.ratio(frame) {
                let [l, t, rr, b] = c.insets;
                let shape = (100.0 - l - rr) * frame / (100.0 - t - b).max(0.01);
                c.swapped = (shape >= 1.0) != (r >= 1.0) && (r - 1.0).abs() > 1e-3;
            }
            c.fit_aspect(frame);
        }
        c
    }

    /// Width : height the crop keeps for a frame of aspect `frame`, if any.
    pub fn ratio(&self, frame: f32) -> Option<f32> {
        self.aspect
            .ratio(frame)
            .map(|r| if self.swapped { 1.0 / r } else { r })
    }

    /// Shrink the pending crop to the selected aspect ratio.
    pub fn fit_aspect(&mut self, frame: f32) {
        if let Some(ratio) = self.ratio(frame) {
            self.insets = crate::engine::frame::fit_aspect(self.insets, frame, ratio);
        }
    }

    /// Quarter turn or mirror, pending like the crop: the insets turn with
    /// the picture, then the crop is fitted to the selected aspect again.
    pub fn transform(&mut self, turn: Option<bool>, src: Option<&SourceImage>) {
        match turn {
            Some(cw) => {
                self.rotation = (self.rotation + if cw { 1 } else { 3 }) % 4;
                self.insets = rotate_insets(self.insets, cw);
            }
            None => {
                self.flip_h = !self.flip_h;
                self.insets = [
                    self.insets[2],
                    self.insets[1],
                    self.insets[0],
                    self.insets[3],
                ];
            }
        }
        if let Some(src) = src {
            let frame = frame_aspect(src, self.rotation);
            self.fit_aspect(frame);
        }
    }

    pub fn apply_to(&self, s: &mut Settings) {
        s.crop = self.insets;
        s.straighten = self.angle;
        s.crop_aspect = self.aspect;
        s.rotation = self.rotation;
        s.flip_h = self.flip_h;
    }

    pub fn apply_detected(&mut self, crop: [f32; 4], straighten: f32) {
        self.insets = crop;
        self.angle = straighten;
        self.aspect = CropAspect::Free;
        self.swapped = false;
    }
}

/// Aspect (w / h) of the frame after its quarter turns, which the crop
/// insets are relative to.
pub fn frame_aspect(src: &SourceImage, rotation: u8) -> f32 {
    let (w, h) = (src.width as f32, src.height as f32);
    if rotation % 2 == 1 { h / w } else { w / h }
}

/// Make the insets keep `k` (width : height in percent units) while `h` is
/// dragged; the opposite edge or corner stays put.
pub fn lock_aspect(ins: &mut [f32; 4], h: Handle, k: f32) {
    let [l, t, r, b] = *ins;
    let (w, hh) = (100.0 - l - r, 100.0 - t - b);
    match h {
        Handle::TL | Handle::TR | Handle::BL | Handle::BR => {
            let left = matches!(h, Handle::TL | Handle::BL);
            let top = matches!(h, Handle::TL | Handle::TR);
            let max_w = 100.0 - if left { r } else { l };
            let max_h = 100.0 - if top { b } else { t };
            let nw = w.max(hh * k).min(max_w.min(max_h * k)).max(1.0);
            let nh = nw / k;
            if left {
                ins[0] = 100.0 - r - nw;
            } else {
                ins[2] = 100.0 - l - nw;
            }
            if top {
                ins[1] = 100.0 - b - nh;
            } else {
                ins[3] = 100.0 - t - nh;
            }
        }
        Handle::L | Handle::R => {
            let cy = t + hh / 2.0;
            let max_w = 100.0 - if h == Handle::L { r } else { l };
            let nw = w.min(max_w).min(2.0 * cy.min(100.0 - cy) * k).max(1.0);
            let nh = nw / k;
            if h == Handle::L {
                ins[0] = 100.0 - r - nw;
            } else {
                ins[2] = 100.0 - l - nw;
            }
            ins[1] = cy - nh / 2.0;
            ins[3] = 100.0 - cy - nh / 2.0;
        }
        Handle::T | Handle::B => {
            let cx = l + w / 2.0;
            let max_h = 100.0 - if h == Handle::T { b } else { t };
            let nh = hh.min(max_h).min(2.0 * cx.min(100.0 - cx) / k).max(1.0);
            let nw = nh * k;
            if h == Handle::T {
                ins[1] = 100.0 - b - nh;
            } else {
                ins[3] = 100.0 - t - nh;
            }
            ins[0] = cx - nw / 2.0;
            ins[2] = 100.0 - cx - nw / 2.0;
        }
        Handle::Move => {}
    }
}

/// Propose the detected frame for `frame`, honouring a pending turn or
/// mirror if there is one. The frame is found free-form and settled
/// against the roll's shared shapes.
pub fn detect_crop(
    src: &SourceImage,
    frame: &Frame,
    pending: Option<&CropEdit>,
    shapes: &RollShapes,
) -> Option<Detected> {
    let mut settings = frame.sc.settings.clone();
    settings.crop_aspect = CropAspect::Free;
    if let Some(c) = pending {
        settings.rotation = c.rotation;
        settings.flip_h = c.flip_h;
    }
    let found = crate::engine::frame::detect(src, &settings, frame.base_for(src));
    let shared = shapes.of(crate::engine::frame::is_landscape(src, &settings));
    crate::engine::frame::settle(found, shared)
}
