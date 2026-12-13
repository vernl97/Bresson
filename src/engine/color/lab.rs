//! HSV/HSL helpers, CIELAB conversion and CIEDE2000.

use super::matrix::xy_to_xyz;
#[cfg(test)]
use super::matrix::{Primaries, mat_vec, rgb_to_xyz};

// ---- HSV / HSL -----------------------------------------------------------------

/// `h.rem_euclid(360.0)` without libm's `fmod` (a few percent of export CPU).
///
/// One or two conditional add/subtracts cover ±720°, which is all the HSV
/// paths produce; anything else (including NaN and infinities) falls back to
/// `rem_euclid`. Bit-exact with it: for `-360 <= h < 0` the remainder is `h`
/// itself and `rem_euclid` adds 360 once, rounding exactly like `h + 360.0`
/// (so a tiny negative like `-1e-8` wraps to `360.0`, as before), and
/// likewise `h + 720.0` for `-720 <= h < -360`. An exact negative multiple of
/// 360 keeps `rem_euclid`'s negative zero.
#[inline]
pub fn wrap_deg(h: f32) -> f32 {
    if (0.0..360.0).contains(&h) {
        h
    } else if (-360.0..0.0).contains(&h) {
        if h == -360.0 { -0.0 } else { h + 360.0 }
    } else if (360.0..720.0).contains(&h) {
        h - 360.0
    } else if (-720.0..-360.0).contains(&h) {
        if h == -720.0 { -0.0 } else { h + 720.0 }
    } else {
        h.rem_euclid(360.0)
    }
}

/// Returns (hue degrees 0..360, saturation 0..1, value 0..1). Gray → hue 0.
#[inline]
pub fn rgb_to_hsv(c: [f32; 3]) -> (f32, f32, f32) {
    let mx = c[0].max(c[1]).max(c[2]);
    let mn = c[0].min(c[1]).min(c[2]);
    let d = mx - mn;
    let s = if mx > 0.0 { d / mx } else { 0.0 };
    let h = if d <= 1e-9 {
        0.0
    } else if mx == c[0] {
        // The difference / range is in [-1, 1], so `rem_euclid(6.0)` is just
        // one conditional add (identical, `fmod` is exact here).
        let x = (c[1] - c[2]) / d;
        60.0 * (if x < 0.0 { x + 6.0 } else { x })
    } else if mx == c[1] {
        60.0 * ((c[2] - c[0]) / d + 2.0)
    } else {
        60.0 * ((c[0] - c[1]) / d + 4.0)
    };
    (h, s, mx)
}

#[inline]
pub fn hsv_to_rgb(h: f32, s: f32, v: f32) -> [f32; 3] {
    if s <= 0.0 {
        return [v, v, v];
    }
    let h = wrap_deg(h) / 60.0;
    let i = h.floor();
    let f = h - i;
    let p = v * (1.0 - s);
    let q = v * (1.0 - s * f);
    let t = v * (1.0 - s * (1.0 - f));
    match i as i32 {
        0 => [v, t, p],
        1 => [q, v, p],
        2 => [p, v, t],
        3 => [p, q, v],
        4 => [t, p, v],
        _ => [v, p, q],
    }
}

/// Rec.709-ish luminance on encoded values (used for display helpers / sharpening).
#[inline]
pub fn luma(c: [f32; 3]) -> f32 {
    0.2126 * c[0] + 0.7152 * c[1] + 0.0722 * c[2]
}

// ---- CIELAB ------------------------------------------------------------------

/// XYZ (relative to `white`, Y = 1) → CIELAB.
#[cfg(test)]
pub fn xyz_to_lab(xyz: [f64; 3], white: [f64; 2]) -> [f64; 3] {
    let w = xy_to_xyz(white);
    let f = |t: f64| {
        if t > 216.0 / 24389.0 {
            t.cbrt()
        } else {
            (24389.0 / 27.0 * t + 16.0) / 116.0
        }
    };
    let [fx, fy, fz] = [f(xyz[0] / w[0]), f(xyz[1] / w[1]), f(xyz[2] / w[2])];
    [116.0 * fy - 16.0, 500.0 * (fx - fy), 200.0 * (fy - fz)]
}

/// CIELAB → XYZ (relative to `white`, Y = 1).
pub fn lab_to_xyz(lab: [f64; 3], white: [f64; 2]) -> [f64; 3] {
    let w = xy_to_xyz(white);
    let fy = (lab[0] + 16.0) / 116.0;
    let fx = fy + lab[1] / 500.0;
    let fz = fy - lab[2] / 200.0;
    let inv = |f: f64| {
        if f.powi(3) > 216.0 / 24389.0 {
            f.powi(3)
        } else {
            (116.0 * f - 16.0) * 27.0 / 24389.0
        }
    };
    [inv(fx) * w[0], inv(fy) * w[1], inv(fz) * w[2]]
}

/// Linear RGB in `p` → CIELAB under `p`'s white.
#[cfg(test)]
pub fn rgb_to_lab(p: &Primaries, rgb: [f64; 3]) -> [f64; 3] {
    xyz_to_lab(mat_vec(&rgb_to_xyz(p), rgb), p.white)
}

/// CIEDE2000 colour difference.
#[cfg(test)]
pub fn delta_e2000(a: [f64; 3], b: [f64; 3]) -> f64 {
    use std::f64::consts::PI;
    let (l1, a1, b1) = (a[0], a[1], a[2]);
    let (l2, a2, b2) = (b[0], b[1], b[2]);
    let c_bar = ((a1 * a1 + b1 * b1).sqrt() + (a2 * a2 + b2 * b2).sqrt()) / 2.0;
    let g = 0.5 * (1.0 - (c_bar.powi(7) / (c_bar.powi(7) + 25f64.powi(7))).sqrt());
    let (a1p, a2p) = (a1 * (1.0 + g), a2 * (1.0 + g));
    let (c1p, c2p) = ((a1p * a1p + b1 * b1).sqrt(), (a2p * a2p + b2 * b2).sqrt());
    let hue = |b: f64, a: f64| {
        if a == 0.0 && b == 0.0 {
            0.0
        } else {
            b.atan2(a).rem_euclid(2.0 * PI)
        }
    };
    let (h1p, h2p) = (hue(b1, a1p), hue(b2, a2p));
    let dl = l2 - l1;
    let dc = c2p - c1p;
    let dh = if c1p * c2p == 0.0 {
        0.0
    } else {
        let d = h2p - h1p;
        if d > PI {
            d - 2.0 * PI
        } else if d < -PI {
            d + 2.0 * PI
        } else {
            d
        }
    };
    let dhh = 2.0 * (c1p * c2p).sqrt() * (dh / 2.0).sin();
    let l_bar = (l1 + l2) / 2.0;
    let c_bar_p = (c1p + c2p) / 2.0;
    let h_bar = if c1p * c2p == 0.0 {
        h1p + h2p
    } else if (h1p - h2p).abs() <= PI {
        (h1p + h2p) / 2.0
    } else if h1p + h2p < 2.0 * PI {
        (h1p + h2p + 2.0 * PI) / 2.0
    } else {
        (h1p + h2p - 2.0 * PI) / 2.0
    };
    let t = 1.0 - 0.17 * (h_bar - PI / 6.0).cos()
        + 0.24 * (2.0 * h_bar).cos()
        + 0.32 * (3.0 * h_bar + PI / 30.0).cos()
        - 0.20 * (4.0 * h_bar - 63.0 * PI / 180.0).cos();
    let d_theta = 30.0 * (-((h_bar.to_degrees() - 275.0) / 25.0).powi(2)).exp();
    let rc = 2.0 * (c_bar_p.powi(7) / (c_bar_p.powi(7) + 25f64.powi(7))).sqrt();
    let sl = 1.0 + 0.015 * (l_bar - 50.0).powi(2) / (20.0 + (l_bar - 50.0).powi(2)).sqrt();
    let sc = 1.0 + 0.045 * c_bar_p;
    let sh = 1.0 + 0.015 * c_bar_p * t;
    let rt = -(2.0 * d_theta.to_radians()).sin() * rc;
    ((dl / sl).powi(2) + (dc / sc).powi(2) + (dhh / sh).powi(2) + rt * (dc / sc) * (dhh / sh))
        .sqrt()
}
