//! Stage-by-stage wall-clock profile of the engine on a realistic 16 MP
//! negative frame and its 1024-px proxy, so each optimization wave can be
//! measured against exact before/after numbers.
//!
//! ```text
//! cargo test --release backend_perf_profile -- --ignored --nocapture
//! ```

use std::hint::black_box;
use std::path::PathBuf;
use std::time::Instant;

use super::color;
use super::decode::{self, SourceImage, SourceInfo};
use super::pipeline::{self, Renderer};
use super::settings::{
    BurnStroke, ExportSettings, FilmMetadata, OutputSpace, Settings, Sharpening,
};
use super::{denoise, export, frame, gainmap, look, presets};

const W: usize = 4800;
const H: usize = 3200;
const PROXY: usize = 1024;
/// Best-of-N runs per stage.
const RUNS: usize = 3;
/// The orange mask of an unexposed C-41 negative.
const BASE: [f32; 3] = [0.82, 0.52, 0.34];
const IDENTITY: [[f32; 3]; 3] = [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]];

/// Deterministic value in 0..1 from a pixel index (splitmix64).
fn noise(i: usize) -> f32 {
    let mut x = i as u64 ^ 0x9e37_79b9_7f4a_7c15;
    x = (x ^ (x >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
    x = (x ^ (x >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
    ((x ^ (x >> 31)) >> 40) as f32 / (1u64 << 24) as f32
}

fn image(data: Vec<[f32; 3]>, w: usize, h: usize) -> SourceImage {
    SourceImage {
        width: w,
        height: h,
        data,
        to_melissa: IDENTITY,
        as_shot_wb: [1.0; 3],
        is_raw: false,
        info: SourceInfo {
            full_width: w,
            full_height: h,
            ..SourceInfo::default()
        },
    }
}

/// A deterministic 16 MP negative: orange mask on the outer 4 % border, a
/// smooth scene with gradients, hard edges and grain inside it.
fn source() -> SourceImage {
    let mut data = Vec::with_capacity(W * H);
    for y in 0..H {
        for x in 0..W {
            if x * 25 < W || y * 25 < H || (W - 1 - x) * 25 < W || (H - 1 - y) * 25 < H {
                data.push(BASE);
                continue;
            }
            let (u, v) = (x as f32 / W as f32, y as f32 / H as f32);
            let level = 0.28 + 0.35 * (1.0 - v) + 0.12 * (u * 8.0).sin().abs();
            let edge = if (0.30..0.335).contains(&u) || (0.64..0.665).contains(&v) {
                0.18
            } else {
                0.0
            };
            let grain = (noise(y * W + x) - 0.5) * 0.04;
            let level = (level + edge + grain).clamp(0.04, 0.98);
            data.push([
                BASE[0] * level,
                BASE[1] * level * 0.98,
                BASE[2] * level * 1.02,
            ]);
        }
    }
    image(data, W, H)
}

/// The RGGB colour at a site.
fn bayer_color(y: usize, x: usize) -> usize {
    [0, 1, 1, 2][((y & 1) << 1) | (x & 1)]
}

fn bayer(src: &SourceImage) -> Vec<f32> {
    (0..W * H)
        .map(|i| src.data[i][bayer_color(i / W, i % W)])
        .collect()
}

fn stroke(points: Vec<[f32; 2]>, ev: f32) -> BurnStroke {
    BurnStroke {
        points,
        radius: 0.10,
        feather: 50.0,
        flow: 50.0,
        ev,
        erase: false,
    }
}

fn burn_strokes() -> Vec<BurnStroke> {
    vec![
        stroke(vec![[0.15, 0.35], [0.55, 0.40], [0.80, 0.55]], -1.2),
        stroke(vec![[0.50, 0.85], [0.65, 0.70]], 0.8),
    ]
}

/// Temporary files removed when the test ends, also on panic.
#[derive(Default)]
struct TempFiles(Vec<PathBuf>);

impl TempFiles {
    fn path(&mut self, name: &str) -> PathBuf {
        let p = std::env::temp_dir().join(format!("nlp_perf_{}_{name}", std::process::id()));
        self.0.push(p.clone());
        p
    }
}

impl Drop for TempFiles {
    fn drop(&mut self) {
        for p in &self.0 {
            let _ = std::fs::remove_file(p);
        }
    }
}

/// Best-of-`runs` milliseconds of `op(setup())`; setup is not timed.
fn best_of<T, U>(runs: usize, mut setup: impl FnMut() -> T, mut op: impl FnMut(T) -> U) -> f64 {
    let mut best = f64::INFINITY;
    for _ in 0..runs {
        let input = setup();
        let t = Instant::now();
        black_box(op(input));
        best = best.min(t.elapsed().as_secs_f64() * 1000.0);
    }
    best
}

fn print_table(rows: &[(&str, f64)]) {
    println!("\n{:<42} {:>10}", "stage", "best ms");
    println!("{}", "-".repeat(53));
    for &(name, ms) in rows {
        println!("{name:<42} {ms:>10.2}");
    }
    let total: f64 = rows.iter().map(|r| r.1).sum();
    println!("{:<42} {total:>10.2}", "sum of stages");
}

#[rustfmt::skip]
#[test]
#[ignore]
fn backend_perf_profile() {
    macro_rules! stage {
        ($rows:expr, $name:expr, $setup:expr, $op:expr) => {
            $rows.push(($name, best_of(RUNS, $setup, $op)));
        };
    }

    let mut temps = TempFiles::default();
    let src = source();
    let s = Settings::default();
    let base = pipeline::auto_base(&src, &s);
    let (pdata, pw, ph) = decode::downscale(&src.data, W, H, PROXY);
    let proxy = image(pdata, pw, ph);
    let mut rows: Vec<(&str, f64)> = Vec::new();

    let mosaic = bayer(&src);
    stage!(rows, "demosaic::rcd (16MP)", || (), |_| super::demosaic::rcd(&mosaic, W, H, bayer_color));
    drop(mosaic);

    // A 16-bit TIFF source for the load and whole-export stages, stored
    // sRGB-encoded so `decode::load` recovers the synthetic negative.
    let icc = color::icc_for(OutputSpace::Srgb);
    let info = src.info.clone();
    let meta = FilmMetadata::default();
    let encoded: Vec<[f32; 3]> = src.data.iter().map(|p| p.map(color::srgb_encode)).collect();
    let (raw_path, zip_path) = (temps.path("src_raw.tif"), temps.path("src_zip.tif"));
    for (path, zip) in [(&raw_path, false), (&zip_path, true)] {
        export::write_tiff(path, W, H, &encoded, true, zip, &icc, &meta, &info).expect("source");
    }
    drop(encoded);

    stage!(rows, "decode::load 16b TIFF raw (16MP)", || (), |_| decode::load(&raw_path, None).unwrap());
    stage!(rows, "decode::load 16b TIFF zip (16MP)", || (), |_| decode::load(&zip_path, None).unwrap());
    stage!(rows, "decode::geometry noop (16MP)", || (), |_| decode::geometry(&src.data, W, H, 0, false, 0.0, [0.0; 4]));
    stage!(rows, "decode::geometry rot90+str+crop (16MP)", || (), |_| decode::geometry(&src.data, W, H, 1, false, 1.7, [5.0; 4]));
    stage!(rows, "decode::downscale 16MP->1024", || (), |_| decode::downscale(&src.data, W, H, PROXY));
    stage!(rows, "pipeline::auto_base (16MP)", || (), |_| pipeline::auto_base(&src, &s));
    stage!(rows, "pipeline::auto_base (1024px)", || (), |_| pipeline::auto_base(&proxy, &s));
    stage!(rows, "frame::detect (1024px)", || (), |_| frame::detect(&proxy, &s, base));
    stage!(rows, "pipeline::prepare_density noop (16MP)", || (), |_| pipeline::prepare_density(&src, &s, base));
    let mut geometry = s.clone();
    geometry.rotation = 1;
    geometry.straighten = 1.7;
    geometry.crop = [5.0; 4];
    stage!(rows, "pipeline::prepare_density crop+str (16MP)", || (), |_| pipeline::prepare_density(&src, &geometry, base));

    let neg16 = pipeline::prepare_density(&src, &s, base);
    stage!(rows, "denoise::chroma amt=25 (16MP)", || neg16.clone(), |mut n| { denoise::chroma(&mut n, 25.0, 1.0); n });
    stage!(rows, "denoise::chroma amt=75 (16MP)", || neg16.clone(), |mut n| { denoise::chroma(&mut n, 75.0, 1.0); n });

    let proxy_neg = pipeline::prepare_density(&proxy, &s, base);
    stage!(rows, "pipeline::analyze (1024px)", || (), |_| pipeline::analyze(&proxy_neg, &s, base, None));
    let analysis = pipeline::analyze(&proxy_neg, &s, base, None);

    let renderer = Renderer::new(&s, Some(&analysis.levels), OutputSpace::Srgb);
    stage!(rows, "Renderer::render Frontier no-sharpen (16MP)", || (), |_| renderer.render(&neg16, 0.0));
    let rendered = renderer.render(&neg16, 0.0);

    let mut burn_s = s.clone();
    burn_s.burn = burn_strokes();
    let mut burn_neg = pipeline::prepare_density(&src, &burn_s, base);
    pipeline::attach_local(&mut burn_neg, &src, &burn_s);
    assert!(burn_neg.local.is_some(), "burn strokes made no map");
    let burn_renderer = Renderer::new(&burn_s, Some(&analysis.levels), OutputSpace::Srgb);
    stage!(rows, "Renderer::render Frontier+burn (16MP)", || (), |_| burn_renderer.render(&burn_neg, 0.0));

    let sd = presets::sharpening(Sharpening::Lab).expect("Lab sharpening");
    stage!(rows, "look::sharpen Lab (16MP)", || rendered.clone(), |mut px| { look::sharpen(&mut px, W, H, sd, 1.0); px });

    let (out_zip, out_raw) = (temps.path("out_zip.tif"), temps.path("out_raw.tif"));
    let write = |path: &PathBuf, zip: bool| {
        export::write_tiff(path, W, H, &rendered, true, zip, &icc, &meta, &info).unwrap()
    };
    stage!(rows, "export::write_tiff 16b ZIP (16MP)", || (), |_| write(&out_zip, true));
    stage!(rows, "export::write_tiff 16b raw (16MP)", || (), |_| write(&out_raw, false));

    let ex = ExportSettings { jpeg_quality: 95, hdr: true, ..ExportSettings::default() };
    let jpg = temps.path("export.jpg");
    stage!(rows, "export::export_frame JPG q95+HDR (16MP)", || (), |_| export::export_frame(&raw_path, &s, Some(&analysis), None, &meta, &ex, &jpg).unwrap());
    stage!(rows, "Renderer::hdr_gain + encode_gain_map (16MP)", || (), |_| gainmap::encode_gain_map(&renderer.hdr_gain(&neg16).unwrap(), W, H));

    println!("\n16 MP negative ({}x{}) · proxy {}x{}", W, H, pw, ph);
    print_table(&rows);
}
