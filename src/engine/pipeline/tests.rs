use super::analyze::{MIN_RANGE, analyze_skin, channel_quantiles};
use super::prepare::crosstalk_correction;
use super::roll::{HIGH_CONFIDENCE, lab_trust, round_ev};
use super::*;
use crate::engine::color;
use crate::engine::curve::ChannelLevels;
use crate::engine::decode::{self, SourceImage};
use crate::engine::presets;
use crate::engine::settings::{ImageType, OutputSpace, RollMode, Settings, WbMode};
use crate::engine::sidecar::RollData;

/// A uniquely named temp directory (tag + PID + atomic counter) removed
/// on drop, so parallel or repeated tests never share a path and a
/// failure still leaves zero temp files behind.
struct TempDir(std::path::PathBuf);

impl TempDir {
    fn new(tag: &str) -> Self {
        use std::sync::atomic::{AtomicUsize, Ordering};
        static COUNTER: AtomicUsize = AtomicUsize::new(0);
        let n = COUNTER.fetch_add(1, Ordering::Relaxed);
        let path = std::env::temp_dir().join(format!("{tag}_{}_{n}", std::process::id()));
        std::fs::create_dir_all(&path).unwrap();
        Self(path)
    }

    fn path(&self) -> &std::path::Path {
        &self.0
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

#[test]
fn crosstalk_strength_blends_towards_identity() {
    let mut s = Settings::default();
    // The default is the generic matrix at full strength, as before.
    let generic = crosstalk_correction(&s);
    let inv = color::mat_inv(&C41_CROSSTALK);
    for r in 0..3 {
        let sum: f64 = inv[r].iter().sum();
        for c in 0..3 {
            assert!((generic[r][c] as f64 - inv[r][c] / sum).abs() < 1e-5);
        }
    }
    s.crosstalk_strength = 0.0;
    let off = crosstalk_correction(&s);
    for r in 0..3 {
        for c in 0..3 {
            assert!((off[r][c] - if r == c { 1.0 } else { 0.0 }).abs() < 1e-6);
        }
    }
    s.crosstalk = "kodak_gold_200".into();
    s.crosstalk_strength = 50.0;
    let half = crosstalk_correction(&s);
    let gold = presets::crosstalk_profile("kodak_gold_200").unwrap().matrix;
    assert!(
        (half[0][1] - gold[0][1] * 0.5 / (1.0 + 0.5 * (gold[0].iter().sum::<f32>() - 1.0))).abs()
            < 1e-5
    );
    assert!(
        half.iter()
            .all(|row| (row.iter().sum::<f32>() - 1.0).abs() < 1e-5)
    );
    assert_ne!(Settings::default().analysis_key(), s.analysis_key());
}

#[test]
fn detect_source_from_the_file() {
    use crate::engine::settings::Source;
    let mut src = crate::engine::testchart::negative(0.0).src;
    assert_eq!(detect_source(&src), Source::TifScan);
    src.info.software = "opticfilm 0.1.0".into(); // the scanner driver's own TIFFs
    assert_eq!(detect_source(&src), Source::LinearScan);
    src.info.software.clear();
    src.is_raw = true;
    assert_eq!(detect_source(&src), Source::DigitalCamera);
    src.info.software = "VueScan 9.8.45".into();
    assert_eq!(detect_source(&src), Source::VueScanRaw);
    src.info.software.clear();
    src.info.linear_raw = true;
    assert_eq!(detect_source(&src), Source::VueScanRaw);
}

#[test]
fn levels_find_the_density_range() {
    let data: Vec<[f32; 3]> = (0..1000)
        .map(|i| {
            let v = 0.2 + i as f32 / 999.0;
            [v, v + 0.1, v + 0.3]
        })
        .collect();
    let buf = Negative::new(1000, 1, data);
    let (l, _) = levels_from_buffer(&buf, ImageType::Negative);
    assert!(
        (l[0].lo - 0.2).abs() < 0.01 && (l[0].hi - 1.2).abs() < 0.01,
        "{l:?}"
    );
    assert!((l[2].mid - 1.0).abs() < 0.01, "{l:?}");
}

fn frame(lo: [f64; 3], hi: [f64; 3]) -> Analysis {
    Analysis {
        levels: std::array::from_fn(|c| ChannelLevels {
            lo: lo[c],
            hi: hi[c],
            mid: (lo[c] + hi[c]) / 2.0,
            bow: 0.0,
        }),
        auto_wb: AutoWb::default(),
        base: [1.0; 3],
        key: Settings::default().analysis_key(),
        ev: None,
        axis: None,
        skin: None,
    }
}

fn roll_of(agg: &RollAggregate, frames: usize) -> RollData {
    RollData {
        id: "r".into(),
        levels: agg.levels,
        balance: agg.balance,
        base: [1.0; 3],
        frames,
        excluded: vec![],
        auto_wb: Some(agg.auto_wb),
        common_ev: agg.common_ev,
    }
}

#[test]
fn roll_takes_the_film_slopes_and_drops_outliers() {
    // Six frames of one film at different exposures, and one whose
    // blue is far off (different light, or a different film).
    // Red = 0.9 · green − 0.035, blue = 1.1 · green + 0.035.
    let on_axis = |lo_g: f64, hi_g: f64, blue: f64| {
        frame(
            [0.9 * lo_g - 0.035, lo_g, 1.1 * lo_g + blue],
            [0.9 * hi_g - 0.035, hi_g, 1.1 * hi_g + blue],
        )
    };
    let mut frames: Vec<Analysis> = (0..6)
        .map(|i| {
            let k = i as f64 * 0.05;
            on_axis(0.15 + k, 1.1 + k, 0.035)
        })
        .collect();
    frames.push(on_axis(0.15, 1.1, 0.285));
    let (r, excluded) = aggregate_roll(&frames, None);
    assert_eq!(excluded, vec![6]);
    // Slopes: red 0.9, blue 1.1 of green's span; the median ignores the
    // outlier.
    assert!((r.balance.slope[0] - 0.9).abs() < 1e-6, "{:?}", r.balance);
    assert!((r.balance.slope[2] - 1.1).abs() < 1e-6, "{:?}", r.balance);
    // The roll's axis passes through every regular frame's levels.
    let l = r.balance.levels(frames[3].levels[1]);
    for c in 0..3 {
        assert!((l[c].lo - frames[3].levels[c].lo).abs() < 1e-6, "{l:?}");
    }
}

/// Frames without a neutral axis of their own (a sunset's channel
/// ranges) do not move the film's slopes or the roll's filtration.
#[test]
fn roll_balance_ignores_frames_without_an_axis() {
    let on_axis = |lo_g: f64, hi_g: f64| {
        let mut f = frame(
            [0.9 * lo_g - 0.035, lo_g, 1.1 * lo_g + 0.035],
            [0.9 * hi_g - 0.035, hi_g, 1.1 * hi_g + 0.035],
        );
        f.auto_wb.confidence = 0.8;
        f
    };
    let mut frames: Vec<Analysis> = (0..3)
        .map(|i| on_axis(0.15 + i as f64 * 0.05, 1.1 + i as f64 * 0.05))
        .collect();
    for _ in 0..3 {
        let mut f = frame([0.05, 0.2, 0.4], [1.3, 1.0, 0.9]);
        f.auto_wb.confidence = 0.2;
        frames.push(f);
    }
    let (r, excluded) = aggregate_roll(&frames, None);
    assert!(excluded.is_empty(), "{excluded:?}");
    assert!((r.balance.slope[0] - 0.9).abs() < 1e-6, "{:?}", r.balance);
    assert!((r.balance.slope[2] - 1.1).abs() < 1e-6, "{:?}", r.balance);
    assert!(
        (r.balance.offset[0] + 0.035).abs() < 1e-6,
        "{:?}",
        r.balance
    );
}

#[test]
fn roll_process_modes() {
    let frames = [
        frame([0.10, 0.15, 0.20], [1.00, 1.10, 1.20]),
        frame([0.20, 0.27, 0.36], [1.20, 1.28, 1.42]),
    ];
    let (agg, _) = aggregate_roll(&frames, None);
    let roll = roll_of(&agg, 2);
    let mut s = Settings {
        use_roll: true,
        ..Settings::default()
    };
    let get = |s: &Settings| levels_for(s, Some(&frames[1]), Some(&roll)).unwrap();
    s.roll_mode = RollMode::Darkroom;
    assert_eq!(get(&s), agg.levels);
    s.roll_mode = RollMode::Lab;
    let lab = get(&s);
    // Green is the frame's own range, red and blue on the roll's axis.
    assert_eq!(lab[1].lo, frames[1].levels[1].lo);
    assert_eq!(lab[1].hi, frames[1].levels[1].hi);
    // Too few neutral tones (confidence 0): the roll's balance.
    assert_eq!(lab, agg.balance.levels(frames[1].levels[1]));
    // A frame with a reliable neutral axis prints as it would alone.
    let mut own = frames[1].clone();
    own.auto_wb.confidence = 1.0;
    assert_eq!(levels_for(&s, Some(&own), Some(&roll)).unwrap(), own.levels);
    assert_eq!(
        auto_wb_for(&s, Some(&own), Some(&roll)).unwrap(),
        own.auto_wb
    );
    // Half trusted: halfway between the roll's balance and its own.
    own.auto_wb.confidence = (LOW_CONFIDENCE + HIGH_CONFIDENCE) / 2.0;
    let half = levels_for(&s, Some(&own), Some(&roll)).unwrap();
    for c in 0..3 {
        let want = (lab[c].lo + own.levels[c].lo) / 2.0;
        assert!((half[c].lo - want).abs() < 1e-6, "{half:?}");
    }
    s.use_roll = false;
    assert_eq!(get(&s), frames[1].levels);
}

#[test]
fn lab_keeps_the_fog_of_a_night_frame_neutral() {
    let frames = [
        frame([0.10, 0.15, 0.20], [1.00, 1.10, 1.20]),
        frame([0.20, 0.27, 0.36], [1.20, 1.28, 1.42]),
    ];
    let (agg, _) = aggregate_roll(&frames, None);
    let roll = roll_of(&agg, 2);
    let s = Settings {
        use_roll: true,
        roll_mode: RollMode::Lab,
        ..Settings::default()
    };
    // A thin night frame: mostly fog, its median just above its black
    // end, and no neutral axis. Its black point reads redder than the
    // roll's axis puts it (the scan read the base slightly differently).
    let mut night = frame([0.054, 0.032, -0.001], [0.354, 0.332, 0.299]);
    for (c, l) in night.levels.iter_mut().enumerate() {
        l.mid = [0.061, 0.041, 0.010][c];
    }
    let roll_at = agg.balance.levels(night.levels[1]);
    let lab = levels_for(&s, Some(&night), Some(&roll)).unwrap();
    for c in [0, 2] {
        assert!((lab[c].lo - night.levels[c].lo).abs() < 1e-9, "{lab:?}");
        // The roll's slope is kept: the whole channel moves.
        let shift = night.levels[c].lo - roll_at[c].lo;
        assert!((lab[c].hi - (roll_at[c].hi + shift)).abs() < 1e-9);
        assert!((lab[c].mid - (roll_at[c].mid + shift)).abs() < 1e-9);
    }
    assert_eq!(lab[1], roll_at[1]);
    // A frame with its median mid-range keeps the roll's balance.
    assert_eq!(
        levels_for(&s, Some(&frames[1]), Some(&roll)).unwrap(),
        agg.balance.levels(frames[1].levels[1])
    );
}

#[test]
fn exposure_value_rounds_to_thirds() {
    // f/8, 1/125 s, ISO 100: log2(64 · 125) = 12.97 → 13.
    assert_eq!(exposure_value(1.0 / 125.0, 8.0, 100.0), 13.0);
    assert_eq!(round_ev(10.1), 10.0);
    assert!((round_ev(10.3) - (10.0 + 1.0 / 3.0)).abs() < 1e-12);
    assert!((round_ev(10.7) - (10.0 + 2.0 / 3.0)).abs() < 1e-12);
    assert_eq!(round_ev(10.9), 11.0);
}

#[test]
fn roll_exposure_matching() {
    let third = 1.0 / 3.0;
    let shift = third * std::f64::consts::LOG10_2;
    let mut frames = [
        frame([0.2; 3], [1.2; 3]),
        frame([0.2; 3], [1.2; 3]),
        frame([0.2 + shift; 3], [1.2 + shift; 3]),
    ];
    frames[0].ev = Some(12.0);
    frames[1].ev = Some(12.0);
    frames[2].ev = Some(12.0 + third);
    let c = common_ev(&frames).unwrap();
    assert_eq!(c, 12.0);
    assert!(ev_spread(&frames, c) < 1.0);
    // The +1/3 EV scan reads denser; moved onto the common exposure it
    // matches the others exactly.
    let (agg, excluded) = aggregate_roll(&frames, Some(c));
    assert!(excluded.is_empty());
    assert!((agg.levels[0].lo - 0.2).abs() < 1e-6, "{:?}", agg.levels);
    let roll = roll_of(&agg, 3);
    let s = Settings {
        use_roll: true,
        roll_mode: RollMode::Darkroom,
        ..Settings::default()
    };
    // Rendering that frame moves the roll back onto its own exposure.
    let l = levels_for(&s, Some(&frames[2]), Some(&roll)).unwrap();
    for c in 0..3 {
        assert!((l[c].hi - frames[2].levels[c].hi).abs() < 1e-6, "{l:?}");
    }
    // More than 1 EV apart asks before matching.
    frames[2].ev = Some(13.5);
    assert!(ev_spread(&frames, common_ev(&frames).unwrap()) > 1.0);
}

/// A synthetic colour negative (orange mask, per-channel H&D gamma, so
/// the plain inversion has a colour cast) of a mostly neutral scene.
fn synthetic_negative() -> (SourceImage, Vec<usize>) {
    let (w, h) = (300usize, 200usize);
    let base = [0.92f32, 0.62, 0.38];
    let gamma = [0.58f32, 0.66, 0.74];
    let mut data = vec![[0.0f32; 3]; w * h];
    let mut grey = Vec::new();
    for y in 0..h {
        for x in 0..w {
            let border = x < 10 || x >= w - 10 || y < 10 || y >= h - 10;
            let t = (x - 10.min(x)) as f32 / (w - 20) as f32;
            let scene: Option<[f32; 3]> = if border {
                None
            } else if y < 100 {
                Some([t * t * 0.8 + 0.02; 3])
            } else if y < 150 {
                Some(match (x * 4) / w {
                    0 => [0.45, 0.32, 0.25],
                    1 => [0.12, 0.25, 0.55],
                    2 => [0.15, 0.35, 0.10],
                    _ => [0.60, 0.10, 0.08],
                })
            } else {
                Some([0.18; 3])
            };
            if !border && (160..180).contains(&y) && x > 40 && x < w - 40 {
                grey.push(y * w + x);
            }
            data[y * w + x] = match scene {
                None => base,
                Some(e) => std::array::from_fn(|c| {
                    base[c] * ((e[c] + 0.004) / 0.004).powf(-gamma[c] * 0.42)
                }),
            };
        }
    }
    let src = SourceImage {
        width: w,
        height: h,
        data,
        to_melissa: [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]],
        info: Default::default(),
        as_shot_wb: [1.0; 3],
        is_raw: false,
    };
    (src, grey)
}

fn cast(px: &[[f32; 3]], idx: &[usize]) -> f32 {
    let mut m = [0.0f32; 3];
    for &i in idx {
        for c in 0..3 {
            m[c] += px[i][c] / idx.len() as f32;
        }
    }
    (m[0] - m[1]).abs() + (m[2] - m[1]).abs()
}

#[test]
fn auto_neutral_keeps_greys_neutral() {
    let (src, grey) = synthetic_negative();
    let s = Settings {
        lut: crate::engine::settings::Lut::None,
        ..Default::default()
    };
    let base = resolve_base(&src, &s, None);
    let neg = prepare_negative(&src, &s, base);
    let a = analyze(&neg, &s, base, None);
    let (t, n) = wb_for_mode(WbMode::AutoNeutral, &a.auto_wb).unwrap();
    let mut wb = s.clone();
    wb.wb_temp = t;
    wb.wb_tint = n;
    let px = Renderer::new(&wb, Some(&a.levels), OutputSpace::Srgb).render(&neg, 0.0);
    let after = cast(&px, &grey);
    assert!(after < 0.01, "auto WB {:?}: cast {after}", (t, n));
}

/// A smooth density ramp renders to a smooth 16-bit gradient.
#[test]
fn gradients_stay_smooth_in_16_bit() {
    let l = [ChannelLevels {
        lo: 0.1,
        hi: 1.2,
        mid: 0.6,
        bow: 0.0,
    }; 3];
    let n = 65536;
    let neg = Negative::new(
        n,
        1,
        (0..n)
            .map(|i| [(0.1 + 1.1 * i as f64 / (n - 1) as f64) as f32; 3])
            .collect(),
    );
    let s = chart_settings();
    for space in [
        OutputSpace::Srgb,
        OutputSpace::AdobeRgb,
        OutputSpace::ProPhoto,
    ] {
        let px = Renderer::new(&s, Some(&l), space).render(&neg, 0.0);
        let q: Vec<u16> = px.iter().map(|p| (p[1] * 65535.0).round() as u16).collect();
        let levels = q.windows(2).filter(|w| w[0] != w[1]).count();
        let jump = q.windows(2).map(|w| w[1].abs_diff(w[0])).max().unwrap();
        assert!(levels > 30000, "{space:?}: only {levels} distinct steps");
        assert!(jump < 40, "{space:?}: jump of {jump} / 65535");
    }
}

/// A scan saved in Adobe RGB or ProPhoto, with its profile embedded,
/// reads as the same densities as its linear pixels in that space.
#[test]
fn tagged_scans_read_in_their_profile() {
    let chart = crate::engine::testchart::negative(0.0);
    let dir = TempDir::new("nlp_icc");
    let write = |name: &str, space: OutputSpace| {
        let p = dir.path().join(name);
        let (m, enc) = color::output_transform(space);
        let px: Vec<[f32; 3]> = chart
            .src
            .data
            .iter()
            .map(|v| color::mul3(&m, color::mul3(&chart.src.to_melissa, *v)).map(enc))
            .collect();
        let icc = color::icc_for(space);
        crate::engine::export::write_tiff(
            &p,
            chart.src.width,
            chart.src.height,
            &px,
            true,
            false,
            &icc,
            &Default::default(),
            &Default::default(),
        )
        .unwrap();
        decode::load(&p, None).unwrap()
    };
    let adobe = write("adobe.tif", OutputSpace::AdobeRgb);
    let pro = write("prophoto.tif", OutputSpace::ProPhoto);
    assert!(adobe.info.icc_trc && pro.info.icc_trc);
    let s = Settings::default();
    let density = |src: &SourceImage| prepare_negative(src, &s, resolve_base(src, &s, None));
    for (name, src, space, prim) in [
        (
            "Adobe RGB",
            &adobe,
            OutputSpace::AdobeRgb,
            &color::ADOBE_RGB,
        ),
        ("ProPhoto", &pro, OutputSpace::ProPhoto, &color::PROPHOTO),
    ] {
        // The same linear pixels, handed over in that space directly.
        let (m, _) = color::output_transform(space);
        let mut lin = chart.src.clone();
        for v in &mut lin.data {
            *v = color::mul3(&m, color::mul3(&chart.src.to_melissa, *v));
        }
        lin.to_melissa = color::to_f32(&color::rgb_to_rgb(prim, &color::MELISSA));
        let truth = density(&lin);
        let d = density(src);
        let worst = chart
            .patches
            .iter()
            .map(|p| {
                let i = p.pixels[0];
                (0..3)
                    .map(|c| (d.data[i][c] - truth.data[i][c]).abs())
                    .fold(0.0f32, f32::max)
            })
            .fold(0.0f32, f32::max);
        assert!(worst < 0.01, "{name}: density differs by {worst}");
    }
}

/// The same negative scanned to a linear and to a gamma-encoded TIFF
/// gives the same densities once the source says which it is.
#[test]
fn linear_scans_read_as_linear() {
    use crate::engine::settings::Source;
    let chart = crate::engine::testchart::negative(0.0);
    let dir = TempDir::new("nlp_linear");
    let write = |name: &str, f: fn(f32) -> f32| {
        let p = dir.path().join(name);
        let px: Vec<[f32; 3]> = chart
            .src
            .data
            .iter()
            .map(|v| color::mul3(&chart.src.to_melissa, *v).map(f))
            .collect();
        let icc = color::icc_for(OutputSpace::Srgb);
        crate::engine::export::write_tiff(
            &p,
            chart.src.width,
            chart.src.height,
            &px,
            true,
            false,
            &icc,
            &Default::default(),
            &Default::default(),
        )
        .unwrap();
        decode::load(&p, None).unwrap()
    };
    let encoded = write("encoded.tif", color::srgb_encode);
    let linear = write("linear.tif", |v| v);
    let density = |src: &SourceImage, source: Source| {
        let s = Settings {
            source,
            ..Settings::default()
        };
        prepare_negative(src, &s, resolve_base(src, &s, None))
    };
    let a = density(&encoded, Source::TifScan);
    let b = density(&linear, Source::LinearScan);
    let worst = a
        .data
        .iter()
        .zip(&b.data)
        .map(|(x, y)| (0..3).map(|c| (x[c] - y[c]).abs()).fold(0.0f32, f32::max))
        .fold(0.0f32, f32::max);
    assert!(worst < 0.01, "density differs by {worst}");
    // Read as sRGB, the linear file's densities come out about 2.2× too large.
    let wrong = density(&linear, Source::TifScan);
    let p = chart.patches[21].pixels[0];
    assert!(wrong.data[p][1] > a.data[p][1] * 1.5);
}

#[test]
fn base_is_zero_density() {
    let (src, _) = synthetic_negative();
    let s = Settings::default();
    let base = resolve_base(&src, &s, None);
    let neg = prepare_negative(&src, &s, base);
    // The border is unexposed base.
    assert!(
        neg.data[0].iter().all(|d| d.abs() < 0.02),
        "{:?}",
        neg.data[0]
    );
    // Image areas are denser.
    assert!(neg.data[150 * 300 + 150].iter().all(|d| *d > 0.1));
}

/// A nearly unexposed frame (Budapest-p raw0028: 0.1 D of fog and
/// grain) prints dark rather than stretched into full-range noise; a
/// frame with a real density range keeps it.
#[test]
fn nearly_unexposed_frames_print_dark() {
    let frame = |range: f32| {
        let (w, h) = (200usize, 100usize);
        let data = (0..w * h)
            .map(|i| {
                let (x, y) = ((i % w) as f32, (i / w) as f32);
                let t = x / w as f32 * 0.8 + 0.2 * ((x / 3.0).sin() * (y / 5.0).cos() * 0.5 + 0.5);
                [range * t * 0.9, range * t, range * t * 1.1]
            })
            .collect();
        Negative::new(w, h, data)
    };
    let (l, _) = levels_from_buffer(&frame(0.1), ImageType::Negative);
    assert!(l[1].hi - l[1].lo >= MIN_RANGE - 1e-9, "{l:?}");
    let s = chart_settings();
    let px = Renderer::new(&s, Some(&l), OutputSpace::Srgb).render(&frame(0.1), 0.0);
    let mut g: Vec<f32> = px.iter().map(|p| p[1]).collect();
    g.sort_by(f32::total_cmp);
    assert!(g[g.len() / 2] < 0.3, "median {}", g[g.len() / 2]);
    let (l, _) = levels_from_buffer(&frame(0.8), ImageType::Negative);
    assert!(l[1].hi - l[1].lo < 0.8, "{l:?}");
}

/// A scanner that exposes every frame for itself reads one frame's base
/// brighter than the next (Budapest-p: up to 3×, unevenly by channel).
/// Against the roll's base, a frame scanned brighter must still read no
/// image thinner than the base: a night scene is mostly that thin, and
/// pixels thinner than the base are dropped as flare (it printed black).
#[test]
fn roll_base_follows_each_frames_scan_exposure() {
    // The other frames are scanned darker, so no value passes white
    // (clipped pixels are not read as base).
    let (bright, _) = synthetic_negative();
    let s = Settings::default();
    let mut dim = bright.clone();
    let gain = [1.5f32, 1.7, 1.6];
    for p in dim.data.iter_mut() {
        *p = std::array::from_fn(|c| p[c] / gain[c]);
    }
    let own = resolve_base(&dim, &s, None);
    let roll = roll_base(&[own, own, resolve_base(&bright, &s, None)]);
    let thinnest = |src: &SourceImage, base: [f32; 3]| {
        prepare_negative(src, &s, base)
            .data
            .iter()
            .flatten()
            .fold(f32::MAX, |a, &d| a.min(d))
    };
    let base = resolve_base(&bright, &s, Some(roll));
    assert!(thinnest(&bright, base) > -0.01, "base {base:?}");
    // The roll's base as it is reads the whole frame thinner.
    assert!(thinnest(&bright, roll) < -0.15);
    // Frames scanned at the roll's exposure keep the roll's base.
    let base = resolve_base(&dim, &s, Some(roll));
    assert!((0..3).all(|c| (base[c] - roll[c]).abs() < 1e-6), "{base:?}");
}

#[test]
fn edit_only_skips_analysis() {
    let (src, _) = synthetic_negative();
    let s = Settings {
        image_type: ImageType::EditOnly,
        ..Default::default()
    };
    let base = resolve_base(&src, &s, None);
    let neg = prepare_negative(&src, &s, base);
    let a = analyze(&neg, &s, base, None);
    assert_eq!(a.levels, edit_only_levels());
    assert_eq!(a.auto_wb, AutoWb::default());
}

/// Convert a test chart the way the app does: analyse, apply the auto
/// WB of the frame's (or roll's) WB mode, render to sRGB.
fn convert_chart(
    chart: &crate::engine::testchart::Chart,
    s: &Settings,
    a: &Analysis,
    roll: Option<&RollData>,
) -> Vec<[f32; 3]> {
    let neg = prepare_negative(&chart.src, s, a.base);
    let mut s = s.clone();
    s.use_roll = roll.is_some();
    let wb = auto_wb_for(&s, Some(a), roll).unwrap();
    if let Some((t, n)) = wb_for_mode(s.wb_mode, &wb) {
        (s.wb_temp, s.wb_tint) = (t, n);
    }
    let l = levels_for(&s, Some(a), roll).unwrap();
    Renderer::new(&s, Some(&l), OutputSpace::Srgb).render(&neg, 0.0)
}

fn chart_settings() -> Settings {
    Settings {
        lut: crate::engine::settings::Lut::None,
        ..Settings::default()
    }
}

/// A dodge stroke prints what it covers fully exactly as more print time would,
/// leaves the rest untouched, and doesn't change the analysis.
#[test]
fn dodge_and_burn_is_local_print_time() {
    let chart = crate::engine::testchart::negative(0.0);
    let s = chart_settings();
    let stroke = crate::engine::settings::BurnStroke {
        points: vec![[0.5, 0.5]],
        radius: 0.2,
        feather: 0.0,
        flow: 100.0,
        ev: 1.0,
        erase: false,
    };
    let dodged = Settings {
        burn: vec![stroke],
        ..chart_settings()
    };
    let a = analyse_chart(&chart, &s);
    assert_eq!(a.levels, analyse_chart(&chart, &dodged).levels);
    let render = |s: &Settings| {
        let neg = prepare_negative(&chart.src, s, a.base);
        (
            Renderer::new(s, Some(&a.levels), OutputSpace::Srgb).render(&neg, 0.0),
            neg,
        )
    };
    let (plain, _) = render(&s);
    let (lit, _) = render(&Settings {
        print_exposure: 1.0,
        ..chart_settings()
    });
    let (out, neg) = render(&dodged);
    let local = neg.local.as_ref().expect("the stroke's map");
    let (mut inside, mut outside) = (0, 0);
    for k in 0..out.len() {
        let want = if local[k] >= 0.999 {
            inside += 1;
            lit[k]
        } else if local[k] == 0.0 {
            outside += 1;
            plain[k]
        } else {
            continue;
        };
        for c in 0..3 {
            assert!((out[k][c] - want[c]).abs() < 1e-4, "pixel {k}");
        }
    }
    assert!(inside > 1000 && outside > 1000, "{inside} {outside}");
    // Without levels the negative is shown as scanned, strokes or not.
    let raw = Renderer::new(&dodged, None, OutputSpace::Srgb).render(&neg, 0.0);
    let bare = Renderer::new(&s, None, OutputSpace::Srgb)
        .render(&Negative::new(neg.width, neg.height, neg.data.clone()), 0.0);
    assert_eq!(raw, bare);
}

fn analyse_chart(chart: &crate::engine::testchart::Chart, s: &Settings) -> Analysis {
    let base = resolve_base(&chart.src, s, None);
    analyze(&prepare_negative(&chart.src, s, base), s, base, None)
}

/// Mean over the 24 patches of the largest colour difference (lightness
/// ignored) between any two frames.
fn roll_spread(chart: &crate::engine::testchart::Chart, frames: &[Vec<[f32; 3]>]) -> f64 {
    use crate::engine::testchart::{color_de, patch_lab};
    let labs: Vec<_> = frames.iter().map(|f| patch_lab(chart, f)).collect();
    let mut sum = 0.0;
    for p in 0..24 {
        let mut worst = 0.0f64;
        for a in &labs {
            for b in &labs {
                worst = worst.max(color_de(a[p], b[p]));
            }
        }
        sum += worst;
    }
    sum / 24.0
}

/// The analysis finds the image inside the film rebate instead of
/// treating unexposed film as the shadows.
#[test]
fn rebate_is_kept_out_of_the_analysis() {
    use crate::engine::testchart::{measure, negative};
    let chart = negative(0.0);
    let s = chart_settings();
    let a = analyse_chart(&chart, &s);
    assert!(a.levels.iter().all(|c| c.lo > 0.15), "{:?}", a.levels);
    let m = measure(&chart, &convert_chart(&chart, &s, &a, None));
    // With the rebate in the analysis: neutral C* 3.21, full dE00 10.17.
    assert!(m.neutral_cast < 0.5, "neutral C* {}", m.neutral_cast);
}

/// Neither a scanner holder that reads only ~2.2 D nor a lamp in the
/// frame may set the white point and print the scene dark.
#[test]
fn holder_and_light_sources_keep_the_scene_bright() {
    use crate::engine::testchart::{negative, patch_lab, with_holder, with_light};
    let s = chart_settings();
    let grey_l = |chart: &crate::engine::testchart::Chart| {
        let a = analyse_chart(chart, &s);
        patch_lab(chart, &convert_chart(chart, &s, &a, None))[21][0]
    };
    let normal = grey_l(&negative(0.0));
    let mut holder = negative(0.0);
    with_holder(&mut holder, 2.2);
    let mut lamp = negative(0.0);
    let free = with_light(&mut lamp, 0.0);
    assert!(free.contains(&21));
    let (h, l) = (grey_l(&holder), grey_l(&lamp));
    eprintln!("mid grey L*: normal {normal:.1}, holder {h:.1}, lamp {l:.1}");
    assert!((h - normal).abs() < 3.0, "holder: L* {h} vs {normal}");
    assert!((l - normal).abs() < 6.0, "lamp: L* {l} vs {normal}");
}

/// The HDR gain lifts a lamp beyond paper white and leaves mid grey and
/// the scene's darker tones alone; unconverted and already positive
/// prints have none.
#[test]
fn hdr_gain_lifts_light_sources_only() {
    use crate::engine::testchart::{negative, with_light};
    let s = chart_settings();
    let mut lamp = negative(0.0);
    with_light(&mut lamp, 0.0);
    let a = analyse_chart(&lamp, &s);
    let neg = prepare_negative(&lamp.src, &s, a.base);
    let l = levels_for(&s, Some(&a), None).unwrap();
    let r = Renderer::new(&s, Some(&l), OutputSpace::Srgb);
    let gain = r.hdr_gain(&neg).unwrap();
    let mean = |px: &[usize]| px.iter().map(|&i| gain[i]).sum::<f32>() / px.len() as f32;
    let w = lamp.src.width;
    let strip: Vec<usize> = (0..gain.len())
        .filter(|i| (i % w) * 20 == w && (i / w) * 2 == lamp.src.height)
        .collect();
    let g_lamp = mean(&strip);
    let g_grey = mean(&lamp.patches[21].pixels);
    let g_black = mean(&lamp.patches[23].pixels);
    eprintln!("gain: lamp {g_lamp:.2}, mid grey {g_grey:.3}, black {g_black:.3}");
    assert!(g_lamp > 1.5, "lamp {g_lamp}");
    assert!((g_grey - 1.0).abs() < 1e-4 && (g_black - 1.0).abs() < 1e-4);

    assert!(
        Renderer::new(&s, None, OutputSpace::Srgb)
            .hdr_gain(&neg)
            .is_none()
    );
    let edit = Settings {
        image_type: ImageType::EditOnly,
        ..s.clone()
    };
    assert!(
        Renderer::new(&edit, Some(&l), OutputSpace::Srgb)
            .hdr_gain(&neg)
            .is_none()
    );
}

/// A flat-field frame divides out uneven illumination.
#[test]
fn flat_field_removes_uneven_light() {
    use crate::engine::testchart::{flat_frame, measure, negative, vignette};
    let dir = TempDir::new("nlp_flat");
    let flat_path = dir.path().join("flat.tif");
    let flat = flat_frame(0.35);
    let px: Vec<[f32; 3]> = flat
        .data
        .iter()
        .map(|p| p.map(color::srgb_encode))
        .collect();
    crate::engine::export::write_tiff(
        &flat_path,
        flat.width,
        flat.height,
        &px,
        true,
        false,
        &color::icc_for(OutputSpace::Srgb),
        &Default::default(),
        &Default::default(),
    )
    .unwrap();
    let mut chart = negative(0.0);
    vignette(&mut chart, 0.35);
    // Chroma noise reduction would smooth some of the falloff's cast too.
    let without = Settings {
        chroma_denoise: 0.0,
        ..chart_settings()
    };
    let with = Settings {
        flat_field: Some(flat_path.clone()),
        ..without.clone()
    };
    let run = |s: &Settings| {
        let a = analyse_chart(&chart, s);
        measure(&chart, &convert_chart(&chart, s, &a, None))
    };
    let (m0, m1) = (run(&without), run(&with));
    eprintln!(
        "uneven light: tone-matched {:.2} -> {:.2}, neutral C* {:.2} -> {:.2} (max {:.2} -> {:.2})",
        m0.tone_matched_de,
        m1.tone_matched_de,
        m0.neutral_cast,
        m1.neutral_cast,
        m0.neutral_cast_max,
        m1.neutral_cast_max
    );
    // Even light: neutral C* 0.31 (max 0.94).
    assert!(
        m0.neutral_cast_max > 1.5,
        "the falloff shows without correction"
    );
    assert!(m1.neutral_cast < 0.4, "neutral C* {}", m1.neutral_cast);
}

/// Auto-Neutral on scenes dominated by one colour (foliage, sunset sky,
/// skin-toned interior), also when the colour is lit across many tones
/// and so reaches every tonal step (skin, sand, wood, a red rug, grass):
/// the grey ramp and neutral patches must stay grey.
#[test]
fn dominated_scenes_stay_neutral() {
    use crate::engine::testchart::{dominated, neutral_cast};
    let s = chart_settings();
    let mut worst = 0.0f64;
    for (name, field) in [
        ("foliage", [43.46, -32.0, 38.0]),
        ("sunset", [62.0, 30.0, 55.0]),
        ("interior", [60.0, 14.0, 20.0]),
        ("sky", [60.0, -6.0, -38.0]),
    ] {
        let chart = dominated(0.0, field);
        let a = analyse_chart(&chart, &s);
        let (mean, max) = neutral_cast(&chart, &convert_chart(&chart, &s, &a, None));
        eprintln!("dominated {name}: neutral C* {mean:.2} (max {max:.2})");
        if std::env::var("NLP_CHART_DEBUG").is_ok() {
            eprintln!("  levels {:?}\n  wb {:?}", a.levels, a.auto_wb);
            let own = channel_quantiles(
                &analysis_buffer(&prepare_negative(&chart.src, &s, a.base), &s),
                s.image_type,
            );
            eprintln!("  own {own:?}");
        }
        worst = worst.max(mean);
    }
    eprintln!("dominated worst neutral C* {worst:.2}");
    let mut shaded = 0.0f64;
    for (name, field) in [
        ("skin", [62.0, 13.0, 17.0]),
        ("sand", [70.0, 3.0, 18.0]),
        ("wood", [48.0, 10.0, 24.0]),
        ("rug", [40.0, 45.0, 25.0]),
        ("grass", [50.0, -20.0, 25.0]),
    ] {
        let chart = crate::engine::testchart::dominated_shaded(0.0, field, 30.0);
        let a = analyse_chart(&chart, &s);
        let (mean, max) = neutral_cast(&chart, &convert_chart(&chart, &s, &a, None));
        eprintln!("shaded {name}: neutral C* {mean:.2} (max {max:.2})");
        shaded = shaded.max(mean);
    }
    eprintln!("shaded worst neutral C* {shaded:.2}");
    // Median per tonal step: skin 7.70, sand 8.21, wood 3.21, rug 0.58,
    // grass 3.68.
    assert!(shaded < 0.6, "shaded scene neutral C* {shaded}");
    // Plugin-port engine: foliage 1.01, sunset 1.67, interior 8.78,
    // sky 15.40.
    assert!(worst < 0.5, "dominated scene neutral C* {worst}");
}

/// Conversion quality on the physically modelled chart: colour accuracy,
/// neutrality, and consistency of a roll shot at −1, 0 and +1 EV.
/// On a film whose layers cross over (soft blue toe, early red
/// shoulder) a straight neutral axis leaves the shadows and highlights
/// tinted; the bent one keeps the whole grey scale neutral, in a single
/// frame and across a roll.
#[test]
fn crossover_film_stays_neutral() {
    use crate::engine::testchart::{CROSSOVER, measure, negative_on};
    let s = chart_settings();
    let straight = |a: &Analysis| Analysis {
        levels: a.levels.map(|c| ChannelLevels { bow: 0.0, ..c }),
        ..a.clone()
    };
    let charts: Vec<_> = [-1.0, 0.0, 1.0]
        .into_iter()
        .map(|ev| negative_on(&CROSSOVER, ev))
        .collect();
    let analyses: Vec<_> = charts.iter().map(|c| analyse_chart(c, &s)).collect();
    let cast = |c, a: &Analysis, roll| measure(c, &convert_chart(c, &s, a, roll)).neutral_cast;
    let bent = charts.iter().zip(&analyses).map(|(c, a)| cast(c, a, None));
    let flat = charts
        .iter()
        .zip(&analyses)
        .map(|(c, a)| cast(c, &straight(a), None));
    let (bent, flat) = (bent.fold(0.0, f64::max), flat.fold(0.0, f64::max));
    let (agg, _) = aggregate_roll(&analyses, None);
    let roll = RollData {
        base: analyses[1].base,
        ..roll_of(&agg, 3)
    };
    let rolled = charts
        .iter()
        .zip(&analyses)
        .map(|(c, a)| cast(c, a, Some(&roll)))
        .fold(0.0, f64::max);
    eprintln!("crossover: neutral C* straight {flat:.2}, bent {bent:.2}, roll {rolled:.2}");
    assert!(bent < 0.3 * flat, "bent {bent} vs straight {flat}");
    assert!(rolled < 0.25 * flat, "roll {rolled} vs straight {flat}");
}

/// Backlit against a bright sky or flashed at night, a print exposed
/// for the frame's median gets the face wrong; keyed on the skin it
/// lands near where a plain background prints it.
#[test]
fn faces_print_at_their_density() {
    use crate::engine::testchart::{patch_lab, portrait};
    let s = chart_settings();
    let face = [62.0, 14.0, 17.0];
    let face_l = |back: [f64; 3], skin: bool| {
        let chart = portrait(0.0, back, face);
        let base = resolve_base(&chart.src, &s, None);
        let neg = prepare_negative(&chart.src, &s, base);
        let a = analyze_skin(&neg, &s, base, None, skin);
        (
            patch_lab(&chart, &convert_chart(&chart, &s, &a, None))[0][0],
            a.skin,
        )
    };
    let (reference, _) = face_l([50.0, 0.0, 0.0], false);
    let (keyed_ref, found) = face_l([50.0, 0.0, 0.0], true);
    eprintln!("face L* on grey {reference:.1}, keyed {keyed_ref:.1}, skin {found:?}");
    assert!(found.is_some(), "the face is found");
    assert!(
        (keyed_ref - reference).abs() < 4.0,
        "plain background moves"
    );
    for (name, back) in [
        ("backlit", [92.0, -2.0, -10.0]),
        ("night", [10.0, 0.0, 0.0]),
    ] {
        let (median, _) = face_l(back, false);
        let (keyed, skin) = face_l(back, true);
        eprintln!("{name}: face L* median {median:.1}, keyed {keyed:.1}, skin {skin:?}");
        assert!(
            (keyed - reference).abs() < 0.6 * (median - reference).abs(),
            "{name}: keyed {keyed} median {median} reference {reference}"
        );
    }
}

/// A flash at night: lit things far brighter than the dark scene keep
/// their tones instead of printing as white blobs, even without skin
/// to go by. Here the lit subject is the grey ramp (many tones) on a
/// near-black field; most of its steps must stay below white.
#[test]
fn lit_subjects_at_night_keep_their_tones() {
    use crate::engine::testchart::{dominated, patch_lab};
    let s = chart_settings();
    let chart = dominated(0.0, [6.0, 0.0, 0.0]);
    let base = resolve_base(&chart.src, &s, None);
    let neg = prepare_negative(&chart.src, &s, base);
    let a = analyze_skin(&neg, &s, base, None, false);
    let lab = patch_lab(&chart, &convert_chart(&chart, &s, &a, None));
    let open = lab[..12].iter().filter(|l| l[0] < 97.0).count();
    eprintln!(
        "lit subject at night: {open} of 12 ramp steps below L* 97: {:?}",
        lab[..12].iter().map(|l| l[0].round()).collect::<Vec<_>>()
    );
    assert!(open >= 7, "the lit ramp blows out");
}

#[test]
fn chart_quality() {
    use crate::engine::testchart::{measure, negative};
    let s = chart_settings();
    let chart = negative(0.0);
    let a = analyse_chart(&chart, &s);
    let out = convert_chart(&chart, &s, &a, None);
    let m = measure(&chart, &out);
    if std::env::var("NLP_CHART_DEBUG").is_ok() {
        let labs = crate::engine::testchart::patch_lab(&chart, &out);
        for (p, l) in chart.patches.iter().zip(&labs).take(24) {
            eprintln!(
                "ref {:6.1} {:6.1} {:6.1}  out {:6.1} {:6.1} {:6.1}  dE {:5.2}",
                p.lab[0],
                p.lab[1],
                p.lab[2],
                l[0],
                l[1],
                l[2],
                crate::engine::testchart::color_de(p.lab, *l)
            );
        }
    }

    let charts: Vec<_> = [-1.0, 0.0, 1.0].into_iter().map(negative).collect();
    let analyses: Vec<_> = charts.iter().map(|c| analyse_chart(c, &s)).collect();
    let single: Vec<_> = charts
        .iter()
        .zip(&analyses)
        .map(|(c, a)| convert_chart(c, &s, a, None))
        .collect();
    let (agg, _) = aggregate_roll(&analyses, None);
    let roll = RollData {
        base: analyses[1].base,
        ..roll_of(&agg, 3)
    };
    let rolled: Vec<_> = charts
        .iter()
        .zip(&analyses)
        .map(|(c, a)| convert_chart(c, &s, a, Some(&roll)))
        .collect();
    let frame_spread = roll_spread(&chart, &single);
    let roll_spread = roll_spread(&chart, &rolled);
    let roll_cast = rolled
        .iter()
        .map(|f| measure(&chart, f).neutral_cast)
        .fold(0.0, f64::max);
    eprintln!(
        "chart: colour dE00 {:.2}, tone-matched dE00 {:.2}, full dE00 {:.2}, \
         neutral C* {:.2} (max {:.2}); frame spread {:.2}, roll spread {:.2}, \
         roll neutral C* {:.2}",
        m.color_de,
        m.tone_matched_de,
        m.full_de,
        m.neutral_cast,
        m.neutral_cast_max,
        frame_spread,
        roll_spread,
        roll_cast
    );
    // Plugin-port engine: colour dE00 5.21, tone-matched 5.00, neutral
    // C* 3.22 (max 6.86), frame spread 2.78, roll spread 3.70, roll C*
    // 4.66. Since printing with the plugin's (brighter, steeper) tone
    // curves, colour dE00 against the chart's true colours is the gate;
    // tone-matched dE00 assumes the curves' extra chroma is wanted and is
    // only shown. The bounds only tighten from here. Printing the tone
    // profile hue-preservingly: colour dE00 4.45, tone-matched 3.61.
    assert!(m.color_de < 4.6, "colour dE00 {}", m.color_de);
    assert!(
        m.tone_matched_de < 3.8,
        "tone-matched dE00 {}",
        m.tone_matched_de
    );
    assert!(m.neutral_cast < 0.4, "neutral C* {}", m.neutral_cast);
    assert!(
        m.neutral_cast_max < 1.0,
        "neutral C* max {}",
        m.neutral_cast_max
    );
    assert!(frame_spread < 0.65, "frame spread {frame_spread}");
    assert!(roll_spread < 0.65, "roll spread {roll_spread}");
    assert!(roll_cast < 0.5, "roll neutral C* {roll_cast}");
}

/// Lab mode never prints a frame that can judge its own balance worse
/// than converting it alone, and frames that can't stay near neutral.
#[test]
fn roll_lab_matches_single_frames() {
    use crate::engine::testchart::{dominated, negative, neutral_cast};
    let s = chart_settings();
    let mut charts: Vec<_> = [-1.0, 0.0, 1.0].into_iter().map(negative).collect();
    charts.push(dominated(0.0, [62.0, 30.0, 55.0]));
    charts.push(dominated(0.0, [43.46, -32.0, 38.0]));
    let mut analyses: Vec<_> = charts.iter().map(|c| analyse_chart(c, &s)).collect();
    // The foliage frame as if it had too few neutral tones to judge.
    analyses[4].auto_wb.confidence = 0.2;
    let (agg, _) = aggregate_roll(&analyses, None);
    let roll = RollData {
        base: analyses[1].base,
        ..roll_of(&agg, charts.len())
    };
    for (i, (c, a)) in charts.iter().zip(&analyses).enumerate() {
        let single = convert_chart(c, &s, a, None);
        let rolled = convert_chart(c, &s, a, Some(&roll));
        let (cs, cr) = (neutral_cast(c, &single).0, neutral_cast(c, &rolled).0);
        eprintln!(
            "frame {i}: confidence {:.1}, neutral C* single {cs:.2}, roll {cr:.2}",
            a.auto_wb.confidence
        );
        if lab_trust(a) >= 1.0 {
            let diff = single
                .iter()
                .zip(&rolled)
                .flat_map(|(p, q)| (0..3).map(move |k| (p[k] - q[k]).abs()))
                .fold(0.0f32, f32::max);
            assert!(diff < 1e-4, "frame {i} differs by {diff}");
        } else {
            assert!(cr < 0.5, "frame {i}: roll {cr} vs single {cs}");
        }
    }
}

/// Light past the film (sprocket holes, holder gaps) clips; a band of it
/// larger than the top 1.5 % must not be read as the base.
#[test]
fn auto_base_ignores_clipped_light() {
    let mut data = vec![[0.1f32, 0.1, 0.1]; 100 * 100];
    for (i, p) in data.iter_mut().enumerate() {
        let y = i / 100;
        if y < 5 {
            *p = [0.9, 0.6, 0.4]; // rebate
        } else if y >= 97 {
            *p = [1.0, 1.0, 1.0]; // clipped light, 3 %
        }
    }
    let src = SourceImage {
        width: 100,
        height: 100,
        data,
        to_melissa: [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]],
        as_shot_wb: [1.0; 3],
        is_raw: false,
        info: Default::default(),
    };
    let b = auto_base(&src, &Settings::default());
    assert!(
        (b[0] - 0.9).abs() < 1e-4 && (b[2] - 0.4).abs() < 1e-4,
        "{b:?}"
    );
    // With everything clipped there is nothing else to read.
    let mut all = src.clone();
    all.data.fill([1.0, 1.0, 1.0]);
    assert_eq!(auto_base(&all, &Settings::default()), [1.0; 3]);
}

#[test]
fn auto_base_samples_entire_image_regardless_of_crop() {
    let mut data = vec![[0.1f32, 0.1, 0.1]; 100 * 100];
    // Put unexposed film base in the border (outer 5 rows)
    for y in 0..5 {
        for x in 0..100 {
            data[y * 100 + x] = [0.9f32, 0.6, 0.4];
        }
    }
    let src = SourceImage {
        width: 100,
        height: 100,
        data,
        to_melissa: [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]],
        info: Default::default(),
        as_shot_wb: [1.0; 3],
        is_raw: false,
    };

    let uncropped = Settings::default();
    // Crop out the top 20% containing the border
    let cropped = Settings {
        crop: [20.0, 10.0, 10.0, 10.0],
        ..Default::default()
    };

    let base_uncropped = auto_base(&src, &uncropped);
    let base_cropped = auto_base(&src, &cropped);

    assert_eq!(
        base_uncropped, base_cropped,
        "auto_base must look at the entire image even when cropped"
    );
    assert!((base_cropped[0] - 0.9).abs() < 1e-3);
}
