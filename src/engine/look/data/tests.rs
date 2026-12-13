//! Slice X4: the per-pixel look code as it was (a reference copy),
//! bit-identity against it over dense grids and random inputs, and an
//! ignored micro-benchmark of old against new.

use std::collections::HashMap;
use std::sync::OnceLock;

use serde::Deserialize;

use super::grid::{grey_curve, grid_at, node_weights};
use super::load::looks;
use super::{HUES, Look, SATS, VALUES, skin_kept};
use crate::engine::color::{hsv_to_rgb, rgb_to_hsv, wrap_deg};
use crate::engine::settings::{Lut, Settings};

/// The look as the JSON stores it (`[hue][saturation][value]`), with the
/// per-pixel code of `Look::apply` before the weights were hoisted: the
/// reference the restructured version must reproduce bit for bit.
#[derive(Deserialize)]
struct Raw {
    max_amount: f32,
    grey: [[f32; 11]; 3],
    grid: Vec<Vec<Vec<[f32; 3]>>>,
    saturation: [f32; 10],
}

#[derive(Deserialize)]
struct RawFile {
    looks: HashMap<String, Raw>,
}

fn raw() -> &'static HashMap<String, Raw> {
    static R: OnceLock<HashMap<String, Raw>> = OnceLock::new();
    R.get_or_init(|| {
        serde_json::from_str::<RawFile>(include_str!("../../../../assets/looks.json"))
            .expect("assets/looks.json")
            .looks
    })
}

fn name(l: Lut) -> &'static str {
    match l {
        Lut::None => "",
        Lut::Natural => "Natural",
        Lut::Frontier => "Frontier",
        Lut::Crystal => "Crystal",
        Lut::Pakon => "Pakon",
    }
}

/// `Look::apply` as it was (`k > 0` with a look selected).
fn apply_reference(d: &Raw, k: f32, saturation: f32, c: [f32; 3]) -> [f32; 3] {
    let (h, s, v) = rgb_to_hsv([
        c[0].clamp(0.0, 1.0),
        c[1].clamp(0.0, 1.0),
        c[2].clamp(0.0, 1.0),
    ]);
    let sat = skin_kept(h, s, saturation);
    let hp = wrap_deg(h) / 360.0 * HUES as f32;
    let hi = (hp as usize) % HUES;
    let ht = hp - hp.floor();
    let (mut dh, mut ds, mut dv) = (0.0f32, 0.0f32, 0.0f32);
    for (hn, hw) in [(hi, 1.0 - ht), ((hi + 1) % HUES, ht)] {
        for (sn, sw) in node_weights(s, SATS) {
            for (vn, vw) in node_weights(v, VALUES) {
                let w = hw * sw * vw;
                let g = d.grid[hn][sn][vn];
                dh += w * g[0];
                ds += w * g[1];
                dv += w * g[2];
            }
        }
    }
    let grey: [f32; 3] = std::array::from_fn(|c| grey_curve(&d.grey[c], v));
    let gv = (grey[0] + grey[1] + grey[2]) / 3.0;
    let v2 = v + (gv + dv - v) * k;
    let s2 = (s * (1.0 + (ds - 1.0) * k) * sat).clamp(0.0, 1.0);
    let mut o = hsv_to_rgb(h + dh * k, s2, v2.clamp(0.0, 1.0));
    for c in 0..3 {
        o[c] += (grey[c] - gv) * (1.0 - s) * k;
    }
    o
}

/// The flat grid keeps the JSON's `[hue][saturation][value]` order,
/// which the GPU preview indexes.
#[test]
fn flat_grid_matches_the_json() {
    for &l in Lut::ALL {
        if name(l).is_empty() {
            continue;
        }
        let d = &raw()[name(l)];
        let ld = &looks()[name(l)];
        let flat = &ld.grid;
        assert_eq!(flat.len(), HUES * SATS * VALUES);
        for hue in 0..HUES {
            for sat in 0..SATS {
                for v in 0..VALUES {
                    assert_eq!(&flat[grid_at(hue, sat, v)][..3], &d.grid[hue][sat][v][..]);
                }
            }
        }
        assert_eq!(ld.grey, d.grey);
        assert_eq!(ld.max_amount, d.max_amount);
        assert_eq!(ld.saturation, d.saturation);
    }
}

fn pixels() -> Vec<[f32; 3]> {
    let mut v = Vec::new();
    for r in 0..=10 {
        for g in 0..=10 {
            for b in 0..=10 {
                v.push([r as f32 / 10.0, g as f32 / 10.0, b as f32 / 10.0]);
            }
        }
    }
    // Just outside 0..1, and the values the curves' ends meet.
    for c in [
        [-1.0, 0.0, 0.0],
        [0.0, -1.0, 0.5],
        [1.5, 1.0, 0.5],
        [0.5, 2.0, 0.25],
        [0.999_999, 1.0, 0.5],
        [0.0, 0.0, 0.0],
        [1.0, 1.0, 1.0],
        [0.5, 0.5, 0.5],
        [0.75, 0.5, 0.25],
        [0.25, 0.5, 0.75],
        [f32::NAN, 0.5, 0.5],
        [0.5, f32::NAN, 0.5],
        [0.5, 0.5, f32::INFINITY],
    ] {
        v.push(c);
    }
    // A deterministic scatter over the cube.
    let mut state = 0x1234_5678u32;
    let mut next = || {
        state = state.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
        (state >> 8) as f32 / (1u32 << 24) as f32
    };
    for _ in 0..2000 {
        v.push([next(), next(), next()]);
    }
    v
}

fn same(a: [f32; 3], b: [f32; 3]) -> bool {
    (0..3).all(|c| a[c].to_bits() == b[c].to_bits() || (a[c].is_nan() && b[c].is_nan()))
}

/// Every look, strength and saturation level: the hoisted weights, the
/// skipped skin easing at level 5 and the flat grid leave every pixel's
/// bits alone.
#[test]
fn apply_matches_reference() {
    let px = pixels();
    for &lut in Lut::ALL {
        if name(lut).is_empty() {
            continue;
        }
        let d = &raw()[name(lut)];
        for strength in [0.0, 40.0, 100.0] {
            for post_saturation in [1, 5, 8, 10] {
                let s = Settings {
                    lut,
                    lut_strength: strength,
                    post_saturation,
                    ..Settings::default()
                };
                let l = Look::new(&s);
                let (k, saturation, identity) = l.params();
                for p in &px {
                    let got = l.apply(*p);
                    let want = if identity {
                        *p
                    } else if k > 0.0 {
                        apply_reference(d, k, saturation, *p)
                    } else {
                        // No look (or strength 0): only the saturation.
                        let (h, s0, v0) = rgb_to_hsv(p.map(|v| v.clamp(0.0, 1.0)));
                        hsv_to_rgb(h, (s0 * skin_kept(h, s0, saturation)).min(1.0), v0)
                    };
                    assert!(
                        same(got, want),
                        "{lut:?} {strength} {post_saturation}: {p:?}: {got:?} != {want:?}"
                    );
                }
            }
        }
    }
}

/// `cargo test --release x4_bench_look -- --ignored --nocapture`.
/// Old (recomputed weights) against new over 16 MP of encoded pixels;
/// best of three passes, because other builds share the machine.
#[test]
#[ignore]
fn x4_bench_look() {
    use std::hint::black_box;
    use std::time::Instant;

    const N: usize = 16_777_216;
    let mut state = 0x9e37_79b9u32;
    let mut next = || {
        state = state.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
        (state >> 8) as f32 / (1u32 << 24) as f32
    };
    let px: Vec<[f32; 3]> = (0..N).map(|_| [next(), next(), next()]).collect();
    let s = Settings {
        lut: Lut::Frontier,
        lut_strength: 100.0,
        post_saturation: 5,
        ..Settings::default()
    };
    let l = Look::new(&s);
    let (k, saturation, _) = l.params();
    let d = &raw()["Frontier"];
    let mut old = 0.0f32;
    let mut new = 0.0f32;
    let mut dt_old = f64::INFINITY;
    let mut dt_new = f64::INFINITY;
    for _ in 0..3 {
        let t = Instant::now();
        for p in &px {
            old += apply_reference(d, k, saturation, *p)[1];
        }
        dt_old = dt_old.min(t.elapsed().as_secs_f64());
        let t = Instant::now();
        for p in &px {
            new += l.apply(*p)[1];
        }
        dt_new = dt_new.min(t.elapsed().as_secs_f64());
    }
    for (label, dt, acc) in [("old", dt_old, old), ("new", dt_new, new)] {
        println!(
            "{label}: {:.1} ms for 16 MP ({:.2} ns/px) [{:e}]",
            dt * 1e3,
            dt * 1e9 / N as f64,
            black_box(acc)
        );
    }
    println!("speedup x{:.2}", dt_old / dt_new);
}
