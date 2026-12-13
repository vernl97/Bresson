use super::Negative;
use crate::engine::color;
use crate::engine::curve::{CurveLut, Levels};
use crate::engine::look::{self, Look};
use crate::engine::presets;
#[cfg(test)]
use crate::engine::settings::ImageType;
use crate::engine::settings::{OutputSpace, Settings};

mod encode;
#[cfg(test)]
mod hdr;
#[cfg(target_arch = "aarch64")]
mod neon;
#[cfg(target_arch = "aarch64")]
mod neon_frame;
#[cfg(target_arch = "aarch64")]
mod neon_ops;
mod scalar;
#[cfg(test)]
mod tests;

// ---- rendering ------------------------------------------------------------------

/// Everything needed to turn negative densities into output pixels.
#[derive(Clone)]
pub struct Renderer {
    lut: CurveLut,
    converted: bool,
    look: Look,
    out_m: [[f32; 3]; 3],
    out_luma: [f32; 3],
    /// Which output space the 4-wide path encodes to.
    #[cfg(target_arch = "aarch64")]
    space: OutputSpace,
    out_enc: encode::OutEncoder,
    /// [`color::srgb_decode_fast_lut`], resolved once instead of per pixel.
    dec: &'static color::LinearZeroLut,
    sharpen: Option<presets::SharpenDef>,
    /// Draws the negative's dodge & burn map.
    local: bool,
    /// A converted print, whose highlights an HDR rendition can lift.
    #[cfg(test)]
    hdr: bool,
}

impl Renderer {
    /// `levels == None` renders the negative as scanned (unconverted).
    pub fn new(s: &Settings, levels: Option<&Levels>, space: OutputSpace) -> Self {
        // The matrix; the encoder is a cached table (see `OutEncoder`).
        let (out_m, _) = color::output_transform(space);
        Self {
            lut: match levels {
                Some(l) => CurveLut::new(l, s),
                None => CurveLut::negative_view(),
            },
            converted: levels.is_some(),
            look: Look::new(s),
            out_m,
            out_luma: color::output_luma(space),
            #[cfg(target_arch = "aarch64")]
            space,
            out_enc: encode::OutEncoder::new(space),
            dec: color::srgb_decode_fast_lut(),
            sharpen: presets::sharpening(s.sharpening),
            local: true,
            #[cfg(test)]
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
    #[cfg(test)]
    #[inline(always)]
    pub fn positive(&self, d: [f32; 3]) -> [f32; 3] {
        let p = self.lut.apply_rgb(d);
        if self.converted {
            self.look.apply(p)
        } else {
            p
        }
    }

    #[cfg(all(test, target_arch = "aarch64"))]
    #[inline(always)]
    pub fn output(&self, mel_enc: [f32; 3]) -> [f32; 3] {
        self.output_exact(mel_enc)
    }

    #[cfg(all(test, not(target_arch = "aarch64")))]
    #[inline(always)]
    pub fn output(&self, mel_enc: [f32; 3]) -> [f32; 3] {
        let dec = self.dec;
        let lin = [
            dec.get(mel_enc[0]),
            dec.get(mel_enc[1]),
            dec.get(mel_enc[2]),
        ];
        let o = color::compress_gamut(color::mul3(&self.out_m, lin), self.out_luma);
        match self.out_enc {
            encode::OutEncoder::Fast(e) => [e.get(o[0]), e.get(o[1]), e.get(o[2])],
            encode::OutEncoder::Exact(e) => [e.get(o[0]), e.get(o[1]), e.get(o[2])],
        }
    }

    /// [`Self::positive`] printed `ev` stops longer or shorter: dodge & burn.
    #[cfg(test)]
    #[inline(always)]
    pub fn positive_at(&self, d: [f32; 3], ev: f32) -> [f32; 3] {
        if !self.converted || ev == 0.0 {
            return self.positive(d);
        }
        self.look.apply(
            self.lut
                .apply_rgb_shifted(d, ev * crate::engine::curve::PRINT_TONE_PER_STOP),
        )
    }

    /// Render a whole buffer to encoded output pixels. `sharpen_scale` is the
    /// ratio of this buffer to full resolution (0 disables sharpening).
    ///
    /// The curve tables, the encoder and the look's mode are resolved once
    /// per frame: the per-pixel loop takes a density straight through the
    /// hoisted tables and one encoder lookup, with no per-pixel dispatch.
    /// On aarch64 four pixels go through the print, the look and the output
    /// stage at once in NEON anyway (see [`Self::render_neon_rows`]).
    pub fn render(&self, neg: &Negative, sharpen_scale: f32) -> Vec<[f32; 3]> {
        let expected = neg
            .width
            .checked_mul(neg.height)
            .expect("Renderer::render: width * height overflows usize");
        assert_eq!(
            neg.data.len(),
            expected,
            "Renderer::render: {}x{} negative needs {expected} pixels, got {}",
            neg.width,
            neg.height,
            neg.data.len()
        );
        if let Some(local) = &neg.local {
            assert_eq!(
                local.len(),
                expected,
                "Renderer::render: dodge & burn map has {} entries for a {}x{} negative \
                 needing {expected}",
                local.len(),
                neg.width,
                neg.height
            );
        }
        let local = if self.converted && self.local {
            neg.local.as_deref().filter(|l| l.len() == neg.data.len())
        } else {
            None
        };
        // Frames of fewer than four pixels are all remainder: the scalar
        // table loop is cheaper than a 4-wide prologue.
        #[cfg(target_arch = "aarch64")]
        let mut out = if neg.data.len() < 4 {
            self.render_scalar(neg, local)
        } else {
            self.render_neon(neg, local)
        };
        #[cfg(not(target_arch = "aarch64"))]
        let mut out = self.render_scalar(neg, local);
        if let (Some(sd), true) = (self.sharpen, sharpen_scale > 0.0 && self.converted) {
            look::sharpen(&mut out, neg.width, neg.height, sd, sharpen_scale);
        }
        out
    }
}
