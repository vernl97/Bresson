//! [`Slider`] bound to a `u8` value.

use std::ops::RangeInclusive;

use eframe::egui::Ui;

use super::Slider;

/// [`Slider`] bound to a `u8` value.
pub struct SliderU8<'a> {
    pub(super) label: &'a str,
    pub(super) value: &'a mut u8,
    pub(super) range: RangeInclusive<u8>,
    pub(super) default: u8,
    pub(super) origin: Option<f32>,
    pub(super) tip: &'a str,
}

impl<'a> SliderU8<'a> {
    pub fn default(mut self, default: u8) -> Self {
        self.default = default;
        self
    }

    pub fn origin(mut self, origin: f32) -> Self {
        self.origin = Some(origin);
        self
    }

    pub fn tip(mut self, tip: &'a str) -> Self {
        self.tip = tip;
        self
    }

    pub fn show(self, ui: &mut Ui) -> bool {
        let mut f = *self.value as f32;
        let mut s = Slider::new(
            self.label,
            &mut f,
            *self.range.start() as f32..=*self.range.end() as f32,
        )
        .default(self.default as f32)
        .tip(self.tip);
        if let Some(o) = self.origin {
            s = s.origin(o);
        }
        let ch = s.show(ui);
        if ch {
            *self.value = f
                .round()
                .clamp(*self.range.start() as f32, *self.range.end() as f32)
                as u8;
        }
        ch
    }
}
