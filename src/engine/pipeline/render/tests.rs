use super::*;
use crate::engine::curve::ChannelLevels;
use crate::engine::settings::Lut;
#[cfg(target_arch = "aarch64")]
use std::arch::aarch64::*;

// The hoisted render must reproduce `Renderer::output` of
// `Renderer::positive_at` pixel for pixel, on both encoders, with and
// without a look, and with and without a dodge & burn map.

fn levels() -> Levels {
    [
        ChannelLevels {
            lo: 0.10,
            hi: 1.00,
            mid: 0.50,
            bow: 0.15,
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
            bow: -0.2,
        },
    ]
}

/// A small frame with a ramp, a scatter and a few out-of-range densities.
fn negative(n: usize, local: bool) -> Negative {
    let mut state = 0x9e37_79b9u32;
    let mut next = || {
        state = state.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
        (state >> 8) as f32 / (1u32 << 24) as f32
    };
    let mut data: Vec<[f32; 3]> = (0..n)
        .map(|i| {
            let t = i as f32 / n as f32;
            [t * 3.0 - 0.5, next() * 4.0 - 1.0, next() * 1.5 - 0.25]
        })
        .collect();
    data.push([-0.5; 3]);
    data.push([4.5; 3]);
    data.push([0.0; 3]);
    let mut neg = Negative::new(data.len(), 1, data);
    if local {
        neg.local = Some(
            (0..neg.data.len())
                .map(|i| match i % 5 {
                    0 => 0.0,
                    1 => 0.75,
                    2 => -0.5,
                    3 => 1.5,
                    _ => -1.25,
                })
                .collect(),
        );
    }
    neg
}

#[cfg(not(target_arch = "aarch64"))]
fn same(a: [f32; 3], b: [f32; 3]) -> bool {
    (0..3).all(|c| (a[c] - b[c]).abs() <= 1e-7)
}

/// The aarch64 path is exact to the output's tolerance, not to the bit:
/// the transfer curves there are polynomial instead of interpolated.
#[cfg(target_arch = "aarch64")]
fn same(a: [f32; 3], b: [f32; 3]) -> bool {
    (0..3).all(|c| (a[c] - b[c]).abs() < 2e-5)
}

#[test]
fn render_matches_the_per_pixel_reference() {
    let n = 777;
    for &lut in Lut::ALL {
        for strength in [0.0, 40.0, 100.0] {
            for post_saturation in [3, 5, 8] {
                let s = Settings {
                    lut,
                    lut_strength: strength,
                    post_saturation,
                    ..Settings::default()
                };
                for space in [
                    OutputSpace::Srgb,
                    OutputSpace::AdobeRgb,
                    OutputSpace::ProPhoto,
                ] {
                    let r = Renderer::new(&s, Some(&levels()), space);
                    for with_local in [false, true] {
                        let neg = negative(n, with_local);
                        let got = r.render(&neg, 0.0);
                        let want: Vec<[f32; 3]> = neg
                            .data
                            .iter()
                            .enumerate()
                            .map(|(i, d)| {
                                let ev = neg.local.as_ref().map_or(0.0, |l| l[i]);
                                r.output(r.positive_at(*d, ev))
                            })
                            .collect();
                        assert_eq!(got.len(), want.len());
                        for (i, (g, w)) in got.iter().zip(&want).enumerate() {
                            assert!(
                                same(*g, *w),
                                "{lut:?} {strength} {post_saturation} {space:?} local {with_local} px {i}: {g:?} != {w:?}"
                            );
                        }
                    }
                }
            }
        }
    }
}

/// `without_local` drops the dodge & burn map, and the unconverted view
/// never draws it either.
#[test]
fn render_without_local_matches_a_bare_frame() {
    let s = Settings {
        lut: Lut::Frontier,
        lut_strength: 100.0,
        ..Settings::default()
    };
    let neg = negative(555, true);
    let bare = Negative::new(neg.width, neg.height, neg.data.clone());
    let with = Renderer::new(&s, Some(&levels()), OutputSpace::Srgb);
    let plain = Renderer::new(&s, Some(&levels()), OutputSpace::Srgb).without_local();
    let a = with.render(&neg, 0.0);
    let b = plain.render(&neg, 0.0);
    let c = plain.render(&bare, 0.0);
    assert_eq!(b, c);
    assert!(a.iter().zip(&b).any(|(x, y)| !same(*x, *y)));
    let raw = Renderer::new(&s, None, OutputSpace::Srgb).render(&neg, 0.0);
    let bare_raw = Renderer::new(&s, None, OutputSpace::Srgb).render(&bare, 0.0);
    assert_eq!(raw, bare_raw);
}

// ---- module-boundary contract tests -----------------------------------

#[test]
#[should_panic(expected = "Negative::new")]
fn negative_new_rejects_mismatched_data() {
    let _ = Negative::new(2, 2, vec![[0.0; 3]; 3]);
}

#[test]
fn negative_new_accepts_zero_size_edges() {
    assert_eq!(Negative::new(0, 0, Vec::new()).data.len(), 0);
    assert_eq!(Negative::new(0, 5, Vec::new()).data.len(), 0);
    assert_eq!(Negative::new(5, 0, Vec::new()).data.len(), 0);
}

#[test]
#[should_panic(expected = "overflows")]
fn negative_new_rejects_overflowing_dimensions() {
    let _ = Negative::new(usize::MAX, 2, Vec::new());
}

#[test]
#[should_panic(expected = "Renderer::render")]
fn render_rejects_mismatched_data() {
    let neg = Negative {
        width: 2,
        height: 2,
        data: vec![[0.0; 3]; 3],
        local: None,
    };
    let _ = Renderer::new(&Settings::default(), None, OutputSpace::Srgb).render(&neg, 0.0);
}

#[test]
#[should_panic(expected = "dodge & burn")]
fn render_rejects_mismatched_local() {
    let mut neg = Negative::new(2, 2, vec![[0.0; 3]; 4]);
    neg.local = Some(vec![0.0; 3]);
    let _ =
        Renderer::new(&Settings::default(), Some(&levels()), OutputSpace::Srgb).render(&neg, 0.0);
}

#[test]
fn render_accepts_zero_size_negative() {
    let neg = Negative::new(0, 0, Vec::new());
    let out = Renderer::new(&Settings::default(), None, OutputSpace::Srgb).render(&neg, 0.0);
    assert!(out.is_empty());
}

// ---- four-wide output (aarch64 NEON) tests ----------------------------

#[cfg(target_arch = "aarch64")]
fn load(x: [f32; 4]) -> float32x4_t {
    // SAFETY: four contiguous f32.
    unsafe { vld1q_f32(x.as_ptr()) }
}

#[cfg(target_arch = "aarch64")]
fn store(v: float32x4_t) -> [f32; 4] {
    let mut out = [0.0f32; 4];
    // SAFETY: four contiguous f32.
    unsafe { vst1q_f32(out.as_mut_ptr(), v) };
    out
}

/// Every transfer curve is within 1e-6 of the exact `color` function,
/// including just outside 0..1, over 100,000 points each.
#[cfg(target_arch = "aarch64")]
#[test]
fn transfer_curves_match_color() {
    let mut worst = [0.0f32; 3];
    for i in 0..=100_000 {
        let x = -0.1 + 1.2 * i as f32 / 100_000.0;
        let v = load([x, x, x, x]);
        // SAFETY: NEON is baseline on aarch64.
        let (d, e, p) = unsafe {
            (
                store(neon::srgb_decode_f32x4(v)),
                store(neon::srgb_encode_f32x4(v)),
                store(neon::prophoto_encode_f32x4(v)),
            )
        };
        for lane in 0..4 {
            worst[0] = worst[0].max((d[lane] - color::srgb_decode(x)).abs());
            worst[1] = worst[1].max((e[lane] - color::srgb_encode(x)).abs());
            worst[2] = worst[2].max((p[lane] - color::prophoto_encode(x)).abs());
        }
    }
    assert!(worst[0] < 1e-6, "srgb_decode {:.3e}", worst[0]);
    assert!(worst[1] < 1e-6, "srgb_encode {:.3e}", worst[1]);
    assert!(worst[2] < 1e-6, "prophoto_encode {:.3e}", worst[2]);
}

/// Four-at-a-time HSV and the full look match [`Look::apply`] to 1e-5 on
/// edges, greys and primaries, for every look, strength and saturation.
#[cfg(target_arch = "aarch64")]
#[test]
fn apply4_matches_apply() {
    let pixels = [
        [0.0f32, 0.0, 0.0],
        [1.0, 1.0, 1.0],
        [0.5, 0.5, 0.5],
        [1.0, 0.0, 0.0],
        [0.0, 1.0, 0.0],
        [0.0, 0.0, 1.0],
        [0.75, 0.5, 0.25],
        [0.25, 0.5, 0.75],
        [0.9, 0.2, 0.1],
        [0.1, 0.8, 0.3],
    ];
    for &lut in Lut::ALL {
        for strength in [0.0, 40.0, 100.0] {
            for post_saturation in [1, 5, 8, 10] {
                let s = Settings {
                    lut,
                    lut_strength: strength,
                    post_saturation,
                    ..Settings::default()
                };
                let l = Look::new(&s);
                for quad in pixels.chunks_exact(4) {
                    let (r, g, b) = (
                        load([quad[0][0], quad[1][0], quad[2][0], quad[3][0]]),
                        load([quad[0][1], quad[1][1], quad[2][1], quad[3][1]]),
                        load([quad[0][2], quad[1][2], quad[2][2], quad[3][2]]),
                    );
                    // SAFETY: NEON is baseline on aarch64.
                    let (r, g, b) = unsafe { l.apply4_soa(r, g, b) };
                    let got = [store(r), store(g), store(b)];
                    for lane in 0..4 {
                        let want = l.apply(quad[lane]);
                        for c in 0..3 {
                            let e = (got[c][lane] - want[c]).abs();
                            assert!(
                                e < 1e-5,
                                "{lut:?} {strength} {post_saturation} {quad:?} lane {lane}: {:.2e}",
                                e
                            );
                        }
                    }
                }
            }
        }
    }
}

/// Temporary stage split of the 16 MP render (single thread).
#[cfg(target_arch = "aarch64")]
#[test]
#[ignore]
fn stage_bench() {
    use std::hint::black_box;
    use std::time::Instant;
    const N: usize = 16_777_216;
    let mut state = 0x9e37_79b9u32;
    let mut next = || {
        state = state.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
        (state >> 8) as f32 / (1u32 << 24) as f32
    };
    let data: Vec<[f32; 3]> = (0..N)
        .map(|_| [next() * 1.6 - 0.3, next() * 1.6 - 0.3, next() * 1.6 - 0.3])
        .collect();
    let s = Settings::default();
    let r = Renderer::new(&s, Some(&levels()), OutputSpace::Srgb);
    let lut = r.lut.tables();
    let p: Vec<[f32; 3]> = data.iter().map(|d| lut.apply_rgb(*d)).collect();
    let mut acc = 0.0f32;
    let t = Instant::now();
    for d in &data {
        acc += lut.apply_rgb(*d)[1];
    }
    println!("print {:.1} ms", t.elapsed().as_secs_f64() * 1e3);
    let t = Instant::now();
    for q in p.chunks_exact(4) {
        let a: &[[f32; 3]; 4] = q.try_into().unwrap();
        let (rr, gg, bb) = unsafe { neon_ops::load_rgb3(a) };
        let (rr, gg, bb) = unsafe { r.look.apply4_soa(rr, gg, bb) };
        let mut o = [[0.0f32; 3]; 4];
        unsafe { neon_ops::store_rgb3(&mut o, rr, gg, bb) };
        acc += o[0][1];
    }
    println!("look4 {:.1} ms", t.elapsed().as_secs_f64() * 1e3);
    let t = Instant::now();
    for q in p.chunks_exact(4) {
        let a: &[[f32; 3]; 4] = q.try_into().unwrap();
        let (rr, gg, bb) = unsafe { neon_ops::load_rgb3(a) };
        let (rr, gg, bb) = r.output4::<neon::Srgb>(rr, gg, bb);
        let mut o = [[0.0f32; 3]; 4];
        unsafe { neon_ops::store_rgb3(&mut o, rr, gg, bb) };
        acc += o[0][1];
    }
    println!("output4 {:.1} ms", t.elapsed().as_secs_f64() * 1e3);
    let t = Instant::now();
    for q in p.chunks_exact(4) {
        let a: &[[f32; 3]; 4] = q.try_into().unwrap();
        let (rr, gg, bb) = unsafe { neon_ops::load_rgb3(a) };
        let (rr, gg, bb) = unsafe { r.look.apply4_soa(rr, gg, bb) };
        let (rr, gg, bb) = r.output4::<neon::Srgb>(rr, gg, bb);
        let mut o = [[0.0f32; 3]; 4];
        unsafe { neon_ops::store_rgb3(&mut o, rr, gg, bb) };
        acc += o[0][1];
    }
    println!("look+output {:.1} ms", t.elapsed().as_secs_f64() * 1e3);
    println!("[{:e}]", black_box(acc));
}

/// `cargo test --release neon_bench_render -- --ignored --nocapture`.
/// The scalar reference (exact output) against the 4-wide NEON frame
/// loop over 16 MP, best of three.
#[cfg(target_arch = "aarch64")]
#[test]
#[ignore]
fn neon_bench_render() {
    use std::hint::black_box;
    use std::time::Instant;

    const N: usize = 16_777_216;
    let mut state = 0x9e37_79b9u32;
    let mut next = || {
        state = state.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
        (state >> 8) as f32 / (1u32 << 24) as f32
    };
    let data: Vec<[f32; 3]> = (0..N)
        .map(|_| [next() * 1.6 - 0.3, next() * 1.6 - 0.3, next() * 1.6 - 0.3])
        .collect();
    let neg = Negative::new(N, 1, data);
    let s = Settings::default();
    let r = Renderer::new(&s, Some(&levels()), OutputSpace::Srgb);
    let (mut old, mut new) = (0.0f32, 0.0f32);
    let (mut dt_old, mut dt_new) = (f64::INFINITY, f64::INFINITY);
    for _ in 0..3 {
        // The hoisted scalar table loop (the previous renderer), then the
        // 4-wide NEON loop, both on the same rayon pool.
        let t = Instant::now();
        for p in r.render_scalar(&neg, None) {
            old += p[1];
        }
        dt_old = dt_old.min(t.elapsed().as_secs_f64());
        let t = Instant::now();
        for p in r.render(&neg, 0.0) {
            new += p[1];
        }
        dt_new = dt_new.min(t.elapsed().as_secs_f64());
    }
    for (label, dt, acc) in [("scalar", dt_old, old), ("4-wide", dt_new, new)] {
        println!(
            "{label}: {:.1} ms for 16 MP ({:.2} ns/px) [{:e}]",
            dt * 1e3,
            dt * 1e9 / N as f64,
            black_box(acc)
        );
    }
    println!("speedup x{:.2}", dt_old / dt_new);
}
