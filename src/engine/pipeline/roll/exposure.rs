use super::super::Analysis;
use crate::engine::decode;

/// Snap to thirds of a stop.
pub(crate) fn round_ev(ev: f64) -> f64 {
    let base = ev.floor();
    let f = ev - base;
    if f <= 1.0 / 6.0 {
        base
    } else if f <= 0.5 {
        base + 1.0 / 3.0
    } else if f <= 5.0 / 6.0 {
        base + 2.0 / 3.0
    } else {
        base + 1.0
    }
}

/// `log2(N²/t) + log2(iso/100)`, rounded to thirds.
pub fn exposure_value(t: f64, n: f64, iso: f64) -> f64 {
    round_ev((n * n / t).log2() + (iso / 100.0).log2())
}

/// The frame's exposure value from its EXIF.
pub fn frame_ev(info: &decode::SourceInfo) -> Option<f64> {
    info.exposure.map(|[t, n, iso]| exposure_value(t, n, iso))
}

/// The most frequent exposure (ties go to the first frame).
pub fn common_ev(frames: &[Analysis]) -> Option<f64> {
    let evs: Vec<Option<f64>> = frames.iter().map(|a| a.ev).collect();
    common_ev_values(&evs)
}

/// [`common_ev`] over the exposures alone (known before analysis runs).
pub(crate) fn common_ev_values(evs: &[Option<f64>]) -> Option<f64> {
    let evs: Vec<f64> = evs.iter().copied().flatten().collect();
    let count = |e: f64| evs.iter().filter(|&&x| (x - e).abs() < 1e-9).count();
    evs.iter()
        .copied()
        .fold(None, |best: Option<f64>, e| match best {
            Some(b) if count(b) >= count(e) => Some(b),
            _ => Some(e),
        })
}

/// Largest exposure difference from the common one; above 1 EV the app
/// asks whether to continue without exposure data.
pub fn ev_spread(frames: &[Analysis], common: f64) -> f64 {
    let evs: Vec<Option<f64>> = frames.iter().map(|a| a.ev).collect();
    ev_spread_values(&evs, common)
}

/// [`ev_spread`] over the exposures alone.
pub(crate) fn ev_spread_values(evs: &[Option<f64>], common: f64) -> f64 {
    evs.iter()
        .filter_map(|&e| e)
        .map(|e| (e - common).abs())
        .fold(0.0, f64::max)
}

/// Density offset of a scan made `ev` stops from the common exposure: one
/// stop less light reads `log10 2` denser against a shared base.
pub(crate) fn ev_density(ev: f64) -> f64 {
    ev * std::f64::consts::LOG10_2
}
