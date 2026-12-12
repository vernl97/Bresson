use rayon::prelude::*;

use super::Negative;
use crate::engine::color;
use crate::engine::curve::{self, CurveLut, Levels};
use crate::engine::look::{self, Look};
use crate::engine::presets;
use crate::engine::settings::{ImageType, OutputSpace, Settings};

// ---- rendering --------------------------------------------------------------------

/// Everything needed to turn negative densities into output pixels.
#[derive(Clone)]
pub struct Renderer {
    lut: CurveLut,
    converted: bool,
    look: Look,
    out_m: [[f32; 3]; 3],
    out_luma: [f32; 3],
    out_enc: color::EncodeLut,
    /// [`color::srgb_decode_lut`], resolved once instead of per pixel.
    dec: &'static color::EncodeLut,
    sharpen: Option<presets::SharpenDef>,
    /// Draws the negative's dodge & burn map.
    local: bool,
    /// A converted print, whose highlights an HDR rendition can lift.
    hdr: bool,
}

impl Renderer {
    /// `levels == None` renders the negative as scanned (unconverted).
    pub fn new(s: &Settings, levels: Option<&Levels>, space: OutputSpace) -> Self {
        let (out_m, f) = color::output_transform(space);
        Self {
            lut: match levels {
                Some(l) => CurveLut::new(l, s),
                None => CurveLut::negative_view(),
            },
            converted: levels.is_some(),
            look: Look::new(s),
            out_m,
            out_luma: color::output_luma(space),
            out_enc: color::EncodeLut::new(f),
            dec: color::srgb_decode_lut(),
            sharpen: presets::sharpening(s.sharpening),
            local: true,
            hdr: levels.is_some() && s.image_type != ImageType::EditOnly,
        }
    }

    /// Scale sharpening for the image size (relative to 24 MP; strength
    /// capped at 150 %, radius at 1–3 px).
    pub fn with_megapixels(mut self, mp: f32) -> Self {
        if let Some(sd) = &mut self.sharpen {
            let f = (mp - 24.0) / 2.0 / 24.0 + 1.0;
            let sharpness = (sd.lr_sharpness * f).round().min(150.0);
            sd.amount *= sharpness / sd.lr_sharpness;
            sd.radius = (sd.radius * f).clamp(1.0, 3.0);
        }
        self
    }

    /// Render without the negative's dodge & burn (the editor's Before).
    pub fn without_local(mut self) -> Self {
        self.local = false;
        self
    }

    pub fn curve_lut(&self) -> Option<&CurveLut> {
        self.converted.then_some(&self.lut)
    }

    /// What a GPU renderer needs to draw the same image: the per-channel
    /// curve tables (also for the unconverted view), the look, and the
    /// rows of the linear MelissaRGB → output matrix of a display preview,
    /// with the output's luminance weights (gamut compression) in `w`.
    pub fn gpu_parts(&self) -> (&CurveLut, Option<&Look>, [[f32; 4]; 3]) {
        let row = |i: usize| {
            let r = self.out_m[i];
            [r[0], r[1], r[2], self.out_luma[i]]
        };
        (
            &self.lut,
            self.converted.then_some(&self.look),
            [row(0), row(1), row(2)],
        )
    }

    /// Encoded MelissaRGB positive (before output conversion).
    #[inline]
    pub fn positive(&self, d: [f32; 3]) -> [f32; 3] {
        let p = self.lut.apply_rgb(d);
        if self.converted {
            self.look.apply(p)
        } else {
            p
        }
    }

    #[inline]
    pub fn output(&self, mel_enc: [f32; 3]) -> [f32; 3] {
        let dec = self.dec;
        let lin = [
            dec.get(mel_enc[0]),
            dec.get(mel_enc[1]),
            dec.get(mel_enc[2]),
        ];
        let o = color::compress_gamut(color::mul3(&self.out_m, lin), self.out_luma);
        [
            self.out_enc.get(o[0]),
            self.out_enc.get(o[1]),
            self.out_enc.get(o[2]),
        ]
    }

    /// [`Self::positive`] printed `ev` stops longer or shorter: dodge & burn.
    #[inline]
    pub fn positive_at(&self, d: [f32; 3], ev: f32) -> [f32; 3] {
        if !self.converted || ev == 0.0 {
            return self.positive(d);
        }
        self.look.apply(
            self.lut
                .apply_rgb_shifted(d, ev * curve::PRINT_TONE_PER_STOP),
        )
    }

    /// Render a whole buffer to encoded output pixels. `sharpen_scale` is the
    /// ratio of this buffer to full resolution (0 disables sharpening).
    pub fn render(&self, neg: &Negative, sharpen_scale: f32) -> Vec<[f32; 3]> {
        let mut out: Vec<[f32; 3]> = match neg.local.as_deref() {
            Some(local) if self.local && local.len() == neg.data.len() => neg
                .data
                .par_iter()
                .zip(local)
                .map(|(p, &ev)| self.output(self.positive_at(*p, ev)))
                .collect(),
            _ => neg
                .data
                .par_iter()
                .map(|p| self.output(self.positive(*p)))
                .collect(),
        };
        if let (Some(sd), true) = (self.sharpen, sharpen_scale > 0.0 && self.converted) {
            look::sharpen(&mut out, neg.width, neg.height, sd, sharpen_scale);
        }
        out
    }

    /// Per pixel, the linear-light gain from [`Self::render`]'s print to its
    /// HDR rendition (`curve::hdr_gain`, by each pixel's brightest print
    /// tone, dodge & burn included). `None` when the print has no HDR:
    /// unconverted or already positive.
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
