use super::*;
use image::ImageEncoder;
use std::time::Instant;

/// APPn payloads, in order, with the marker number (0 = APP0).
fn app_segments(jpeg: &[u8]) -> Vec<(u8, &[u8])> {
    let mut v = Vec::new();
    let mut i = 2;
    while i + 4 <= jpeg.len() && jpeg[i] == 0xFF && (0xE0..=0xEF).contains(&jpeg[i + 1]) {
        let len = u16::from_be_bytes([jpeg[i + 2], jpeg[i + 3]]) as usize;
        v.push((jpeg[i + 1] - 0xE0, &jpeg[i + 4..i + 2 + len]));
        i += 2 + len;
    }
    v
}

/// A smooth RGB gradient with a low-frequency colour wave.
fn gradient(w: usize, h: usize) -> Vec<u8> {
    let mut v = Vec::with_capacity(w * h * 3);
    for y in 0..h {
        for x in 0..w {
            let (fx, fy) = (x as f32 / w as f32, y as f32 / h as f32);
            let wave =
                (fx * 6.0 * std::f32::consts::PI).sin() * (fy * 4.0 * std::f32::consts::PI).cos();
            let p = [fx, fy, 0.5 + 0.5 * wave];
            for c in p {
                v.push((c.clamp(0.0, 1.0) * 255.0).round() as u8);
            }
        }
    }
    v
}

fn image_jpeg(
    data: &[u8],
    w: usize,
    h: usize,
    quality: u8,
    icc: &[u8],
    meta: &FilmMetadata,
) -> Vec<u8> {
    let mut v = Vec::new();
    let mut enc = image::codecs::jpeg::JpegEncoder::new_with_quality(&mut v, quality);
    enc.set_icc_profile(icc.to_vec()).unwrap();
    enc.set_exif_metadata(build_exif(meta)).unwrap();
    enc.write_image(data, w as u32, h as u32, image::ExtendedColorType::Rgb8)
        .unwrap();
    v
}

fn test_meta() -> FilmMetadata {
    FilmMetadata {
        camera_make: "Leica".into(),
        camera_model: "M6".into(),
        film_stock: "Portra 400".into(),
        film_iso: "400".into(),
        shutter_speed: "1/125".into(),
        aperture: "f/2.8".into(),
        ..Default::default()
    }
}

/// Mean and max absolute error per channel of `a` against `b`.
fn error(a: &image::RgbImage, b: &image::RgbImage) -> ([f64; 3], [u8; 3]) {
    let (mut sum, mut max) = ([0f64; 3], [0u8; 3]);
    for (p, q) in a.pixels().zip(b.pixels()) {
        for (c, (x, y)) in p.0.iter().zip(q.0.iter()).enumerate() {
            let d = x.abs_diff(*y);
            sum[c] += f64::from(d);
            max[c] = max[c].max(d);
        }
    }
    (sum.map(|s| s / (a.width() * a.height()) as f64), max)
}

fn assert_close(err: ([f64; 3], [u8; 3]), what: &str) {
    for (c, (&mean, &max)) in err.0.iter().zip(err.1.iter()).enumerate() {
        assert!(mean < 0.5, "{what}: mean error {mean:.3} in channel {c}");
        assert!(max < 8, "{what}: max error {max} in channel {c}");
    }
}

/// The strips join into a stream the image crate decodes to the same
/// pixels as one single-stream encode, and to nearly the same file size.
#[test]
fn round_trip_is_equivalent_to_the_image_encoder() {
    let (w, h) = (400, 300);
    let data = gradient(w, h);
    let meta = test_meta();
    let icc = vec![7u8; 5_000];
    let old = image_jpeg(&data, w, h, 90, &icc, &meta);
    let new = encode_rgb(w, h, &data, 90, &icc, &meta).unwrap();
    let decoded = |j: &[u8]| image::load_from_memory(j).unwrap().to_rgb8();
    let (a, b) = (decoded(&old), decoded(&new));
    assert_eq!((b.width(), b.height()), (w as u32, h as u32));

    assert_close(error(&a, &b), "against the image encoder");
    let ratio = new.len() as f64 / old.len() as f64;
    assert!((0.85..=1.15).contains(&ratio), "file size ratio {ratio:.3}");

    // The header says the full size and declares the restart interval.
    let sof = find_segment(&new, 0xC0).unwrap();
    assert_eq!(u16::from_be_bytes([new[sof + 5], new[sof + 6]]), h as u16);
    assert!(find_segment(&new, 0xDD).is_some(), "DRI segment");
}

/// A gradient survives a q100 round trip within the tolerance.
#[test]
fn gradient_round_trip() {
    let (w, h) = (400, 300);
    let mut data = Vec::with_capacity(w * h * 3);
    for y in 0..h {
        for x in 0..w {
            let t = ((x + y) as f32 / (w + h - 2) as f32 * 255.0).round() as u8;
            data.extend_from_slice(&[t, t, t]);
        }
    }
    let new = encode_rgb(w, h, &data, 100, &[], &FilmMetadata::default()).unwrap();
    let decoded = image::load_from_memory(&new).unwrap().to_rgb8();
    let source = image::RgbImage::from_raw(w as u32, h as u32, data).unwrap();
    assert_close(error(&decoded, &source), "gradient round trip");
}

#[test]
fn icc_is_split_into_chunks_and_exif_is_embedded() {
    let (w, h) = (64, 48);
    let data = gradient(w, h);
    let meta = FilmMetadata {
        camera_make: "Leica".into(),
        camera_model: "M6".into(),
        ..Default::default()
    };
    // Large enough for two ICC segments.
    let icc: Vec<u8> = (0..70_000).map(|i| (i % 251) as u8).collect();
    let jpeg = encode_rgb(w, h, &data, 90, &icc, &meta).unwrap();
    assert_eq!(&jpeg[..2], &[0xFF, 0xD8]);

    let segs = app_segments(&jpeg);
    let exif = segs
        .iter()
        .find(|(n, p)| *n == 1 && p.starts_with(b"Exif\0\0"))
        .expect("APP1 EXIF segment");
    assert!(exif.1.windows(5).any(|w| w == b"Leica"));
    assert!(exif.1.windows(3).any(|w| w == b"M6\0"));

    let chunks: Vec<_> = segs
        .iter()
        .filter(|(n, p)| *n == 2 && p.starts_with(b"ICC_PROFILE\0"))
        .collect();
    assert_eq!(chunks.len(), 2, "70 KB profile in two APP2 segments");
    let mut profile = Vec::new();
    for (i, (_, p)) in chunks.iter().enumerate() {
        assert_eq!(p[12], i as u8 + 1, "chunk number");
        assert_eq!(p[13], 2, "chunk count");
        profile.extend_from_slice(&p[14..]);
    }
    assert_eq!(profile, icc);

    // The result is a baseline JPEG that the image crate decodes.
    assert!(find_segment(&jpeg, 0xC0).is_some(), "baseline SOF0");
    let img = image::load_from_memory(&jpeg).unwrap();
    assert_eq!((img.width(), img.height()), (w as u32, h as u32));
}

/// The integer divider reproduces the reference float rounding for every
/// divisor and the whole DCT coefficient range.
#[test]
fn quantizer_matches_f32_rounding() {
    for q in 1..=255u8 {
        let quant = sample::Quant::new(q);
        for a in -2048..=2048i32 {
            let want = (a as f32 / f32::from(q)).round() as i32;
            assert_eq!(sample::quantize_one(a, quant), want, "q={q} a={a}");
        }
    }
}

/// Parallel grey strips decode exactly like one grey stream.
#[test]
fn grey_strips_decode_like_one_stream() {
    let (w, h) = (400, 300);
    let gray: Vec<u8> = (0..w * h).map(|i| ((i * 37) % 251) as u8).collect();
    let one = encoder::encode_gray(&gray, w, h, 90);
    let split = encode_gray(w, h, &gray, 90).unwrap();
    assert!(find_segment(&split, 0xDD).is_some(), "DRI segment");
    let a = image::load_from_memory(&one).unwrap().to_luma8();
    let b = image::load_from_memory(&split).unwrap().to_luma8();
    assert_eq!((b.width(), b.height()), (w as u32, h as u32));
    assert_eq!(a.as_raw(), b.as_raw());
}

/// Each stream our encoder writes is byte for byte the reference encoder's.
#[test]
fn streams_match_the_image_encoder() {
    let (w, h) = (400, 300);
    let data = gradient(w, h);
    let meta = test_meta();
    let icc = vec![7u8; 5_000];
    let exif = build_exif(&meta);
    let old = image_jpeg(&data, w, h, 90, &icc, &meta);
    let new = encoder::encode_rgb(&data, w, h, 90, Some(&exif), Some(&icc)).unwrap();
    assert_eq!(old, new, "RGB stream");

    // Odd dimensions exercise both edge-padded blocks.
    let odd = gradient(37, 29);
    let old = image_jpeg(&odd, 37, 29, 95, &icc, &meta);
    let new = encoder::encode_rgb(&odd, 37, 29, 95, Some(&exif), Some(&icc)).unwrap();
    assert_eq!(old, new, "odd-sized RGB stream");

    let gray: Vec<u8> = (0..w * h).map(|i| (i * 37 % 251) as u8).collect();
    let mut old_gray = Vec::new();
    let enc = image::codecs::jpeg::JpegEncoder::new_with_quality(&mut old_gray, 90);
    enc.write_image(&gray, w as u32, h as u32, image::ExtendedColorType::L8)
        .unwrap();
    let new_gray = encoder::encode_gray(&gray, w, h, 90);
    assert_eq!(old_gray, new_gray, "grey stream");
}

/// Encode time alone, old vs new, on a 12 MP frame.
#[test]
#[ignore]
fn encode_timing() {
    let (w, h) = (4000, 3000);
    // A photo-like synthetic: gradients plus fine structure.
    let mut data = Vec::with_capacity(w * h * 3);
    for y in 0..h {
        for x in 0..w {
            let n = ((x * 7 + y * 13) % 19) as u8;
            data.push((x * 255 / w) as u8 ^ n);
            data.push((y * 255 / h) as u8 ^ n);
            data.push((((x + y) * 255 / (w + h)) as u8).wrapping_add(n / 2));
        }
    }
    let meta = FilmMetadata::default();
    let icc = vec![0u8; 5_000];
    let (mut old, mut new) = (u128::MAX, u128::MAX);
    for _ in 0..3 {
        let t = Instant::now();
        let j = image_jpeg(&data, w, h, 95, &icc, &meta);
        old = old.min(t.elapsed().as_millis());
        let t = Instant::now();
        let j2 = encode_rgb(w, h, &data, 95, &icc, &meta).unwrap();
        new = new.min(t.elapsed().as_millis());
        assert!(j2.len() as f64 / j.len() as f64 > 0.85);
    }
    println!("4000x3000 q95: image one stream {old} ms, parallel strips {new} ms");
}
