use rayon::prelude::*;

use super::Negative;
use super::Renderer;
use super::encode::{Encode, OutEncoder, encode_output};
use crate::engine::curve;

impl Renderer {
    /// The scalar frame loop: the hoisted tables and one encoder lookup per
    /// pixel, with no per-pixel dispatch. Kept for every other architecture
    /// and for frames too small to fill a quad.
    pub(super) fn render_scalar(&self, neg: &Negative, local: Option<&[f32]>) -> Vec<[f32; 3]> {
        {
            let lut = self.lut.tables();
            if !self.converted {
                self.render_pixels(
                    neg,
                    &|d: [f32; 3], _ev: f32| lut.apply_rgb(d),
                    &|p: [f32; 3]| p,
                    None,
                )
            } else if self.look.params().2 {
                // The look is the identity: printing is the whole pixel.
                match local {
                    Some(local) => self.render_pixels(
                        neg,
                        &|d: [f32; 3], ev: f32| {
                            lut.apply_rgb_shifted(d, ev * curve::PRINT_TONE_PER_STOP)
                        },
                        &|p: [f32; 3]| p,
                        Some(local),
                    ),
                    None => self.render_pixels(
                        neg,
                        &|d: [f32; 3], _ev: f32| lut.apply_rgb(d),
                        &|p: [f32; 3]| p,
                        None,
                    ),
                }
            } else {
                match local {
                    Some(local) => self.render_pixels(
                        neg,
                        &|d: [f32; 3], ev: f32| {
                            lut.apply_rgb_shifted(d, ev * curve::PRINT_TONE_PER_STOP)
                        },
                        &|p: [f32; 3]| self.look.apply(p),
                        Some(local),
                    ),
                    None => self.render_pixels(
                        neg,
                        &|d: [f32; 3], _ev: f32| lut.apply_rgb(d),
                        &|p: [f32; 3]| self.look.apply(p),
                        None,
                    ),
                }
            }
        }
    }

    /// [`Self::render`]'s frame loop: `apply` maps a density (and a dodge &
    /// burn exposure) to the encoded positive, `look` finishes that pixel;
    /// both are monomorphised, so neither is a per-pixel indirection.
    fn render_pixels<F, G>(
        &self,
        neg: &Negative,
        apply: &F,
        look: &G,
        local: Option<&[f32]>,
    ) -> Vec<[f32; 3]>
    where
        F: Fn([f32; 3], f32) -> [f32; 3] + Sync,
        G: Fn([f32; 3]) -> [f32; 3] + Sync,
    {
        // One match per frame: each arm monomorphises its own pixel loop.
        match self.out_enc {
            OutEncoder::Fast(fast) => self.emit_frame(neg, apply, look, local, fast),
            OutEncoder::Exact(exact) => self.emit_frame(neg, apply, look, local, exact),
        }
    }

    fn emit_frame<E, F, G>(
        &self,
        neg: &Negative,
        apply: &F,
        look: &G,
        local: Option<&[f32]>,
        enc: &E,
    ) -> Vec<[f32; 3]>
    where
        E: Encode + Sync,
        F: Fn([f32; 3], f32) -> [f32; 3] + Sync,
        G: Fn([f32; 3]) -> [f32; 3] + Sync,
    {
        let (dec, m, luma) = (self.dec, &self.out_m, self.out_luma);
        match local {
            Some(local) => neg
                .data
                .par_iter()
                .zip(local)
                .map(|(d, &ev)| encode_output(dec, m, luma, enc, look(apply(*d, ev))))
                .collect(),
            None => neg
                .data
                .par_iter()
                .map(|d| encode_output(dec, m, luma, enc, look(apply(*d, 0.0))))
                .collect(),
        }
    }
}
