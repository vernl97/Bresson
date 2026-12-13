use rayon::prelude::*;

use super::Negative;
use crate::engine::color;
use crate::engine::curve::{self, CurveLut, Levels};
use crate::engine::look::{self, Look};
use crate::engine::presets;
#[cfg(test)]
use crate::engine::settings::ImageType;
use crate::engine::settings::{OutputSpace, Settings};

// ---- rendering --------------------------------------------------------------------

/// The output encoder of a render: a branchless L1-resident table for the
/// transfer curves that are linear on their first interval, the exact
/// two-branch one for Adobe RGB's pure power.
#[derive(Clone, Copy)]
enum OutEncoder {
    /// sRGB / ProPhoto: linear at 0, so the lookup has no special case.
    Fast(&'static color::LinearZeroLut),
    /// Adobe RGB: vertical at 0, so its first interval is computed exactly.
    Exact(&'static color::EncodeLut),
}

impl OutEncoder {
    fn new(space: OutputSpace) -> Self {
        match space {
            OutputSpace::Srgb => Self::Fast(color::srgb_encode_fast_lut()),
            OutputSpace::AdobeRgb => Self::Exact(color::adobe_encode_lut()),
            OutputSpace::ProPhoto => Self::Fast(color::prophoto_encode_fast_lut()),
        }
    }
}

/// An encoder table, as a type: [`Renderer::render`] resolves the encoder
/// once per frame, so the pixel loop has one direct table lookup where it
/// used to dispatch on [`OutEncoder`] per pixel.
trait Encode {
    fn encode(&self, v: f32) -> f32;
}

impl Encode for color::LinearZeroLut {
    #[inline(always)]
    fn encode(&self, v: f32) -> f32 {
        color::LinearZeroLut::get(self, v)
    }
}

impl Encode for color::EncodeLut {
    #[inline(always)]
    fn encode(&self, v: f32) -> f32 {
        color::EncodeLut::get(self, v)
    }
}

/// The output stage of [`Renderer::output`] with its decoder, matrix and
/// encoder already resolved: the body of the frame loops below.
#[inline(always)]
fn encode_output<E: Encode>(
    dec: &color::LinearZeroLut,
    m: &[[f32; 3]; 3],
    luma: [f32; 3],
    enc: &E,
    mel_enc: [f32; 3],
) -> [f32; 3] {
    let lin = [
        dec.get(mel_enc[0]),
        dec.get(mel_enc[1]),
        dec.get(mel_enc[2]),
    ];
    let o = color::compress_gamut(color::mul3(m, lin), luma);
    [enc.encode(o[0]), enc.encode(o[1]), enc.encode(o[2])]
}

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
    out_enc: OutEncoder,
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
            out_enc: OutEncoder::new(space),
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

    /// The scalar, exact output stage: the transfer curves at full
    /// precision, the matrix, gamut compression, then the encoder.
    #[cfg(target_arch = "aarch64")]
    #[inline]
    fn output_exact(&self, mel_enc: [f32; 3]) -> [f32; 3] {
        let lin = mel_enc.map(color::srgb_decode);
        let o = color::compress_gamut(color::mul3(&self.out_m, lin), self.out_luma);
        let enc: fn(f32) -> f32 = match self.space {
            OutputSpace::Srgb => color::srgb_encode,
            OutputSpace::AdobeRgb => |v| v.max(0.0).powf(1.0 / color::ADOBE_GAMMA),
            OutputSpace::ProPhoto => color::prophoto_encode,
        };
        o.map(enc)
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
            OutEncoder::Fast(e) => [e.get(o[0]), e.get(o[1]), e.get(o[2])],
            OutEncoder::Exact(e) => [e.get(o[0]), e.get(o[1]), e.get(o[2])],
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
                .apply_rgb_shifted(d, ev * curve::PRINT_TONE_PER_STOP),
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

    /// The scalar frame loop: the hoisted tables and one encoder lookup per
    /// pixel, with no per-pixel dispatch. Kept for every other architecture
    /// and for frames too small to fill a quad.
    fn render_scalar(&self, neg: &Negative, local: Option<&[f32]>) -> Vec<[f32; 3]> {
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

    /// The four-wide aarch64 frame loop: 4 pixels per quad, 1024 per rayon
    /// task, the look and the output stage fed in structure-of-arrays form
    /// with no memory round trip between them.
    #[cfg(target_arch = "aarch64")]
    fn render_neon(&self, neg: &Negative, local: Option<&[f32]>) -> Vec<[f32; 3]> {
        match self.space {
            OutputSpace::Srgb => self.render_neon_rows::<neon::Srgb>(neg, local),
            OutputSpace::AdobeRgb => self.render_neon_rows::<neon::Adobe>(neg, local),
            OutputSpace::ProPhoto => self.render_neon_rows::<neon::ProPhoto>(neg, local),
        }
    }

    #[cfg(target_arch = "aarch64")]
    fn render_neon_rows<E: neon::Encode>(
        &self,
        neg: &Negative,
        local: Option<&[f32]>,
    ) -> Vec<[f32; 3]> {
        const TASK: usize = 1024;
        let lut = self.lut.tables();
        let converted = self.converted;
        let has_local = local.is_some();
        let look = (converted && !self.look.params().2).then_some(self.look);
        let mut out = vec![[0.0f32; 3]; neg.data.len()];
        out.par_chunks_mut(TASK)
            .enumerate()
            .for_each(|(task, dst)| {
                let start = task * TASK;
                let src = &neg.data[start..start + dst.len()];
                let ev = local.map(|l| &l[start..start + dst.len()]);
                // A density straight through the hoisted print tables.
                let print = |k: usize| -> [f32; 3] {
                    if converted {
                        if has_local {
                            lut.apply_rgb_shifted(
                                src[k],
                                ev.unwrap()[k] * curve::PRINT_TONE_PER_STOP,
                            )
                        } else {
                            lut.apply_rgb(src[k])
                        }
                    } else {
                        lut.apply_rgb(src[k])
                    }
                };
                // Four positives through the look and the output stage in
                // four lanes, and straight into the frame.
                let run = |o: &mut [[f32; 3]], d: [[f32; 3]; 4]| {
                    // SAFETY: NEON is baseline on aarch64; these are
                    // register-only operations on four pixels.
                    let (mut r, mut g, mut b) = unsafe { neon::load_rgb3(&d) };
                    if let Some(l) = look {
                        (r, g, b) = unsafe { l.apply4_soa(r, g, b) };
                    }
                    let (r, g, b) = self.output4::<E>(r, g, b);
                    unsafe { neon::store_rgb3(o, r, g, b) };
                };
                let mut i = 0;
                // Two quads at a time: eight independent print lookups give
                // the core more misses to overlap than one quad does.
                while i + 8 <= dst.len() {
                    let p0 = [print(i), print(i + 1), print(i + 2), print(i + 3)];
                    let p1 = [print(i + 4), print(i + 5), print(i + 6), print(i + 7)];
                    run(&mut dst[i..i + 4], p0);
                    run(&mut dst[i + 4..i + 8], p1);
                    i += 8;
                }
                if i + 4 <= dst.len() {
                    let p = [print(i), print(i + 1), print(i + 2), print(i + 3)];
                    run(&mut dst[i..i + 4], p);
                    i += 4;
                }
                // The final task may end on a partial quad (and frames of
                // fewer than four pixels are all remainder): exact scalars.
                while i < dst.len() {
                    let ev = ev.map_or(0.0, |l| l[i]);
                    let p = if converted {
                        lut.apply_rgb_shifted(src[i], ev * curve::PRINT_TONE_PER_STOP)
                    } else {
                        lut.apply_rgb(src[i])
                    };
                    let p = if converted { self.look.apply(p) } else { p };
                    dst[i] = self.output_exact(p);
                    i += 1;
                }
            });
        out
    }

    /// The 4-wide output stage: decode, matrix, gamut compression, encode.
    #[cfg(target_arch = "aarch64")]
    #[inline(always)]
    fn output4<E: neon::Encode>(
        &self,
        r: std::arch::aarch64::float32x4_t,
        g: std::arch::aarch64::float32x4_t,
        b: std::arch::aarch64::float32x4_t,
    ) -> (
        std::arch::aarch64::float32x4_t,
        std::arch::aarch64::float32x4_t,
        std::arch::aarch64::float32x4_t,
    ) {
        // SAFETY: NEON is baseline on aarch64; the stage is register-only.
        unsafe {
            let (lr, lg, lb) = (
                neon::srgb_decode_f32x4(r),
                neon::srgb_decode_f32x4(g),
                neon::srgb_decode_f32x4(b),
            );
            let m = &self.out_m;
            let or = neon::mul_row(m[0], lr, lg, lb);
            let og = neon::mul_row(m[1], lr, lg, lb);
            let ob = neon::mul_row(m[2], lr, lg, lb);
            let (or, og, ob) = neon::compress_gamut4(or, og, ob, self.out_luma);
            E::encode(or, og, ob)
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

// ---- four-wide output (aarch64 NEON) ---------------------------------------

/// The transfer curves, matrix and gamut compression of [`Renderer::output`]
/// as pure arithmetic in four lanes: no lookup table in the output stage, so
/// the print's tables keep the caches to themselves.
#[cfg(target_arch = "aarch64")]
mod neon {
    use std::arch::aarch64::*;

    use crate::engine::color;

    /// `v - a` for a scalar `a`: there is no `vsubq_n_f32` intrinsic.
    #[inline(always)]
    #[allow(unsafe_op_in_unsafe_fn)]
    unsafe fn sub_n(v: float32x4_t, a: f32) -> float32x4_t {
        vsubq_f32(v, vdupq_n_f32(a))
    }

    /// `v + a` for a scalar `a`: there is no `vaddq_n_f32` intrinsic.
    #[inline(always)]
    #[allow(unsafe_op_in_unsafe_fn)]
    unsafe fn add_n(v: float32x4_t, a: f32) -> float32x4_t {
        vaddq_f32(v, vdupq_n_f32(a))
    }

    /// Power series in the normalised `t = (2q - (lo + hi)) / (hi - lo)` of
    /// `q^0.8`, fitted to a maximum error of 6.0e-7 over `[-0.1, 1.1]`
    /// against [`color::srgb_decode`].
    const SRGB_DECODE: [f32; 9] = [
        7.302_885_7e-1,
        3.240_046e-1,
        -1.796_847e-2,
        3.996_418_3e-3,
        -1.220_628_5e-3,
        3.960_162e-4,
        -1.510_895e-4,
        1.116_563_4e-4,
        -4.932_561_2e-5,
    ];
    const SRGB_DECODE_LO: f32 = 0.300_7;
    const SRGB_DECODE_HI: f32 = 1.049_5;

    /// `q^(2/3)` in the same form, maximum error 4.8e-7.
    const SRGB_ENCODE: [f32; 10] = [
        7.350_921_6e-1,
        3.069_446_4e-1,
        -3.203_319e-2,
        8.914_865e-3,
        -3.326_207_6e-3,
        1.397_345_4e-3,
        -4.399_183_7e-4,
        1.984_951_7e-4,
        -3.170_673_4e-4,
        1.669_549_5e-4,
    ];
    const SRGB_ENCODE_LO: f32 = 0.235_5;
    const SRGB_ENCODE_HI: f32 = 1.025;

    /// `q^(2/9)` in the same form, maximum error 4.8e-7.
    const PROPHOTO_ENCODE: [f32; 11] = [
        8.983_783e-1,
        1.318_029_2e-1,
        -3.384_018e-2,
        1.317_428_1e-2,
        -6.030_621_5e-3,
        3.368_941_8e-3,
        -1.797_673_8e-3,
        1.581_372_9e-4,
        -5.756_534_7e-5,
        8.516_508e-4,
        -5.060_384e-4,
    ];
    const PROPHOTO_LO: f32 = 0.209_8;
    const PROPHOTO_HI: f32 = 1.025;

    /// Horner evaluation of the power series, in `t = q * a + b`.
    #[inline(always)]
    #[allow(unsafe_op_in_unsafe_fn)]
    unsafe fn cheb(coef: &[f32], lo: f32, hi: f32, q: float32x4_t) -> float32x4_t {
        let a = 2.0 / (hi - lo);
        let b = -(lo + hi) / (hi - lo);
        // t = q * a + b
        let t = vfmaq_n_f32(vdupq_n_f32(b), q, a);
        let mut acc = vdupq_n_f32(coef[coef.len() - 1]);
        for &c in coef[..coef.len() - 1].iter().rev() {
            acc = vfmaq_f32(vdupq_n_f32(c), acc, t);
        }
        acc
    }

    /// `v` clamped to 0..=1 in four lanes.
    #[inline(always)]
    #[allow(unsafe_op_in_unsafe_fn)]
    unsafe fn clamp01(v: float32x4_t) -> float32x4_t {
        vminq_f32(vmaxq_f32(v, vdupq_n_f32(0.0)), vdupq_n_f32(1.0))
    }

    /// [`color::srgb_decode`] in four lanes: the linear branch below
    /// 0.04045, `t² · q^0.8` (with `q = sqrt(t)`) above it.
    #[inline(always)]
    #[allow(unsafe_op_in_unsafe_fn)]
    pub(super) unsafe fn srgb_decode_f32x4(v: float32x4_t) -> float32x4_t {
        let lin = vmulq_n_f32(v, 1.0 / 12.92);
        let t = vmulq_n_f32(add_n(v, 0.055), 1.0 / 1.055);
        let q = vsqrtq_f32(t);
        let curve = vmulq_f32(
            vmulq_f32(t, t),
            cheb(&SRGB_DECODE, SRGB_DECODE_LO, SRGB_DECODE_HI, q),
        );
        vbslq_f32(vcleq_f32(v, vdupq_n_f32(0.040_45)), lin, curve)
    }

    /// [`color::srgb_encode`] in four lanes: the linear branch below
    /// 0.0031308, `1.055 · q · q^(2/3) - 0.055` (with `q = v^(1/4)`) above it.
    #[inline(always)]
    #[allow(unsafe_op_in_unsafe_fn)]
    pub(super) unsafe fn srgb_encode_f32x4(v: float32x4_t) -> float32x4_t {
        let v = vmaxq_f32(v, vdupq_n_f32(0.0));
        let lin = vmulq_n_f32(v, 12.92);
        let q = vsqrtq_f32(vsqrtq_f32(v));
        let curve = sub_n(
            vmulq_n_f32(
                vmulq_f32(q, cheb(&SRGB_ENCODE, SRGB_ENCODE_LO, SRGB_ENCODE_HI, q)),
                1.055,
            ),
            0.055,
        );
        vbslq_f32(vcleq_f32(v, vdupq_n_f32(0.003_130_8)), lin, curve)
    }

    /// [`color::prophoto_encode`] in four lanes: the linear branch below
    /// 1/512, `q² · q^(2/9)` (with `q = v^(1/4)`) above it.
    #[inline(always)]
    #[allow(unsafe_op_in_unsafe_fn)]
    pub(super) unsafe fn prophoto_encode_f32x4(v: float32x4_t) -> float32x4_t {
        let v = vmaxq_f32(v, vdupq_n_f32(0.0));
        let lin = vmulq_n_f32(v, 16.0);
        let q = vsqrtq_f32(vsqrtq_f32(v));
        let curve = vmulq_f32(
            vmulq_f32(q, q),
            cheb(&PROPHOTO_ENCODE, PROPHOTO_LO, PROPHOTO_HI, q),
        );
        vbslq_f32(vcltq_f32(v, vdupq_n_f32(1.0 / 512.0)), lin, curve)
    }

    /// The output stage's encoder, as a type so the per-frame dispatch
    /// resolves it once.
    pub(super) trait Encode {
        #[allow(unsafe_op_in_unsafe_fn)]
        unsafe fn encode(
            r: float32x4_t,
            g: float32x4_t,
            b: float32x4_t,
        ) -> (float32x4_t, float32x4_t, float32x4_t);
    }

    pub(super) struct Srgb;
    impl Encode for Srgb {
        #[inline(always)]
        #[allow(unsafe_op_in_unsafe_fn)]
        unsafe fn encode(
            r: float32x4_t,
            g: float32x4_t,
            b: float32x4_t,
        ) -> (float32x4_t, float32x4_t, float32x4_t) {
            (
                srgb_encode_f32x4(r),
                srgb_encode_f32x4(g),
                srgb_encode_f32x4(b),
            )
        }
    }

    pub(super) struct ProPhoto;
    impl Encode for ProPhoto {
        #[inline(always)]
        #[allow(unsafe_op_in_unsafe_fn)]
        unsafe fn encode(
            r: float32x4_t,
            g: float32x4_t,
            b: float32x4_t,
        ) -> (float32x4_t, float32x4_t, float32x4_t) {
            (
                prophoto_encode_f32x4(r),
                prophoto_encode_f32x4(g),
                prophoto_encode_f32x4(b),
            )
        }
    }

    /// Adobe RGB is a pure power (vertical at 0): four scalar `powf`s per
    /// channel keep it exact, and Adobe RGB is a small share of exports.
    pub(super) struct Adobe;
    impl Encode for Adobe {
        #[inline(always)]
        #[allow(unsafe_op_in_unsafe_fn)]
        unsafe fn encode(
            r: float32x4_t,
            g: float32x4_t,
            b: float32x4_t,
        ) -> (float32x4_t, float32x4_t, float32x4_t) {
            let encode = |v: float32x4_t| {
                let mut x = [0.0f32; 4];
                // SAFETY: contiguous four-lane store into a local array.
                unsafe { vst1q_f32(x.as_mut_ptr(), v) };
                for x in &mut x {
                    *x = x.max(0.0).powf(1.0 / color::ADOBE_GAMMA);
                }
                // SAFETY: contiguous four-lane load from the local array.
                unsafe { vld1q_f32(x.as_ptr()) }
            };
            (encode(r), encode(g), encode(b))
        }
    }

    /// One row of the 3×3 matrix in four lanes: fused multiply-adds, so the
    /// output stage never loads a matrix element more than once.
    #[inline(always)]
    #[allow(unsafe_op_in_unsafe_fn)]
    pub(super) unsafe fn mul_row(
        m: [f32; 3],
        r: float32x4_t,
        g: float32x4_t,
        b: float32x4_t,
    ) -> float32x4_t {
        vfmaq_n_f32(vfmaq_n_f32(vmulq_n_f32(r, m[0]), g, m[1]), b, m[2])
    }

    /// [`color::compress_gamut`] in four lanes, with its all-in-gamut fast
    /// path as a quad-wide test: the common quad skips the divisions.
    #[inline(always)]
    #[allow(unsafe_op_in_unsafe_fn)]
    pub(super) unsafe fn compress_gamut4(
        o0: float32x4_t,
        o1: float32x4_t,
        o2: float32x4_t,
        luma: [f32; 3],
    ) -> (float32x4_t, float32x4_t, float32x4_t) {
        // Where gamut compression starts, as a share of the distance from
        // grey to the boundary (`color::GAMUT_KNEE`).
        let knee = 0.8;
        let zero = vdupq_n_f32(0.0);
        let one = vdupq_n_f32(1.0);
        let g = clamp01(mul_row(luma, o0, o1, o2));
        let mn = vminq_f32(vminq_f32(o0, o1), o2);
        let mx = vmaxq_f32(vmaxq_f32(o0, o1), o2);
        let fast = vandq_u32(
            vandq_u32(
                vcgeq_f32(g, vdupq_n_f32(1e-6)),
                vcleq_f32(g, vdupq_n_f32(1.0 - 1e-6)),
            ),
            vandq_u32(
                vcgeq_f32(mn, vmulq_n_f32(g, 1.0 - knee)),
                vcleq_f32(mx, vfmaq_n_f32(g, vsubq_f32(one, g), knee)),
            ),
        );
        // The common quad is entirely inside the knee: no divisions at all.
        if vmaxvq_u32(vmvnq_u32(fast)) == 0 {
            return (o0, o1, o2);
        }
        let d1 = vdivq_f32(vsubq_f32(g, mn), vmaxq_f32(g, vdupq_n_f32(1e-6)));
        let d2 = vdivq_f32(
            vsubq_f32(mx, g),
            vmaxq_f32(vsubq_f32(one, g), vdupq_n_f32(1e-6)),
        );
        let d = vmaxq_f32(vmaxq_f32(zero, d1), d2);
        let need = vandq_u32(vmvnq_u32(fast), vcgtq_f32(d, vdupq_n_f32(knee)));
        if vmaxvq_u32(need) == 0 {
            return (o0, o1, o2);
        }
        let x = vmulq_n_f32(vsubq_f32(d, vdupq_n_f32(knee)), 1.0 / (1.0 - knee));
        let k = vdivq_f32(
            vfmaq_n_f32(
                vdupq_n_f32(knee),
                vdivq_f32(x, vaddq_f32(one, x)),
                1.0 - knee,
            ),
            d,
        );
        let blend = |o: float32x4_t| vfmaq_f32(g, vsubq_f32(o, g), k);
        (
            vbslq_f32(need, blend(o0), o0),
            vbslq_f32(need, blend(o1), o1),
            vbslq_f32(need, blend(o2), o2),
        )
    }

    /// Four interleaved RGB pixels → three four-lane channels.
    #[inline(always)]
    #[allow(unsafe_op_in_unsafe_fn)]
    pub(super) unsafe fn load_rgb3(p: &[[f32; 3]; 4]) -> (float32x4_t, float32x4_t, float32x4_t) {
        // SAFETY: `p` is exactly 12 contiguous f32, the shape vld3q reads.
        let v = unsafe { vld3q_f32(p.as_ptr() as *const f32) };
        (v.0, v.1, v.2)
    }

    /// Three four-lane channels → four interleaved RGB pixels.
    #[inline(always)]
    #[allow(unsafe_op_in_unsafe_fn)]
    pub(super) unsafe fn store_rgb3(
        o: &mut [[f32; 3]],
        r: float32x4_t,
        g: float32x4_t,
        b: float32x4_t,
    ) {
        // SAFETY: `o` has four pixels, 12 contiguous f32, the shape vst3q writes.
        unsafe { vst3q_f32(o.as_mut_ptr() as *mut f32, float32x4x3_t(r, g, b)) };
    }
}

/// The hoisted render must reproduce [`Renderer::output`] of
/// [`Renderer::positive_at`] pixel for pixel, on both encoders, with and
/// without a look, and with and without a dodge & burn map.
#[cfg(test)]
mod tests {
    use super::*;
    use crate::engine::curve::ChannelLevels;
    use crate::engine::settings::Lut;

    pub(super) fn levels() -> Levels {
        [
            ChannelLevels {
                lo: 0.10,
                hi: 1.00,
                mid: 0.50,
                bow: 0.15,
            },
            ChannelLevels {
                lo: 0.12,
                hi: 1.10,
                mid: 0.58,
                bow: 0.0,
            },
            ChannelLevels {
                lo: 0.15,
                hi: 1.25,
                mid: 0.66,
                bow: -0.2,
            },
        ]
    }

    /// A small frame with a ramp, a scatter and a few out-of-range densities.
    fn negative(n: usize, local: bool) -> Negative {
        let mut state = 0x9e37_79b9u32;
        let mut next = || {
            state = state.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            (state >> 8) as f32 / (1u32 << 24) as f32
        };
        let mut data: Vec<[f32; 3]> = (0..n)
            .map(|i| {
                let t = i as f32 / n as f32;
                [t * 3.0 - 0.5, next() * 4.0 - 1.0, next() * 1.5 - 0.25]
            })
            .collect();
        data.push([-0.5; 3]);
        data.push([4.5; 3]);
        data.push([0.0; 3]);
        let mut neg = Negative::new(data.len(), 1, data);
        if local {
            neg.local = Some(
                (0..neg.data.len())
                    .map(|i| match i % 5 {
                        0 => 0.0,
                        1 => 0.75,
                        2 => -0.5,
                        3 => 1.5,
                        _ => -1.25,
                    })
                    .collect(),
            );
        }
        neg
    }

    #[cfg(not(target_arch = "aarch64"))]
    fn same(a: [f32; 3], b: [f32; 3]) -> bool {
        (0..3).all(|c| (a[c] - b[c]).abs() <= 1e-7)
    }

    /// The aarch64 path is exact to the output's tolerance, not to the bit:
    /// the transfer curves there are polynomial instead of interpolated.
    #[cfg(target_arch = "aarch64")]
    fn same(a: [f32; 3], b: [f32; 3]) -> bool {
        (0..3).all(|c| (a[c] - b[c]).abs() < 2e-5)
    }

    #[test]
    fn render_matches_the_per_pixel_reference() {
        let n = 777;
        for &lut in Lut::ALL {
            for strength in [0.0, 40.0, 100.0] {
                for post_saturation in [3, 5, 8] {
                    let s = Settings {
                        lut,
                        lut_strength: strength,
                        post_saturation,
                        ..Settings::default()
                    };
                    for space in [
                        OutputSpace::Srgb,
                        OutputSpace::AdobeRgb,
                        OutputSpace::ProPhoto,
                    ] {
                        let r = Renderer::new(&s, Some(&levels()), space);
                        for with_local in [false, true] {
                            let neg = negative(n, with_local);
                            let got = r.render(&neg, 0.0);
                            let want: Vec<[f32; 3]> = neg
                                .data
                                .iter()
                                .enumerate()
                                .map(|(i, d)| {
                                    let ev = neg.local.as_ref().map_or(0.0, |l| l[i]);
                                    r.output(r.positive_at(*d, ev))
                                })
                                .collect();
                            assert_eq!(got.len(), want.len());
                            for (i, (g, w)) in got.iter().zip(&want).enumerate() {
                                assert!(
                                    same(*g, *w),
                                    "{lut:?} {strength} {post_saturation} {space:?} local {with_local} px {i}: {g:?} != {w:?}"
                                );
                            }
                        }
                    }
                }
            }
        }
    }

    /// `without_local` drops the dodge & burn map, and the unconverted view
    /// never draws it either.
    #[test]
    fn render_without_local_matches_a_bare_frame() {
        let s = Settings {
            lut: Lut::Frontier,
            lut_strength: 100.0,
            ..Settings::default()
        };
        let neg = negative(555, true);
        let bare = Negative::new(neg.width, neg.height, neg.data.clone());
        let with = Renderer::new(&s, Some(&levels()), OutputSpace::Srgb);
        let plain = Renderer::new(&s, Some(&levels()), OutputSpace::Srgb).without_local();
        let a = with.render(&neg, 0.0);
        let b = plain.render(&neg, 0.0);
        let c = plain.render(&bare, 0.0);
        assert_eq!(b, c);
        assert!(a.iter().zip(&b).any(|(x, y)| !same(*x, *y)));
        let raw = Renderer::new(&s, None, OutputSpace::Srgb).render(&neg, 0.0);
        let bare_raw = Renderer::new(&s, None, OutputSpace::Srgb).render(&bare, 0.0);
        assert_eq!(raw, bare_raw);
    }
}

/// The 4-wide transfer curves and the 4-wide look, against their scalar
/// references. aarch64 only: the rest of the code has no NEON path.
#[cfg(all(test, target_arch = "aarch64"))]
mod neon_tests {
    use std::arch::aarch64::*;

    use super::*;
    use crate::engine::settings::Lut;

    fn load(x: [f32; 4]) -> float32x4_t {
        // SAFETY: four contiguous f32.
        unsafe { vld1q_f32(x.as_ptr()) }
    }

    fn store(v: float32x4_t) -> [f32; 4] {
        let mut out = [0.0f32; 4];
        // SAFETY: four contiguous f32.
        unsafe { vst1q_f32(out.as_mut_ptr(), v) };
        out
    }

    /// Every transfer curve is within 1e-6 of the exact `color` function,
    /// including just outside 0..1, over 100,000 points each.
    #[test]
    fn transfer_curves_match_color() {
        let mut worst = [0.0f32; 3];
        for i in 0..=100_000 {
            let x = -0.1 + 1.2 * i as f32 / 100_000.0;
            let v = load([x, x, x, x]);
            // SAFETY: NEON is baseline on aarch64.
            let (d, e, p) = unsafe {
                (
                    store(neon::srgb_decode_f32x4(v)),
                    store(neon::srgb_encode_f32x4(v)),
                    store(neon::prophoto_encode_f32x4(v)),
                )
            };
            for lane in 0..4 {
                worst[0] = worst[0].max((d[lane] - color::srgb_decode(x)).abs());
                worst[1] = worst[1].max((e[lane] - color::srgb_encode(x)).abs());
                worst[2] = worst[2].max((p[lane] - color::prophoto_encode(x)).abs());
            }
        }
        assert!(worst[0] < 1e-6, "srgb_decode {:.3e}", worst[0]);
        assert!(worst[1] < 1e-6, "srgb_encode {:.3e}", worst[1]);
        assert!(worst[2] < 1e-6, "prophoto_encode {:.3e}", worst[2]);
    }

    /// Four-at-a-time HSV and the full look match [`Look::apply`] to 1e-5 on
    /// edges, greys and primaries, for every look, strength and saturation.
    #[test]
    fn apply4_matches_apply() {
        let pixels = [
            [0.0f32, 0.0, 0.0],
            [1.0, 1.0, 1.0],
            [0.5, 0.5, 0.5],
            [1.0, 0.0, 0.0],
            [0.0, 1.0, 0.0],
            [0.0, 0.0, 1.0],
            [0.75, 0.5, 0.25],
            [0.25, 0.5, 0.75],
            [0.9, 0.2, 0.1],
            [0.1, 0.8, 0.3],
        ];
        for &lut in Lut::ALL {
            for strength in [0.0, 40.0, 100.0] {
                for post_saturation in [1, 5, 8, 10] {
                    let s = Settings {
                        lut,
                        lut_strength: strength,
                        post_saturation,
                        ..Settings::default()
                    };
                    let l = Look::new(&s);
                    for quad in pixels.chunks_exact(4) {
                        let (r, g, b) = (
                            load([quad[0][0], quad[1][0], quad[2][0], quad[3][0]]),
                            load([quad[0][1], quad[1][1], quad[2][1], quad[3][1]]),
                            load([quad[0][2], quad[1][2], quad[2][2], quad[3][2]]),
                        );
                        // SAFETY: NEON is baseline on aarch64.
                        let (r, g, b) = unsafe { l.apply4_soa(r, g, b) };
                        let got = [store(r), store(g), store(b)];
                        for lane in 0..4 {
                            let want = l.apply(quad[lane]);
                            for c in 0..3 {
                                let e = (got[c][lane] - want[c]).abs();
                                assert!(
                                    e < 1e-5,
                                    "{lut:?} {strength} {post_saturation} {quad:?} lane {lane}: {:.2e}",
                                    e
                                );
                            }
                        }
                    }
                }
            }
        }
    }

    /// Temporary stage split of the 16 MP render (single thread).
    #[test]
    #[ignore]
    fn stage_bench() {
        use std::hint::black_box;
        use std::time::Instant;
        const N: usize = 16_777_216;
        let mut state = 0x9e37_79b9u32;
        let mut next = || {
            state = state.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            (state >> 8) as f32 / (1u32 << 24) as f32
        };
        let data: Vec<[f32; 3]> = (0..N)
            .map(|_| [next() * 1.6 - 0.3, next() * 1.6 - 0.3, next() * 1.6 - 0.3])
            .collect();
        let s = Settings::default();
        let r = Renderer::new(&s, Some(&super::tests::levels()), OutputSpace::Srgb);
        let lut = r.lut.tables();
        let p: Vec<[f32; 3]> = data.iter().map(|d| lut.apply_rgb(*d)).collect();
        let mut acc = 0.0f32;
        let t = Instant::now();
        for d in &data {
            acc += lut.apply_rgb(*d)[1];
        }
        println!("print {:.1} ms", t.elapsed().as_secs_f64() * 1e3);
        let t = Instant::now();
        for q in p.chunks_exact(4) {
            let a: &[[f32; 3]; 4] = q.try_into().unwrap();
            let (rr, gg, bb) = unsafe { neon::load_rgb3(a) };
            let (rr, gg, bb) = unsafe { r.look.apply4_soa(rr, gg, bb) };
            let mut o = [[0.0f32; 3]; 4];
            unsafe { neon::store_rgb3(&mut o, rr, gg, bb) };
            acc += o[0][1];
        }
        println!("look4 {:.1} ms", t.elapsed().as_secs_f64() * 1e3);
        let t = Instant::now();
        for q in p.chunks_exact(4) {
            let a: &[[f32; 3]; 4] = q.try_into().unwrap();
            let (rr, gg, bb) = unsafe { neon::load_rgb3(a) };
            let (rr, gg, bb) = r.output4::<neon::Srgb>(rr, gg, bb);
            let mut o = [[0.0f32; 3]; 4];
            unsafe { neon::store_rgb3(&mut o, rr, gg, bb) };
            acc += o[0][1];
        }
        println!("output4 {:.1} ms", t.elapsed().as_secs_f64() * 1e3);
        let t = Instant::now();
        for q in p.chunks_exact(4) {
            let a: &[[f32; 3]; 4] = q.try_into().unwrap();
            let (rr, gg, bb) = unsafe { neon::load_rgb3(a) };
            let (rr, gg, bb) = unsafe { r.look.apply4_soa(rr, gg, bb) };
            let (rr, gg, bb) = r.output4::<neon::Srgb>(rr, gg, bb);
            let mut o = [[0.0f32; 3]; 4];
            unsafe { neon::store_rgb3(&mut o, rr, gg, bb) };
            acc += o[0][1];
        }
        println!("look+output {:.1} ms", t.elapsed().as_secs_f64() * 1e3);
        println!("[{:e}]", black_box(acc));
    }

    /// `cargo test --release neon_bench_render -- --ignored --nocapture`.
    /// The scalar reference (exact output) against the 4-wide NEON frame
    /// loop over 16 MP, best of three.
    #[test]
    #[ignore]
    fn neon_bench_render() {
        use std::hint::black_box;
        use std::time::Instant;

        const N: usize = 16_777_216;
        let mut state = 0x9e37_79b9u32;
        let mut next = || {
            state = state.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            (state >> 8) as f32 / (1u32 << 24) as f32
        };
        let data: Vec<[f32; 3]> = (0..N)
            .map(|_| [next() * 1.6 - 0.3, next() * 1.6 - 0.3, next() * 1.6 - 0.3])
            .collect();
        let neg = Negative::new(N, 1, data);
        let s = Settings::default();
        let r = Renderer::new(&s, Some(&super::tests::levels()), OutputSpace::Srgb);
        let (mut old, mut new) = (0.0f32, 0.0f32);
        let (mut dt_old, mut dt_new) = (f64::INFINITY, f64::INFINITY);
        for _ in 0..3 {
            // The hoisted scalar table loop (the previous renderer), then the
            // 4-wide NEON loop, both on the same rayon pool.
            let t = Instant::now();
            for p in r.render_scalar(&neg, None) {
                old += p[1];
            }
            dt_old = dt_old.min(t.elapsed().as_secs_f64());
            let t = Instant::now();
            for p in r.render(&neg, 0.0) {
                new += p[1];
            }
            dt_new = dt_new.min(t.elapsed().as_secs_f64());
        }
        for (label, dt, acc) in [("scalar", dt_old, old), ("4-wide", dt_new, new)] {
            println!(
                "{label}: {:.1} ms for 16 MP ({:.2} ns/px) [{:e}]",
                dt * 1e3,
                dt * 1e9 / N as f64,
                black_box(acc)
            );
        }
        println!("speedup x{:.2}", dt_old / dt_new);
    }
}
