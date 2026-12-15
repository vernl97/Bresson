use super::color::{self, Mat3};

/// Shutter, aperture and ISO from the raw file's EXIF, when all three exist.
pub(super) fn raw_exposure(
    dec: &dyn rawler::decoders::Decoder,
    src: &rawler::rawsource::RawSource,
) -> Option<[f64; 3]> {
    let exif = dec
        .raw_metadata(src, &rawler::decoders::RawDecodeParams::default())
        .ok()?
        .exif;
    let ratio = |r: rawler::formats::tiff::Rational| (r.d != 0).then(|| r.n as f64 / r.d as f64);
    let t = exif.exposure_time.and_then(ratio)?;
    let n = exif.fnumber.and_then(ratio)?;
    let iso = exif
        .iso_speed_ratings
        .map(f64::from)
        .or(exif.iso_speed.map(f64::from))?;
    (t > 0.0 && n > 0.0 && iso > 0.0).then_some([t, n, iso])
}

pub(super) fn camera_matrix(raw: &rawler::RawImage) -> Mat3 {
    use rawler::imgop::xyz::Illuminant;
    let found = raw.color_matrix_find_first([
        Illuminant::D65,
        Illuminant::D55,
        Illuminant::Daylight,
        Illuminant::D50,
        Illuminant::D75,
        Illuminant::Flash,
        Illuminant::A,
    ]);
    let xyz2cam: Mat3 = match found {
        Some((_, m)) if m.len() >= 9 => [
            [m[0] as f64, m[1] as f64, m[2] as f64],
            [m[3] as f64, m[4] as f64, m[5] as f64],
            [m[6] as f64, m[7] as f64, m[8] as f64],
        ],
        _ => color::mat_inv(&color::rgb_to_xyz(&color::SRGB)),
    };
    // rgb (Melissa) -> cam, rows normalised so that RGB white maps to camera white.
    let mut rgb2cam = color::mat_mul(&xyz2cam, &color::rgb_to_xyz(&color::MELISSA));
    for row in rgb2cam.iter_mut() {
        let s: f64 = row.iter().sum();
        if s.abs() > 1e-9 {
            for v in row.iter_mut() {
                *v /= s;
            }
        }
    }
    color::mat_inv(&rgb2cam)
}
