//! The transfer curves, matrix and gamut compression of
//! [`super::Renderer::output`] as pure arithmetic in four lanes: no lookup
//! table in the output stage, so the print's tables keep the caches to
//! themselves.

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
unsafe fn cheb<const N: usize>(coef: &[f32; N], lo: f32, hi: f32, q: float32x4_t) -> float32x4_t {
    let a = 2.0 / (hi - lo);
    let b = -(lo + hi) / (hi - lo);
    // t = q * a + b
    let t = vfmaq_n_f32(vdupq_n_f32(b), q, a);
    let mut acc = vdupq_n_f32(coef[N - 1]);
    let mut i = N - 1;
    while i > 0 {
        i -= 1;
        acc = vfmaq_f32(vdupq_n_f32(coef[i]), acc, t);
    }
    acc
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
