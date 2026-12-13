#[cfg(target_arch = "aarch64")]
use std::arch::aarch64::float32x4_t;

#[cfg(target_arch = "aarch64")]
use super::density::Density;

/// The four-wide `log10` the density transform uses: the exponent is split off
/// and `ln(m)` comes from the odd series `2s(1 + s²/3 + s⁴/5 + s⁶/7 + s⁸/9)`
/// with `s = (m − 1)/(m + 1)` over `m ∈ [1/√2, √2)` (where `|s| ≤ 0.172`), so
/// it is accurate to about an ULP over the whole range the transform feeds it
/// and stays strictly monotone.
///
/// `x` must be positive and finite: the transform clamps it to at least `1e-5`.
#[cfg(target_arch = "aarch64")]
#[inline(always)]
pub(super) fn log10_f32x4(x: float32x4_t) -> float32x4_t {
    use std::arch::aarch64::*;
    use std::f32::consts::{LOG10_2, LOG10_E};

    // The sum is `e * LOG10_2 + ln(m) * LOG10_E`.
    // `0x3f80_0000 - bits(1/√2)`: adding it splits the bits into the exponent
    // and a mantissa folded into `[1/√2, √2)`.
    const SPLIT: u32 = 0x3f80_0000 - 0x3f35_04f3;
    // SAFETY: register arithmetic only; no memory is touched.
    unsafe {
        let u = vaddq_u32(vreinterpretq_u32_f32(x), vdupq_n_u32(SPLIT));
        let e = vcvtq_f32_s32(vsubq_s32(
            vreinterpretq_s32_u32(vshrq_n_u32::<23>(u)),
            vdupq_n_s32(127),
        ));
        let m = vreinterpretq_f32_u32(vaddq_u32(
            vandq_u32(u, vdupq_n_u32(0x007f_ffff)),
            vdupq_n_u32(0x3f35_04f3),
        ));
        let one = vdupq_n_f32(1.0);
        let s = vdivq_f32(vsubq_f32(m, one), vaddq_f32(m, one));
        let s2 = vmulq_f32(s, s);
        let mut p = vmulq_n_f32(s2, 1.0 / 9.0);
        p = vfmaq_f32(vdupq_n_f32(1.0 / 7.0), s2, p);
        p = vfmaq_f32(vdupq_n_f32(1.0 / 5.0), s2, p);
        p = vfmaq_f32(vdupq_n_f32(1.0 / 3.0), s2, p);
        p = vfmaq_f32(one, s2, p);
        let ln_m = vmulq_n_f32(vmulq_f32(s, p), 2.0);
        vfmaq_n_f32(vmulq_n_f32(e, LOG10_2), ln_m, LOG10_E)
    }
}

/// `w · v` as one four-wide value, for a row of [`Density::m`] or the
/// monochrome luma.
#[cfg(target_arch = "aarch64")]
#[inline(always)]
fn dot3(w: [f32; 3], r: float32x4_t, g: float32x4_t, b: float32x4_t) -> float32x4_t {
    use std::arch::aarch64::*;
    // SAFETY: register arithmetic only; no memory is touched.
    unsafe { vfmaq_n_f32(vfmaq_n_f32(vmulq_n_f32(r, w[0]), g, w[1]), b, w[2]) }
}

/// `m · v`, four-wide.
#[cfg(target_arch = "aarch64")]
#[inline(always)]
fn mat3(
    m: [[f32; 3]; 3],
    r: float32x4_t,
    g: float32x4_t,
    b: float32x4_t,
) -> (float32x4_t, float32x4_t, float32x4_t) {
    (
        dot3(m[0], r, g, b),
        dot3(m[1], r, g, b),
        dot3(m[2], r, g, b),
    )
}

/// Four pixels of the density transform at once: one deinterleaving load and
/// store, three four-wide `log10`s and matrix rows broadcast to coefficients.
/// `EDIT` and `MONO` are the compile-time modes of [`density1`].
///
/// # Safety
///
/// `src` must be readable and `dst` writable for twelve `f32`s. They may be the
/// same twelve floats (the in-place case), as each pixel is loaded before it is
/// stored.
#[cfg(target_arch = "aarch64")]
#[inline(always)]
pub(super) unsafe fn density4<const EDIT: bool, const MONO: bool>(
    k: &Density,
    src: *const f32,
    dst: *mut f32,
) {
    use std::arch::aarch64::*;
    // SAFETY: the caller promises the twelve floats; the logarithms' inputs are
    // clamped to at least 1e-5, so they are positive and finite.
    unsafe {
        let rgb = vld3q_f32(src);
        let (r, g, b) = (rgb.0, rgb.1, rgb.2);
        let (t0, t1, t2) = mat3(k.to_lin, r, g, b);
        let min = vdupq_n_f32(1e-5);
        let lvl = vdupq_n_f32(k.log_level);
        let d0 = vsubq_f32(lvl, log10_f32x4(vmaxq_f32(t0, min)));
        let d1 = vsubq_f32(lvl, log10_f32x4(vmaxq_f32(t1, min)));
        let d2 = vsubq_f32(lvl, log10_f32x4(vmaxq_f32(t2, min)));
        let (o0, o1, o2) = if EDIT {
            (d0, d1, d2)
        } else if MONO {
            let y = dot3(k.mono, d0, d1, d2);
            (y, y, y)
        } else {
            mat3(k.m, d0, d1, d2)
        };
        vst3q_f32(dst, float32x4x3_t(o0, o1, o2));
    }
}
