//! Colour science helpers (NLPColorV3.lua): RGB working spaces, transfer
//! functions, HSV/HSL and minimal ICC profile generation.
//!
//! The working space is **MelissaRGB**: ProPhoto primaries and D50 white point
//! (NLPColorV3's MelissaRGB `toXYZ` is the D50 ProPhoto matrix) with the sRGB
//! tone response — the space Lightroom's tone curves operate in.

mod icc;
mod lab;
mod matrix;
mod output;
#[cfg(test)]
mod tests;
mod transfer;

pub use icc::{Trc, icc_for, make_icc};
#[cfg(test)]
pub use lab::{delta_e2000, rgb_to_lab, xyz_to_lab};
pub use lab::{hsv_to_rgb, lab_to_xyz, luma, rgb_to_hsv, wrap_deg};
pub use matrix::{
    ADOBE_RGB, D50, MELISSA, Mat3, PROPHOTO, Primaries, SRGB, bradford, mat_inv, mat_mul, mat_vec,
    mul3, rgb_to_rgb, rgb_to_xyz, to_f32, xy_to_xyz,
};
pub use output::{compress_gamut, output_luma, output_transform};
pub use transfer::{
    ADOBE_GAMMA, EncodeLut, LinearZeroLut, adobe_encode_lut, prophoto_encode,
    prophoto_encode_fast_lut, srgb_decode, srgb_decode_fast_lut, srgb_decode_lut, srgb_encode,
    srgb_encode_fast_lut,
};

/// A linear-to-linear matrix and the space's transfer encoder.
pub type OutputTransform = ([[f32; 3]; 3], fn(f32) -> f32);

#[cfg(test)]
mod wrap_tests {
    use super::*;

    /// Bit equality (`-0.0` is not `0.0`), NaN considered equal to NaN.
    fn same(a: f32, b: f32) -> bool {
        a.to_bits() == b.to_bits() || (a.is_nan() && b.is_nan())
    }

    fn check(h: f32) {
        let (got, want) = (wrap_deg(h), h.rem_euclid(360.0));
        assert!(same(got, want), "wrap_deg({h:e}) = {got:e}, want {want:e}");
    }

    #[test]
    fn wrap_deg_matches_rem_euclid() {
        // Dense sweep of the fast-path range.
        for i in -72000..=72000 {
            check(-720.0 + i as f32 * 0.01);
        }
        // Values around zero, where a tiny negative must round up to 360.0.
        for v in [0.0, -0.0, 1e-8, -1e-8, 1e-6, -1e-6, 5e-7, -5e-7, 0.4999] {
            check(v);
        }
        // f32::EPSILON multiples and the wrap boundaries ±360, ±720.
        for n in 1..=64 {
            let e = n as f32 * f32::EPSILON;
            for b in [0.0f32, 360.0, -360.0, 720.0, -720.0] {
                check(b + e);
                check(b - e);
            }
        }
        for b in [360.0f32, -360.0, 720.0, -720.0] {
            for v in [b.next_down(), b, b.next_up(), b - 1e-6, b + 1e-6] {
                check(v);
            }
        }
    }

    #[test]
    fn wrap_deg_falls_back_outside_the_fast_path() {
        for v in [
            3599.0f32,
            -3599.0,
            1e10,
            -1e10,
            f32::INFINITY,
            f32::NEG_INFINITY,
            f32::NAN,
        ] {
            let (got, want) = (wrap_deg(v), v.rem_euclid(360.0));
            assert!(
                got.to_bits() == want.to_bits() || (got.is_nan() && want.is_nan()),
                "wrap_deg({v:e}) = {got:e}, want {want:e}"
            );
        }
    }

    #[test]
    fn rgb_to_hsv_red_sector_matches_rem_euclid() {
        let mut pairs = Vec::new();
        for i in 0..=100 {
            for j in 0..=100 {
                pairs.push((i as f32 / 100.0, j as f32 / 100.0));
            }
        }
        // Channel differences just below zero (0.0 vs -1e-9 in f32 sums).
        for g in [0.0f32, 0.25, 0.5, 0.999] {
            for d in [1e-9f32, 1e-7, 1e-6, 1e-4] {
                pairs.push((g, g + d));
            }
        }
        for (g, b) in pairs {
            let d = 1.0 - g.min(b);
            if d <= 1e-9 {
                continue; // grey: rgb_to_hsv guards d and returns hue 0.
            }
            let x = (g - b) / d;
            let want = 60.0 * x.rem_euclid(6.0);
            let got = rgb_to_hsv([1.0, g, b]).0;
            assert!(same(got, want), "[1, {g}, {b}]: {got:e} vs {want:e}");
        }
    }
}
