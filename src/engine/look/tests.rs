use super::data::data;
use super::{Look, gaussian_blur_1, gaussian_blur_3, sharpen};
use crate::engine::color::{luma, rgb_to_hsv};
use crate::engine::settings::{Lut, Settings};

/// More saturation reaches a blue but not a face.
#[test]
fn saturation_keeps_skin() {
    let l = look(Lut::None, 9, 100.0);
    let (_, s0, _) = rgb_to_hsv([0.85, 0.65, 0.55]);
    let (_, s1, _) = rgb_to_hsv(l.apply([0.85, 0.65, 0.55]));
    let (_, b0, _) = rgb_to_hsv([0.3, 0.4, 0.7]);
    let (_, b1, _) = rgb_to_hsv(l.apply([0.3, 0.4, 0.7]));
    assert!(b1 > b0 * 1.1, "blue {b0} -> {b1}");
    assert!((s1 - s0).abs() < 0.01, "skin {s0} -> {s1}");
}

/// An edge under film grain (each channel its own): the edge is
/// sharpened about as much as an unsharp mask does it, the grain is
/// not sharpened at all.
#[test]
fn sharpening_spares_the_grain() {
    let (w, h) = (256usize, 128usize);
    let mut seed = 12345u32;
    let mut rnd = || {
        seed = seed.wrapping_mul(1664525).wrapping_add(1013904223);
        (seed >> 8) as f32 / (1u32 << 24) as f32 - 0.5
    };
    let noise: Vec<[f32; 3]> = (0..w * h).map(|_| [rnd(), rnd(), rnd()]).collect();
    let grain = gaussian_blur_3(&noise, w, h, 0.8);
    let img: Vec<[f32; 3]> = (0..w * h)
        .map(|i| {
            let v = if i % w < w / 2 { 0.3 } else { 0.7 };
            grain[i].map(|g| v + g * 0.12)
        })
        .collect();
    let def = crate::engine::presets::sharpening(crate::engine::settings::Sharpening::Lab).unwrap();
    let usm = |data: &mut [[f32; 3]]| {
        let l: Vec<f32> = data.iter().map(|p| luma(*p)).collect();
        let b = gaussian_blur_1(&l, w, h, def.radius);
        for (p, (l, b)) in data.iter_mut().zip(l.iter().zip(&b)) {
            let mut d = l - b;
            if d.abs() < def.threshold {
                d *= d.abs() / def.threshold;
            }
            for v in p.iter_mut() {
                *v = (*v + def.amount * d).clamp(0.0, 1.0);
            }
        }
    };
    let flat_sd = |d: &[[f32; 3]]| {
        let v: Vec<f32> = (0..w * h)
            .filter(|i| (20..100).contains(&(i % w)))
            .map(|i| luma(d[i]))
            .collect();
        let m = v.iter().sum::<f32>() / v.len() as f32;
        (v.iter().map(|x| (x - m) * (x - m)).sum::<f32>() / v.len() as f32).sqrt()
    };
    // Edge contrast: mean luminance two pixels either side of the edge.
    let edge = |d: &[[f32; 3]]| {
        let col = |x: usize| (0..h).map(|y| luma(d[y * w + x])).sum::<f32>() / h as f32;
        col(w / 2 + 1) - col(w / 2 - 2)
    };
    let mut a = img.clone();
    usm(&mut a);
    let mut b = img.clone();
    sharpen(&mut b, w, h, def, 1.0);
    eprintln!(
        "grain sd {:.4}: usm {:.4}, grain-aware {:.4}; edge {:.3}: usm {:.3}, grain-aware {:.3}",
        flat_sd(&img),
        flat_sd(&a),
        flat_sd(&b),
        edge(&img),
        edge(&a),
        edge(&b)
    );
    assert!(flat_sd(&b) <= flat_sd(&img), "grain is not sharpened");
    assert!(
        edge(&b) - edge(&img) > 0.7 * (edge(&a) - edge(&img)),
        "the edge is sharpened"
    );
}

fn look(lut: Lut, sat: u8, strength: f32) -> Look {
    Look::new(&Settings {
        lut,
        post_saturation: sat,
        lut_strength: strength,
        ..Settings::default()
    })
}

#[test]
fn every_look_loads() {
    for l in [Lut::Natural, Lut::Frontier, Lut::Crystal, Lut::Pakon] {
        assert!(data(l).is_some(), "{l:?}");
    }
}

#[test]
fn none_at_default_saturation_is_identity() {
    let c = [0.3, 0.5, 0.7];
    assert_eq!(look(Lut::None, 5, 100.0).apply(c), c);
    assert_eq!(look(Lut::Frontier, 5, 0.0).apply(c), c);
}

#[test]
fn greys_stay_nearly_grey() {
    for l in [Lut::Natural, Lut::Frontier, Lut::Pakon] {
        for v in [0.1f32, 0.4, 0.8] {
            let o = look(l, 5, 100.0).apply([v; 3]);
            let spread = o.iter().fold(f32::MIN, |a, &b| a.max(b))
                - o.iter().fold(f32::MAX, |a, &b| a.min(b));
            assert!(spread < 0.01, "{l:?} {v}: {o:?}");
        }
    }
}

#[test]
fn saturation_levels_rise_monotonically() {
    let c = [0.7, 0.45, 0.3];
    let chroma = |o: [f32; 3]| {
        o.iter().fold(f32::MIN, |a, &b| a.max(b)) - o.iter().fold(f32::MAX, |a, &b| a.min(b))
    };
    for l in [Lut::None, Lut::Frontier, Lut::Pakon] {
        let v: Vec<f32> = (1..=10)
            .map(|s| chroma(look(l, s, 100.0).apply(c)))
            .collect();
        assert!(v.windows(2).all(|w| w[1] > w[0]), "{l:?}: {v:?}");
    }
}

#[test]
fn strength_scales_the_change() {
    let c = [0.62, 0.48, 0.35];
    let d = |a: [f32; 3]| (0..3).map(|i| (a[i] - c[i]).abs()).sum::<f32>();
    let half = d(look(Lut::Frontier, 5, 50.0).apply(c));
    let full = d(look(Lut::Frontier, 5, 100.0).apply(c));
    assert!(half > 0.0 && half < full, "{half} {full}");
}
