use rayon::prelude::*;

use super::Negative;
use super::Renderer;
use crate::engine::curve::{self, CurveLut};

impl Renderer {
    /// Per pixel, the linear-light gain from [`Self::render`]'s print to its
    /// HDR rendition (`curve::hdr_gain`, by each pixel's brightest print
    /// tone, dodge & burn included). `None` when the print has no HDR:
    /// unconverted or already positive.
    #[cfg(test)]
    pub fn hdr_gain(&self, neg: &Negative) -> Option<Vec<f32>> {
        if !self.hdr {
            return None;
        }
        let table = self.lut.hdr_gain_table();
        let gain = |p: &[f32; 3], ev: f32| {
            CurveLut::gain_at(
                &table,
                self.lut.max_print_tone(*p, ev * curve::PRINT_TONE_PER_STOP),
            )
        };
        Some(match neg.local.as_deref() {
            Some(local) if self.local && local.len() == neg.data.len() => neg
                .data
                .par_iter()
                .zip(local)
                .map(|(p, &ev)| gain(p, ev))
                .collect(),
            _ => neg.data.par_iter().map(|p| gain(p, 0.0)).collect(),
        })
    }
}
