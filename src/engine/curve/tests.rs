use super::levels::ChannelCurve;
use super::lut::{HDR_HEADROOM, HDR_KNEE, lerp_table};
use super::*;
use crate::engine::settings::ToneProfile;

fn levels() -> Levels {
    [
        ChannelLevels {
            lo: 0.10,
            hi: 1.00,
            mid: 0.50,
            bow: 0.0,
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
            bow: 0.0,
        },
    ]
}

/// The HDR gain leaves the print below the knee alone, never falls, stays
/// within the headroom, and lifts paper white and beyond for every profile.
#[test]
fn hdr_gain_lifts_only_the_highlights() {
    for &p in ToneProfile::ALL {
        let s = Settings {
            tone_profile: p,
            ..Settings::default()
        };
        let lut = CurveLut::new(&levels(), &s);
        let g = lut.hdr_gain_table();
        let max = 2f32.powf(HDR_HEADROOM);
        for i in 0..LUT_SIZE {
            assert!(g[i] >= 1.0 && g[i] <= max + 1e-4, "{p:?} at {i}: {}", g[i]);
            if i > 0 {
                assert!(g[i] >= g[i - 1], "{p:?} falls at {i}");
            }
            if lut.profile[i] < HDR_KNEE {
                assert_eq!(g[i], 1.0, "{p:?} below the knee at {i}");
            }
        }
        assert!(CurveLut::gain_at(&g, 1.0) > 1.0, "{p:?} at white");
        assert!(CurveLut::gain_at(&g, 1.5) > 1.5, "{p:?} beyond white");
        assert_eq!(CurveLut::gain_at(&g, 0.5), 1.0, "{p:?} mid grey");
    }
}

fn mid_grey(l: &Levels, c: usize) -> f32 {
    (l[c].lo + (l[c].hi - l[c].lo) * 0.5) as f32
}

/// A bowed channel still maps its ends to 0 and 1, stays monotone
/// beyond them, and reads a grey on its curve as the green value.
#[test]
fn bowed_levels_follow_the_neutral_curve() {
    for q in [-0.4, 0.3] {
        let l = ChannelLevels {
            lo: 0.2,
            hi: 1.4,
            mid: 0.8,
            bow: q,
        };
        assert!(l.normalise(0.2).abs() < 1e-9 && (l.normalise(1.4) - 1.0).abs() < 1e-9);
        let mut prev = f64::MIN;
        for i in -20..=140 {
            let x = l.normalise(i as f64 * 0.01);
            assert!(x > prev, "bow {q}: not monotone at {i}");
            prev = x;
        }
        for x in [-0.2, 0.1, 0.5, 0.9, 1.3] {
            let d = l.density(x);
            assert!((l.normalise(d) - x).abs() < 1e-9, "bow {q} at {x}");
        }
        let d = l.lo + (l.hi - l.lo) * ((1.0 + q) * 0.3 - q * 0.09);
        assert!((l.normalise(d) - 0.3).abs() < 1e-9, "bow {q}");
    }
}

#[test]
fn negative_prints_thin_dark_and_dense_light() {
    let l = levels();
    let lut = CurveLut::new(&l, &Settings::default());
    for c in 0..3 {
        assert!(lut.apply(c, l[c].lo as f32) < 0.1, "black end");
        assert!(lut.apply(c, l[c].hi as f32) > 0.9, "white end");
        assert!(lut.apply(c, 0.4) < lut.apply(c, 0.7));
    }
}

#[test]
fn tone_profile_keeps_the_hue_of_saturated_shadows() {
    let l = levels();
    let lut = CurveLut::new(&l, &Settings::default());
    // A grey prints as each channel's own curve.
    let g = std::array::from_fn(|c| mid_grey(&l, c));
    let p = lut.apply_rgb(g);
    for c in 0..3 {
        assert!((p[c] - lut.apply(c, g[c])).abs() < 1e-3, "{p:?}");
    }
    // A yellow-green keeps where its red sits between blue and green;
    // its strongest and weakest channels print as on their own.
    let d = [0.5, 0.75, 0.4];
    let x: [f32; 3] = std::array::from_fn(|c| lerp_table(&lut.tone[c], CurveLut::index(d[c])));
    let place = |v: [f32; 3]| (v[0] - v[2]) / (v[1] - v[2]);
    let p = lut.apply_rgb(d);
    assert!((place(p) - place(x)).abs() < 1e-3, "{p:?} {x:?}");
    for c in [1, 2] {
        assert!((p[c] - lut.apply(c, d[c])).abs() < 1e-5, "{p:?}");
    }
}

#[test]
fn normalised_mid_prints_mid_grey_in_every_channel() {
    let l = levels();
    let s = Settings {
        tone_profile: ToneProfile::AllSoft,
        ..Settings::default()
    };
    let lut = CurveLut::new(&l, &s);
    let y: Vec<f32> = (0..3).map(|c| lut.apply(c, mid_grey(&l, c))).collect();
    // Every channel lands on the same value: the slopes are matched.
    assert!(
        (y[0] - y[1]).abs() < 1e-3 && (y[1] - y[2]).abs() < 1e-3,
        "{y:?}"
    );
}

#[test]
fn print_exposure_behaves_like_paper() {
    let l = levels();
    let at = |ev: f32| {
        let s = Settings {
            print_exposure: ev,
            ..Settings::default()
        };
        CurveLut::new(&l, &s).apply(1, mid_grey(&l, 1))
    };
    let m = at(0.0);
    assert!(at(1.0) > m && at(-1.0) < m);
    assert!(at(2.0) > at(1.0));
    // Extremes saturate towards paper white / max black, but never flip.
    assert!(at(5.0) > 0.95);
    assert!(at(-5.0) < 0.05);
}

#[test]
fn warm_temp_reduces_blue() {
    let l = levels();
    let s0 = Settings::default();
    let s1 = Settings {
        wb_temp: 10.0,
        ..s0.clone()
    };
    let d = mid_grey(&l, 2);
    assert!(CurveLut::new(&l, &s1).apply(2, d) < CurveLut::new(&l, &s0).apply(2, d));
}

#[test]
fn eyedropper_neutralises_the_sample() {
    let l = levels();
    let s = Settings::default();
    // A grey with a cast: green and blue a little dense.
    let d = [0.5, 0.65, 0.78];
    let (t, n) = eyedropper_wb(d, &l, &s).unwrap();
    let s = Settings {
        wb_temp: t,
        wb_tint: n,
        ..s
    };
    let lut = CurveLut::new(&l, &s);
    let y: Vec<f32> = (0..3).map(|c| lut.apply(c, d[c] as f32)).collect();
    assert!(
        (y[0] - y[1]).abs() < 2e-3 && (y[0] - y[2]).abs() < 2e-3,
        "{y:?}"
    );
}

#[test]
fn extreme_tone_settings_stay_monotonic() {
    let l = levels();
    let s = Settings {
        highlights: 50.0,
        shadows: -50.0,
        whites: 100.0,
        blacks: -100.0,
        contrast: 50.0,
        high_cyan: 75.0,
        shadow_temp: -75.0,
        ..Settings::default()
    };
    let lut = CurveLut::new(&l, &s);
    for c in 0..3 {
        assert!(lut.lut[c].windows(2).all(|w| w[1] >= w[0]));
    }
}

/// Whites and Blacks pulled together at full travel, with Glow and Fade on
/// top, flatten the print but never invert it.
#[test]
fn whites_and_blacks_never_invert_the_curve() {
    let l = levels();
    let s = Settings {
        whites: -100.0,
        blacks: 100.0,
        glow: 50.0,
        fade: 50.0,
        ..Settings::default()
    };
    for c in 0..3 {
        let cc = ChannelCurve::new(&l, &s, c);
        assert!(cc.tone(l[c].hi) > cc.tone(l[c].lo));
    }
}

/// Lights, Darks, Glow, Fade and toning at full travel never fold the
/// curve: the raw tone keeps rising, before `monotonic` would flatten it.
#[test]
fn tone_bumps_never_fold_the_curve() {
    let l = levels();
    for v in [-1.0f32, 1.0] {
        for range in [1.0, 5.0, 10.0] {
            let s = Settings {
                highlights: 50.0 * v,
                shadows: -50.0 * v,
                glow: 50.0 * v,
                fade: 50.0 * v,
                high_cyan: 75.0 * v,
                high_temp: -75.0 * v,
                shadow_tint: 75.0 * v,
                high_range: range,
                shadow_range: range,
                ..Settings::default()
            };
            for c in 0..3 {
                let cc = ChannelCurve::new(&l, &s, c);
                let (lo, hi) = (l[c].lo, l[c].hi);
                let mut prev = f64::MIN;
                for i in 0..=1000 {
                    let t = cc.tone(lo + (hi - lo) * i as f64 / 1000.0);
                    assert!(t > prev, "{v} range {range} channel {c} at {i}");
                    prev = t;
                }
            }
        }
    }
}

/// Range saturation scales the cyan / magenta / yellow tint around its
/// mean: -100 % gives only the neutral brightness part, +100 % doubles the
/// colour part, for mids, highlights and shadows alike.
#[test]
fn range_saturation_scales_tint_around_its_mean() {
    let l = levels();
    let assert_same = |a: &Settings, b: &Settings| {
        let (a, b) = (CurveLut::new(&l, a), CurveLut::new(&l, b));
        for c in 0..3 {
            for i in 0..LUT_SIZE {
                assert!(
                    (a.lut[c][i] - b.lut[c][i]).abs() < 1e-6,
                    "channel {c} at {i}: {} != {}",
                    a.lut[c][i],
                    b.lut[c][i]
                );
            }
        }
    };
    assert_same(
        &Settings {
            mid_cyan: 60.0,
            mid_sat: -100.0,
            ..Settings::default()
        },
        &Settings {
            mid_cyan: 20.0,
            mid_tint: 20.0,
            mid_temp: 20.0,
            ..Settings::default()
        },
    );
    assert_same(
        &Settings {
            mid_cyan: 60.0,
            mid_sat: 100.0,
            ..Settings::default()
        },
        &Settings {
            mid_cyan: 100.0,
            mid_tint: -20.0,
            mid_temp: -20.0,
            ..Settings::default()
        },
    );
    assert_same(
        &Settings {
            high_temp: 60.0,
            high_sat: 100.0,
            ..Settings::default()
        },
        &Settings {
            high_cyan: -20.0,
            high_tint: -20.0,
            high_temp: 100.0,
            ..Settings::default()
        },
    );
    assert_same(
        &Settings {
            shadow_tint: -60.0,
            shadow_sat: -100.0,
            ..Settings::default()
        },
        &Settings {
            shadow_cyan: -20.0,
            shadow_tint: -20.0,
            shadow_temp: -20.0,
            ..Settings::default()
        },
    );
    assert_same(
        &Settings {
            master_cyan: 60.0,
            master_sat: -100.0,
            ..Settings::default()
        },
        &Settings {
            master_cyan: 20.0,
            master_tint: 20.0,
            master_temp: 20.0,
            ..Settings::default()
        },
    );
    assert_same(
        &Settings {
            master_cyan: 60.0,
            master_sat: 100.0,
            ..Settings::default()
        },
        &Settings {
            master_cyan: 100.0,
            master_tint: -20.0,
            master_temp: -20.0,
            ..Settings::default()
        },
    );
    assert_same(
        &Settings {
            master_temp: 25.0,
            ..Settings::default()
        },
        &Settings {
            filtration: [0.0, 0.0, 25.0],
            ..Settings::default()
        },
    );
}

/// Lights and Darks move the upper and lower midtones by about a tenth
/// and leave black and white where they are.
#[test]
fn lights_and_darks_move_their_midtones() {
    let l = levels();
    let tone = |s: &Settings, x: f64| ChannelCurve::new(&l, s, 1).tone(l[1].density(x));
    let s0 = Settings::default();
    let lights = Settings {
        highlights: 50.0,
        ..s0.clone()
    };
    let darks = Settings {
        shadows: 50.0,
        ..s0.clone()
    };
    let lift = |s: &Settings, x: f64| tone(s, x) - tone(&s0, x);
    assert!((lift(&lights, 0.77) - 0.10).abs() < 0.01);
    assert!((lift(&darks, 0.23) - 0.10).abs() < 0.01);
    assert!(lift(&lights, 0.25).abs() < 0.01 && lift(&darks, 0.75).abs() < 0.01);
    for s in [&lights, &darks] {
        assert!(lift(s, 0.0).abs() < 1e-9 && lift(s, 1.0).abs() < 1e-9);
    }
}

/// Contrast ±50 steepen and flatten the midtones by the same factor.
#[test]
fn contrast_is_symmetric_in_slope() {
    let l = levels();
    let slope = |c: f32| {
        let s = Settings {
            contrast: c,
            ..Settings::default()
        };
        let cc = ChannelCurve::new(&l, &s, 1);
        cc.tone(l[1].density(0.55)) - cc.tone(l[1].density(0.45))
    };
    let (up, flat, down) = (slope(50.0), slope(0.0), slope(-50.0));
    assert!((up / flat - flat / down).abs() < 1e-6, "{up} {flat} {down}");
    assert!((up / flat - 1.75).abs() < 1e-6);
}
