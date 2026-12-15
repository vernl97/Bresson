use std::path::{Path, PathBuf};

use super::*;
use crate::engine::color;
use crate::engine::export;
use crate::engine::settings::OutputSpace;

struct TempDir(PathBuf);

impl TempDir {
    fn new() -> Self {
        use std::sync::atomic::{AtomicUsize, Ordering};
        static COUNTER: AtomicUsize = AtomicUsize::new(0);
        let n = COUNTER.fetch_add(1, Ordering::Relaxed);
        let path = std::env::temp_dir().join(format!("nlp_decode_{}_{n}", std::process::id()));
        std::fs::create_dir_all(&path).unwrap();
        Self(path)
    }

    fn join(&self, name: &str) -> PathBuf {
        self.0.join(name)
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn noisy_pixels(w: usize, h: usize) -> Vec<[f32; 3]> {
    (0..w * h)
        .map(|i| {
            let v = |k: usize| {
                let x = (i as u64).wrapping_mul(0x9e37_79b9_7f4a_7c15) ^ (k as u64 * 0xbf58_476d);
                ((x >> 40) as f32) / 255.0
            };
            [v(0), v(1), v(2)]
        })
        .collect()
}

fn assert_proxy_matches(path: &Path, max: usize) {
    let full = super::load(path, None).unwrap();
    let (want, w, h) = downscale(&full.data, full.width, full.height, max);
    let got = super::load(path, Some(max)).unwrap();
    assert_eq!((got.width, got.height), (w, h), "{}", path.display());
    assert_eq!(
        (got.info.full_width, got.info.full_height),
        (full.width, full.height),
        "{}",
        path.display()
    );
    assert_eq!(got.info.icc_trc, full.info.icc_trc);
    assert_eq!(got.data.len(), want.len());
    for (i, (a, b)) in got.data.iter().zip(&want).enumerate() {
        assert_eq!(
            a.map(f32::to_bits),
            b.map(f32::to_bits),
            "{} px {i}",
            path.display()
        );
    }
}

#[test]
#[ignore]
fn decode_proxy_profile() {
    use std::time::Instant;
    let dir = TempDir::new();
    let (w, h) = (4800, 3200);
    let px: Vec<[f32; 3]> = (0..w * h)
        .map(|i| {
            let x = i % w;
            let y = i / w;
            let v = ((x * 7 + y * 13) % 251) as f32 / 251.0;
            [v, (v * 1.1).min(1.0), (v * 0.9).max(0.0)]
        })
        .collect();
    let icc = color::icc_for(OutputSpace::Srgb);
    let mut files = Vec::new();
    for (name, zip) in [("raw.tif", false), ("zip.tif", true)] {
        let p = dir.join(name);
        export::write_tiff(
            &p,
            w,
            h,
            &px,
            true,
            zip,
            &icc,
            &Default::default(),
            &Default::default(),
        )
        .unwrap();
        files.push((name.to_string(), p));
    }
    let rgb8: Vec<u8> = px
        .iter()
        .flat_map(|p| p.map(|v| (v * 255.0).round() as u8))
        .collect();
    let img8 = image::RgbImage::from_raw(w as u32, h as u32, rgb8).unwrap();
    let jpg = dir.join("scan.jpg");
    img8.save_with_format(&jpg, image::ImageFormat::Jpeg)
        .unwrap();
    files.push(("scan.jpg".into(), jpg));
    let png = dir.join("scan.png");
    img8.save_with_format(&png, image::ImageFormat::Png)
        .unwrap();
    files.push(("scan.png".into(), png));
    for (name, path) in files {
        let full_ms = (0..3)
            .map(|_| {
                let t = Instant::now();
                let img = super::load(&path, None).unwrap();
                std::hint::black_box(img.data.len());
                t.elapsed().as_secs_f64() * 1000.0
            })
            .fold(f64::INFINITY, f64::min);
        let old_ms = (0..3)
            .map(|_| {
                let t = Instant::now();
                let img = super::load(&path, None).unwrap();
                let (d, _, _) = downscale(&img.data, img.width, img.height, 1024);
                std::hint::black_box(d.len());
                t.elapsed().as_secs_f64() * 1000.0
            })
            .fold(f64::INFINITY, f64::min);
        let new_ms = (0..3)
            .map(|_| {
                let t = Instant::now();
                let img = super::load(&path, Some(1024)).unwrap();
                std::hint::black_box(img.data.len());
                t.elapsed().as_secs_f64() * 1000.0
            })
            .fold(f64::INFINITY, f64::min);
        println!(
            "{name}: full {full_ms:.1} ms, old proxy {old_ms:.1} ms, new proxy {new_ms:.1} ms"
        );
    }
}

#[test]
fn tiff_proxy_matches_full_load_and_downscale() {
    let dir = TempDir::new();
    let (w, h) = (67, 43);
    let px = noisy_pixels(w, h);
    for (sixteen, zip) in [(true, false), (true, true), (false, false), (false, true)] {
        for space in [OutputSpace::Srgb, OutputSpace::AdobeRgb] {
            let name = format!(
                "t{}_{}_{}.tif",
                u8::from(sixteen),
                u8::from(zip),
                match space {
                    OutputSpace::AdobeRgb => "adobe",
                    _ => "srgb",
                }
            );
            let path = dir.join(&name);
            let icc = color::icc_for(space);
            export::write_tiff(
                &path,
                w,
                h,
                &px,
                sixteen,
                zip,
                &icc,
                &Default::default(),
                &Default::default(),
            )
            .unwrap();
            assert_proxy_matches(&path, 29);
            assert_proxy_matches(&path, 50);
        }
    }
}

#[test]
fn tiff_strips_and_predictor_proxy_match_full_load_and_downscale() {
    use ::tiff::encoder::{Compression, DeflateLevel, Predictor, TiffEncoder, colortype};
    let dir = TempDir::new();
    let (w, h) = (31, 19);
    let samples: Vec<u16> = (0..w * h * 3)
        .map(|i| ((i * 7919 + 12345) % 65536) as u16)
        .collect();
    for pred in [Predictor::None, Predictor::Horizontal] {
        for deflate in [false, true] {
            for rps in [1, 3, 7, h] {
                let path = dir.join(&format!(
                    "v_{}_{}_{rps}.tif",
                    matches!(pred, Predictor::Horizontal),
                    u8::from(deflate),
                    rps = rps
                ));
                let f = std::fs::File::create(&path).unwrap();
                let mut enc = TiffEncoder::new(f).unwrap();
                if deflate {
                    enc = enc.with_compression(Compression::Deflate(DeflateLevel::Balanced));
                }
                if matches!(pred, Predictor::Horizontal) {
                    enc = enc.with_predictor(pred);
                }
                let mut img = enc
                    .new_image::<colortype::RGB16>(w as u32, h as u32)
                    .unwrap();
                img.rows_per_strip(rps as u32).unwrap();
                img.write_data(&samples).unwrap();
                assert_proxy_matches(&path, 11);
            }
        }
    }
}

#[test]
fn image_crate_proxy_matches_full_load_and_downscale() {
    let dir = TempDir::new();
    let (w, h) = (67, 43);
    let px = noisy_pixels(w, h);
    let rgb8: Vec<u8> = px
        .iter()
        .flat_map(|p| p.map(|v| (v * 255.0).round() as u8))
        .collect();
    let img8 = image::RgbImage::from_raw(w as u32, h as u32, rgb8).unwrap();
    let png = dir.join("scan.png");
    img8.save_with_format(&png, image::ImageFormat::Png)
        .unwrap();
    assert_proxy_matches(&png, 29);
    let jpg = dir.join("scan.jpg");
    img8.save_with_format(&jpg, image::ImageFormat::Jpeg)
        .unwrap();
    assert_proxy_matches(&jpg, 29);

    let rgb16: Vec<u16> = px
        .iter()
        .flat_map(|p| p.map(|v| (v * 65535.0).round() as u16))
        .collect();
    let img16 =
        image::ImageBuffer::<image::Rgb<u16>, Vec<u16>>::from_raw(w as u32, h as u32, rgb16)
            .unwrap();
    let png16 = dir.join("scan16.png");
    img16
        .save_with_format(&png16, image::ImageFormat::Png)
        .unwrap();
    assert_proxy_matches(&png16, 29);
}
