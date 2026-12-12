use super::*;

#[test]
fn srgb_matrix_matches_reference() {
    let m = rgb_to_xyz(&SRGB);
    assert!((m[0][0] - 0.4124).abs() < 1e-3);
    assert!((m[1][1] - 0.7152).abs() < 1e-3);
    assert!((m[2][2] - 0.9505).abs() < 1e-3);
}

#[test]
fn white_maps_to_white() {
    let m = rgb_to_rgb(&MELISSA, &SRGB);
    let w = mat_vec(&m, [1.0, 1.0, 1.0]);
    for c in w {
        assert!((c - 1.0).abs() < 1e-6);
    }
    let m = rgb_to_rgb(&MELISSA, &PROPHOTO);
    let w = mat_vec(&m, [1.0, 1.0, 1.0]);
    for c in w {
        assert!((c - 1.0).abs() < 1e-3, "{w:?}");
    }
}

#[test]
fn delta_e2000_reference_pairs() {
    // Sharma, Wu & Dalal (2005) test data.
    let pairs = [
        ([50.0, 2.6772, -79.7751], [50.0, 0.0, -82.7485], 2.0425),
        ([50.0, -1.0, 2.0], [50.0, 0.0, 0.0], 2.3669),
        ([50.0, 2.5, 0.0], [73.0, 25.0, -18.0], 27.1492),
        (
            [60.2574, -34.0099, 36.2677],
            [60.4626, -34.1751, 39.4387],
            1.2644,
        ),
    ];
    for (a, b, de) in pairs {
        assert!((delta_e2000(a, b) - de).abs() < 1e-3, "{a:?} {b:?}");
    }
    let lab = [42.0, 18.0, -30.0];
    let back = xyz_to_lab(lab_to_xyz(lab, D50), D50);
    assert!(delta_e2000(lab, back) < 1e-9);
}

#[test]
fn encode_lut_is_exact_near_black() {
    fn adobe(v: f32) -> f32 {
        v.max(0.0).powf(1.0 / ADOBE_GAMMA)
    }
    let lut = EncodeLut::new(adobe);
    for v in [1e-7f32, 3e-5, 5e-4, 0.01, 0.18, 0.9] {
        assert!(
            (lut.get(v) - adobe(v)).abs() < 2e-5,
            "{v}: {} vs {}",
            lut.get(v),
            adobe(v)
        );
    }
}

#[test]
fn gamut_compression_keeps_in_gamut_colours_and_hue() {
    use super::super::settings::OutputSpace;
    let w = output_luma(OutputSpace::Srgb);
    assert!((w.iter().sum::<f32>() - 1.0).abs() < 1e-4);
    // Well inside the gamut: untouched.
    let c = [0.4, 0.3, 0.2];
    assert_eq!(compress_gamut(c, w), c);
    // A ProPhoto red far outside sRGB lands inside, with its luminance
    // and its hue (the direction from grey) kept.
    let m = to_f32(&rgb_to_rgb(&MELISSA, &SRGB));
    let red = mul3(&m, [0.6, 0.05, 0.03]);
    assert!(red.iter().any(|v| *v < 0.0 || *v > 1.0), "{red:?}");
    let out = compress_gamut(red, w);
    assert!(out.iter().all(|v| (0.0..=1.0).contains(v)), "{out:?}");
    let y = |c: [f32; 3]| c[0] * w[0] + c[1] * w[1] + c[2] * w[2];
    assert!((y(out) - y(red)).abs() < 1e-5);
    let g = y(red);
    let r = (out[1] - g) / (red[1] - g);
    for c in 0..3 {
        assert!(((out[c] - g) - r * (red[c] - g)).abs() < 1e-5);
    }
    // Monotone: more chroma never comes out with less.
    let more = compress_gamut(mul3(&m, [0.7, 0.03, 0.02]), w);
    assert!(more[0] - y(more) >= out[0] - y(out) - 1e-4);
}

#[test]
fn hsv_roundtrip() {
    let c = [0.2, 0.5, 0.9];
    let (h, s, v) = rgb_to_hsv(c);
    let r = hsv_to_rgb(h, s, v);
    for i in 0..3 {
        assert!((c[i] - r[i]).abs() < 1e-5);
    }
}
