//! The monotone cubic tone curve through the profile knots, and the
//! hue-preserving RGB tone application.

use super::super::profiles::KNOTS;

/// Monotone cubic (Fritsch–Carlson) through the knots, continuing smoothly
/// towards black below 0 and towards paper white above 1. The slopes and
/// tangents depend only on the knots, so a table build computes them once
/// and evaluates all its samples through [`Self::at`].
pub(in crate::engine::curve) struct ToneCurve {
    k: [f64; KNOTS],
    h: f64,
    tangent: [f64; KNOTS],
}

impl ToneCurve {
    pub(in crate::engine::curve) fn new(k: &[f64; KNOTS]) -> Self {
        let h = 1.0 / (KNOTS - 1) as f64;
        let mut d = [0.0; KNOTS - 1];
        for i in 0..KNOTS - 1 {
            d[i] = (k[i + 1] - k[i]) / h;
        }
        let tangent = std::array::from_fn(|i| {
            if i == 0 {
                d[0]
            } else if i == KNOTS - 1 {
                d[KNOTS - 2]
            } else if d[i - 1] * d[i] <= 0.0 {
                0.0
            } else {
                2.0 / (1.0 / d[i - 1] + 1.0 / d[i])
            }
        });
        Self { k: *k, h, tangent }
    }

    pub(in crate::engine::curve) fn at(&self, x: f64) -> f64 {
        let k = &self.k;
        let h = self.h;
        if x <= 0.0 {
            let s = self.tangent[0].max(1e-6);
            return if k[0] > 1e-6 {
                k[0] * (s * x / k[0]).exp()
            } else {
                (s * x).max(0.0)
            };
        }
        if x >= 1.0 {
            let room = (1.0 - k[KNOTS - 1]).max(1e-6);
            let s = self.tangent[KNOTS - 1].max(1e-6);
            return 1.0 - room * (-s * (x - 1.0) / room).exp();
        }
        let i = ((x / h) as usize).min(KNOTS - 2);
        let t = (x - i as f64 * h) / h;
        let (m0, m1) = (self.tangent[i] * h, self.tangent[i + 1] * h);
        let (t2, t3) = (t * t, t * t * t);
        (2.0 * t3 - 3.0 * t2 + 1.0) * k[i]
            + (t3 - 2.0 * t2 + t) * m0
            + (-2.0 * t3 + 3.0 * t2) * k[i + 1]
            + (t3 - t2) * m1
    }
}

/// A tone curve `f` applied to a colour as Lightroom applies a master
/// curve (the DNG spec's RGBTone): to the largest and the smallest channel,
/// with the middle one kept at its place between them. A grey gets `f`
/// exactly; a colour keeps its hue where curving each channel on its own
/// would crush the weak channels in a toe or shoulder and pull it towards
/// a primary.
#[inline(always)]
pub(in crate::engine::curve) fn rgb_tone(x: [f32; 3], f: impl Fn(f32) -> f32) -> [f32; 3] {
    let (hi, lo) = if x[0] >= x[1] { (0, 1) } else { (1, 0) };
    let (hi, mid, lo) = if x[2] > x[hi] {
        (2, hi, lo)
    } else if x[2] < x[lo] {
        (hi, lo, 2)
    } else {
        (hi, 2, lo)
    };
    let ohi = f(x[hi]);
    let olo = f(x[lo]);
    let span = x[hi] - x[lo];
    let mid_v = if span > 1e-6 {
        olo + (ohi - olo) * (x[mid] - x[lo]) / span
    } else {
        ohi
    };
    let mut o = [0.0f32; 3];
    o[hi] = ohi;
    o[lo] = olo;
    o[mid] = mid_v;
    o
}
