//! Colour science helpers (NLPColorV3.lua): RGB working spaces, transfer
//! functions, HSV/HSL and minimal ICC profile generation.
//!
//! The working space is **MelissaRGB**: ProPhoto primaries and D50 white point
//! (NLPColorV3's MelissaRGB `toXYZ` is the D50 ProPhoto matrix) with the sRGB
//! tone response — the space Lightroom's tone curves operate in.

pub type Mat3 = [[f64; 3]; 3];

mod icc;
mod output;
#[cfg(test)]
mod tests;

pub use icc::{Trc, icc_for, make_icc};
pub use output::{compress_gamut, output_luma, output_transform};

pub const D65: [f64; 2] = [0.3127, 0.3290];
pub const D50: [f64; 2] = [0.3457, 0.3585];

#[derive(Clone, Copy, Debug)]
pub struct Primaries {
    pub r: [f64; 2],
    pub g: [f64; 2],
    pub b: [f64; 2],
    pub white: [f64; 2],
}

pub const SRGB: Primaries = Primaries {
    r: [0.64, 0.33],
    g: [0.30, 0.60],
    b: [0.15, 0.06],
    white: D65,
};
pub const ADOBE_RGB: Primaries = Primaries {
    r: [0.64, 0.33],
    g: [0.21, 0.71],
    b: [0.15, 0.06],
    white: D65,
};
pub const PROPHOTO: Primaries = Primaries {
    r: [0.7347, 0.2653],
    g: [0.1596, 0.8404],
    b: [0.0366, 0.0001],
    white: D50,
};
pub const MELISSA: Primaries = PROPHOTO;

pub fn xy_to_xyz(xy: [f64; 2]) -> [f64; 3] {
    [xy[0] / xy[1], 1.0, (1.0 - xy[0] - xy[1]) / xy[1]]
}

pub fn mat_mul(a: &Mat3, b: &Mat3) -> Mat3 {
    let mut m = [[0.0; 3]; 3];
    for i in 0..3 {
        for j in 0..3 {
            m[i][j] = (0..3).map(|k| a[i][k] * b[k][j]).sum();
        }
    }
    m
}

pub fn mat_vec(m: &Mat3, v: [f64; 3]) -> [f64; 3] {
    [
        m[0][0] * v[0] + m[0][1] * v[1] + m[0][2] * v[2],
        m[1][0] * v[0] + m[1][1] * v[1] + m[1][2] * v[2],
        m[2][0] * v[0] + m[2][1] * v[1] + m[2][2] * v[2],
    ]
}

pub fn mat_inv(m: &Mat3) -> Mat3 {
    let det = m[0][0] * (m[1][1] * m[2][2] - m[1][2] * m[2][1])
        - m[0][1] * (m[1][0] * m[2][2] - m[1][2] * m[2][0])
        + m[0][2] * (m[1][0] * m[2][1] - m[1][1] * m[2][0]);
    let d = if det.abs() < 1e-12 { 1e-12 } else { det };
    [
        [
            (m[1][1] * m[2][2] - m[1][2] * m[2][1]) / d,
            (m[0][2] * m[2][1] - m[0][1] * m[2][2]) / d,
            (m[0][1] * m[1][2] - m[0][2] * m[1][1]) / d,
        ],
        [
            (m[1][2] * m[2][0] - m[1][0] * m[2][2]) / d,
            (m[0][0] * m[2][2] - m[0][2] * m[2][0]) / d,
            (m[0][2] * m[1][0] - m[0][0] * m[1][2]) / d,
        ],
        [
            (m[1][0] * m[2][1] - m[1][1] * m[2][0]) / d,
            (m[0][1] * m[2][0] - m[0][0] * m[2][1]) / d,
            (m[0][0] * m[1][1] - m[0][1] * m[1][0]) / d,
        ],
    ]
}

/// RGB → XYZ matrix for a set of primaries (relative to its own white).
pub fn rgb_to_xyz(p: &Primaries) -> Mat3 {
    let (r, g, b) = (xy_to_xyz(p.r), xy_to_xyz(p.g), xy_to_xyz(p.b));
    let m = [[r[0], g[0], b[0]], [r[1], g[1], b[1]], [r[2], g[2], b[2]]];
    let s = mat_vec(&mat_inv(&m), xy_to_xyz(p.white));
    [
        [m[0][0] * s[0], m[0][1] * s[1], m[0][2] * s[2]],
        [m[1][0] * s[0], m[1][1] * s[1], m[1][2] * s[2]],
        [m[2][0] * s[0], m[2][1] * s[1], m[2][2] * s[2]],
    ]
}

/// Bradford chromatic adaptation matrix from white `src` to `dst`.
pub fn bradford(src: [f64; 2], dst: [f64; 2]) -> Mat3 {
    const B: Mat3 = [
        [0.8951, 0.2664, -0.1614],
        [-0.7502, 1.7135, 0.0367],
        [0.0389, -0.0685, 1.0296],
    ];
    let s = mat_vec(&B, xy_to_xyz(src));
    let d = mat_vec(&B, xy_to_xyz(dst));
    let diag = [
        [d[0] / s[0], 0.0, 0.0],
        [0.0, d[1] / s[1], 0.0],
        [0.0, 0.0, d[2] / s[2]],
    ];
    mat_mul(&mat_inv(&B), &mat_mul(&diag, &B))
}

/// Matrix converting linear RGB in `from` to linear RGB in `to` (with Bradford adaptation).
pub fn rgb_to_rgb(from: &Primaries, to: &Primaries) -> Mat3 {
    let m = rgb_to_xyz(from);
    let adapt = bradford(from.white, to.white);
    mat_mul(&mat_inv(&rgb_to_xyz(to)), &mat_mul(&adapt, &m))
}

pub fn to_f32(m: &Mat3) -> [[f32; 3]; 3] {
    m.map(|r| r.map(|v| v as f32))
}

#[inline]
pub fn mul3(m: &[[f32; 3]; 3], v: [f32; 3]) -> [f32; 3] {
    [
        m[0][0] * v[0] + m[0][1] * v[1] + m[0][2] * v[2],
        m[1][0] * v[0] + m[1][1] * v[1] + m[1][2] * v[2],
        m[2][0] * v[0] + m[2][1] * v[1] + m[2][2] * v[2],
    ]
}

// ---- Transfer functions ------------------------------------------------------

#[inline]
pub fn srgb_encode(v: f32) -> f32 {
    if v <= 0.003_130_8 {
        12.92 * v.max(0.0)
    } else {
        1.055 * v.powf(1.0 / 2.4) - 0.055
    }
}

#[inline]
pub fn srgb_decode(v: f32) -> f32 {
    if v <= 0.040_45 {
        v / 12.92
    } else {
        ((v + 0.055) / 1.055).powf(2.4)
    }
}

pub const ADOBE_GAMMA: f32 = 563.0 / 256.0;

#[inline]
pub fn prophoto_encode(v: f32) -> f32 {
    if v < 1.0 / 512.0 {
        16.0 * v.max(0.0)
    } else {
        v.powf(1.0 / 1.8)
    }
}

/// Fast encoder via lookup table (input is linear 0..=1, clamped). The
/// first interval is computed exactly: pure power encodings are vertical
/// at 0, where interpolating would lift the deepest shadows.
pub struct EncodeLut {
    table: Vec<f32>,
    f: fn(f32) -> f32,
}

impl EncodeLut {
    const N: usize = 16384;
    pub fn new(f: fn(f32) -> f32) -> Self {
        let table = (0..=Self::N)
            .map(|i| f(i as f32 / Self::N as f32))
            .collect();
        Self { table, f }
    }
    #[inline]
    pub fn get(&self, v: f32) -> f32 {
        let x = v.clamp(0.0, 1.0) * Self::N as f32;
        let i = x as usize;
        if i == 0 {
            return (self.f)(v.max(0.0));
        }
        if i >= Self::N {
            return self.table[Self::N];
        }
        let t = x - i as f32;
        self.table[i] + (self.table[i + 1] - self.table[i]) * t
    }
}

pub fn srgb_decode_lut() -> &'static EncodeLut {
    use std::sync::OnceLock;
    static L: OnceLock<EncodeLut> = OnceLock::new();
    L.get_or_init(|| EncodeLut::new(srgb_decode))
}

// ---- HSV / HSL -----------------------------------------------------------------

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
        60.0 * (((c[1] - c[2]) / d).rem_euclid(6.0))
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
    let h = h.rem_euclid(360.0) / 60.0;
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
#[cfg_attr(not(test), allow(dead_code))]
pub fn rgb_to_lab(p: &Primaries, rgb: [f64; 3]) -> [f64; 3] {
    xyz_to_lab(mat_vec(&rgb_to_xyz(p), rgb), p.white)
}

/// CIEDE2000 colour difference.
#[cfg_attr(not(test), allow(dead_code))]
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

// ---- ICC profiles --------------------------------------------------------------

/// A linear-to-linear matrix and the space's transfer encoder.
pub type OutputTransform = ([[f32; 3]; 3], fn(f32) -> f32);
