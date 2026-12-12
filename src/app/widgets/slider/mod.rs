//! Slim labelled slider builder and toolbar mini-slider.
//!
//! [`Slider`] is the labelled row used by the sidebars, [`SliderU8`] binds the
//! same widget to a byte value, and [`mini_slider`] is its bare toolbar form.

use std::ops::RangeInclusive;

use eframe::egui::Color32;

mod mini;
mod row;
mod slider_u8;
#[cfg(test)]
mod tests;

pub use mini::mini_slider;
pub use slider_u8::SliderU8;

/// Width of the label column of slider rows.
pub const LABEL_W: f32 = 76.0;
/// Gap between the label and the track, wide enough that a knob at the
/// track's left end (radius 7 plus its ring) stays clear of the label.
pub const TRACK_GAP: f32 = 11.0;

/// Slim slider: label + value on one row, track below. Double-click the
/// track or click the label to reset; the value can be typed past the range.
pub struct Slider<'a> {
    label: &'a str,
    value: &'a mut f32,
    range: RangeInclusive<f32>,
    default: f32,
    origin: Option<f32>,
    decimals: usize,
    unit: &'a str,
    tip: &'a str,
    gradient: Option<(Color32, Color32)>,
    auto: bool,
}

impl<'a> Slider<'a> {
    pub fn new(label: &'a str, value: &'a mut f32, range: RangeInclusive<f32>) -> Self {
        Self {
            label,
            value,
            range,
            default: 0.0,
            origin: None,
            decimals: 0,
            unit: "",
            tip: "",
            gradient: None,
            auto: false,
        }
    }

    pub fn u8(label: &'a str, value: &'a mut u8, range: RangeInclusive<u8>) -> SliderU8<'a> {
        let default = *range.start();
        SliderU8 {
            label,
            value,
            range,
            default,
            origin: None,
            tip: "",
        }
    }

    pub fn default(mut self, default: f32) -> Self {
        self.default = default;
        self
    }

    pub fn origin(mut self, origin: f32) -> Self {
        self.origin = Some(origin);
        self
    }

    pub fn decimals(mut self, decimals: usize) -> Self {
        self.decimals = decimals;
        self
    }

    pub fn unit(mut self, unit: &'a str) -> Self {
        self.unit = unit;
        self
    }

    pub fn tip(mut self, tip: &'a str) -> Self {
        self.tip = tip;
        self
    }

    pub fn gradient(mut self, gradient: (Color32, Color32)) -> Self {
        self.gradient = Some(gradient);
        self
    }

    pub fn auto(mut self, auto: bool) -> Self {
        self.auto = auto;
        self
    }
}
