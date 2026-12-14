use rayon::prelude::*;

use super::Negative;
use super::Renderer;
use super::{neon, neon_ops};
use crate::engine::color;
use crate::engine::curve;
use crate::engine::settings::OutputSpace;

impl Renderer {
    /// The scalar, exact output stage: the transfer curves at full
    /// precision, the matrix, gamut compression, then the encoder.
    #[cfg(target_arch = "aarch64")]
    #[inline]
    pub(super) fn output_exact(&self, mel_enc: [f32; 3]) -> [f32; 3] {
        let lin = mel_enc.map(color::srgb_decode);
        let o = color::compress_gamut(color::mul3(&self.out_m, lin), self.out_luma);
        let enc: fn(f32) -> f32 = match self.space {
            OutputSpace::Srgb => color::srgb_encode,
            OutputSpace::AdobeRgb => |v| v.max(0.0).powf(1.0 / color::ADOBE_GAMMA),
            OutputSpace::ProPhoto => color::prophoto_encode,
        };
        o.map(enc)
    }

    /// The four-wide aarch64 frame loop: 4 pixels per quad, 1024 per rayon
    /// task, the look and the output stage fed in structure-of-arrays form
    /// with no memory round trip between them.
    #[cfg(target_arch = "aarch64")]
    pub(super) fn render_neon(&self, neg: &Negative, local: Option<&[f32]>) -> Vec<[f32; 3]> {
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
        let look = self.converted && !self.look.params().2;
        match (self.converted && local.is_some(), look) {
            (false, false) => self.render_neon_mode::<E, false, false>(neg, local),
            (false, true) => self.render_neon_mode::<E, false, true>(neg, local),
            (true, false) => self.render_neon_mode::<E, true, false>(neg, local),
            (true, true) => self.render_neon_mode::<E, true, true>(neg, local),
        }
    }

    /// The frame loop specialised on whether dodge & burn shifts the print
    /// (`SHIFT`) and whether the look runs (`LOOK`): both are resolved for
    /// the whole frame instead of branching per pixel/quad.
    #[cfg(target_arch = "aarch64")]
    fn render_neon_mode<E: neon::Encode, const SHIFT: bool, const LOOK: bool>(
        &self,
        neg: &Negative,
        local: Option<&[f32]>,
    ) -> Vec<[f32; 3]> {
        const TASK: usize = 1024;
        let lut = self.lut.tables();
        let n = neg.data.len();
        // Allocate without zero-filling: every slot is written below.
        let mut out: Vec<[f32; 3]> = Vec::with_capacity(n);
        let spare = out.spare_capacity_mut();
        spare
            .par_chunks_mut(TASK)
            .enumerate()
            .for_each(|(task, dst)| {
                let start = task * TASK;
                let src = &neg.data[start..start + dst.len()];
                let local = local.unwrap_or(&[]);
                let ev = if SHIFT {
                    &local[start..start + dst.len()]
                } else {
                    &[][..]
                };
                // A density straight through the hoisted print tables.
                let print = |k: usize| -> [f32; 3] {
                    if SHIFT {
                        lut.apply_rgb_shifted(src[k], ev[k] * curve::PRINT_TONE_PER_STOP)
                    } else {
                        lut.apply_rgb(src[k])
                    }
                };
                // Four positives through the look and the output stage in
                // four lanes, and straight into the frame.
                let run = |o: *mut [f32; 3], d: [[f32; 3]; 4]| {
                    // SAFETY: NEON is baseline on aarch64; these are
                    // register-only operations on four pixels.
                    let (mut r, mut g, mut b) = unsafe { neon_ops::load_rgb3(&d) };
                    if LOOK {
                        (r, g, b) = unsafe { self.look.apply4_soa(r, g, b) };
                    }
                    let (r, g, b) = self.output4::<E>(r, g, b);
                    unsafe { neon_ops::store_rgb3_ptr(o, r, g, b) };
                };
                let base = dst.as_mut_ptr().cast::<[f32; 3]>();
                let mut i = 0;
                // Two quads at a time: eight independent print lookups give
                // the core more misses to overlap than one quad does.
                while i + 8 <= dst.len() {
                    let p0 = [print(i), print(i + 1), print(i + 2), print(i + 3)];
                    let p1 = [print(i + 4), print(i + 5), print(i + 6), print(i + 7)];
                    // SAFETY: `i + 8 <= dst.len()`, both quads are in bounds
                    // and written before `set_len`.
                    unsafe {
                        run(base.add(i), p0);
                        run(base.add(i + 4), p1);
                    }
                    i += 8;
                }
                if i + 4 <= dst.len() {
                    let p = [print(i), print(i + 1), print(i + 2), print(i + 3)];
                    // SAFETY: `i + 4 <= dst.len()`.
                    unsafe { run(base.add(i), p) };
                    i += 4;
                }
                // The final task may end on a partial quad (and frames of
                // fewer than four pixels are all remainder): exact scalars.
                while i < dst.len() {
                    let p = print(i);
                    let p = if LOOK { self.look.apply(p) } else { p };
                    dst[i].write(self.output_exact(p));
                    i += 1;
                }
            });
        // SAFETY: every chunk covered the whole spare capacity above.
        unsafe { out.set_len(n) };
        out
    }

    /// The 4-wide output stage: decode, matrix, gamut compression, encode.
    #[cfg(target_arch = "aarch64")]
    #[inline(always)]
    pub(super) fn output4<E: neon::Encode>(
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
            let or = neon_ops::mul_row(m[0], lr, lg, lb);
            let og = neon_ops::mul_row(m[1], lr, lg, lb);
            let ob = neon_ops::mul_row(m[2], lr, lg, lb);
            let (or, og, ob) = neon_ops::compress_gamut4(or, og, ob, self.out_luma);
            E::encode(or, og, ob)
        }
    }
}
