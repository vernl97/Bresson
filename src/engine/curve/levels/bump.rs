//! The highlight and shadow tone bumps, and the slope limit that keeps a
//! bump from folding the tone curve.

use std::collections::HashMap;
use std::sync::{Mutex, OnceLock};

/// Smooth bump on 0..1, zero at both ends and 1 at its peak `a / (a + 2)`.
/// Flat at 1, so a highlight bump leaves the white end's slope alone instead
/// of folding the brightest tones together. The peak normalisation depends
/// only on the exponent, so it is computed once per curve rather than at
/// every table entry.
#[derive(Debug, Clone, Copy)]
pub(super) struct Bump {
    a: f64,
    max: f64,
}

impl Bump {
    /// Highlight bump; `range` 1..=10 widens it towards the midtones.
    pub(super) fn new(range: f64) -> Self {
        let a = 2.0 + (11.0 - range.clamp(1.0, 10.0)) * 0.8;
        let peak = a / (a + 2.0);
        let max = peak.powf(a) * (1.0 - peak).powi(2);
        Self { a, max }
    }

    pub(super) fn highlight(&self, x: f64) -> f64 {
        if x <= 0.0 || x >= 1.0 {
            return 0.0;
        }
        x.powf(self.a) * (1.0 - x).powi(2) / self.max
    }

    pub(super) fn shadow(&self, x: f64) -> f64 {
        if x <= 0.0 || x >= 1.0 {
            return 0.0;
        }
        let y = 1.0 - x;
        if y <= 0.0 || y >= 1.0 {
            return 0.0;
        }
        y.powf(self.a) * (1.0 - y).powi(2) / self.max
    }
}

/// Steepest slope of [`Bump::highlight`] at `range`: an amount above its
/// reciprocal would fold the tone curve. Ranges repeat across channels and
/// settings, so memoise the 256-step scan.
fn bump_steepness(range: f64) -> f64 {
    static CACHE: OnceLock<Mutex<HashMap<u64, f64>>> = OnceLock::new();
    let key = range.to_bits();
    let cache = CACHE.get_or_init(|| Mutex::new(HashMap::new()));
    if let Ok(map) = cache.lock()
        && let Some(&v) = map.get(&key)
    {
        return v;
    }
    const N: usize = 256;
    let bump = Bump::new(range);
    let steepness = (0..N)
        .map(|i| {
            let (a, b) = (i as f64 / N as f64, (i + 1) as f64 / N as f64);
            (bump.highlight(b) - bump.highlight(a)).abs() * N as f64
        })
        .fold(0.0, f64::max);
    if let Ok(mut map) = cache.lock() {
        map.insert(key, steepness);
    }
    steepness
}

/// A bump amount limited so the curve keeps a tenth of its slope.
pub(super) fn unfolded(amount: f64, range: f64) -> f64 {
    if amount == 0.0 {
        return amount;
    }
    let max = 0.9 / bump_steepness(range);
    amount.clamp(-max, max)
}
