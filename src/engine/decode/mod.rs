//! Image ingestion: camera RAW (via `rawler`) and TIFF / JPEG / PNG scans.
//!
//! RAW files are kept in linear *camera* space together with a matrix to
//! linear MelissaRGB, so that the film-base white balance can be applied in
//! camera space exactly like Lightroom's WB eyedropper on the film border.

use std::path::Path;

use anyhow::{Context, Result};
use serde::{Deserialize, Serialize};

use super::color;
use super::icc;

mod develop;
mod geometry;

pub use geometry::{GeometryMap, crop, downscale, geometry, rotate_flip, straighten};

pub const RAW_EXTENSIONS: &[&str] = &[
    "dng", "cr2", "cr3", "crw", "nef", "nrw", "arw", "srf", "sr2", "raf", "orf", "rw2", "pef",
    "srw", "3fr", "fff", "iiq", "erf", "kdc", "dcr", "mos", "mef", "mrw", "x3f", "rwl", "raw",
];
pub const BITMAP_EXTENSIONS: &[&str] = &["tif", "tiff", "jpg", "jpeg", "png"];

pub fn is_supported(path: &Path) -> bool {
    let ext = path
        .extension()
        .and_then(|e| e.to_str())
        .unwrap_or("")
        .to_ascii_lowercase();
    RAW_EXTENSIONS.contains(&ext.as_str()) || BITMAP_EXTENSIONS.contains(&ext.as_str())
}

/// RAW or TIFF: the file types listed when a whole folder is opened.
/// JPEG/PNG are still accepted when opened individually.
pub fn is_folder_scan(path: &Path) -> bool {
    let ext = path
        .extension()
        .and_then(|e| e.to_str())
        .unwrap_or("")
        .to_ascii_lowercase();
    RAW_EXTENSIONS.contains(&ext.as_str()) || matches!(ext.as_str(), "tif" | "tiff")
}

pub fn is_raw(path: &Path) -> bool {
    let ext = path
        .extension()
        .and_then(|e| e.to_str())
        .unwrap_or("")
        .to_ascii_lowercase();
    RAW_EXTENSIONS.contains(&ext.as_str())
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct SourceInfo {
    pub make: String,
    pub model: String,
    pub full_width: usize,
    pub full_height: usize,
    /// EXIF exposure of the capture: shutter (s), f-number, ISO. Used to
    /// match exposure across a roll (NLPRolls `L19_1`).
    #[serde(default)]
    pub exposure: Option<[f64; 3]>,
    /// A demosaiced (LinearRaw) DNG, as scanner software writes them.
    #[serde(default)]
    pub linear_raw: bool,
    /// The TIFF/DNG Software tag (e.g. "VueScan 9.8", "SilverFast 9").
    #[serde(default)]
    pub software: String,
    /// A bitmap linearised with its embedded profile's own (non-sRGB) tone
    /// curves, so a Linear Scan source has no sRGB decode to undo.
    #[serde(default)]
    pub icc_trc: bool,
}

/// Bumped when decoding changes, so cached proxies are decoded again.
pub const DECODE_VERSION: u32 = 1;

/// Linear source pixels (camera RGB for RAW, linear RGB for bitmaps).
#[derive(Clone, Serialize, Deserialize)]
pub struct SourceImage {
    pub width: usize,
    pub height: usize,
    pub data: Vec<[f32; 3]>,
    /// Source space → linear MelissaRGB.
    pub to_melissa: [[f32; 3]; 3],
    /// Camera multipliers recorded by the camera (normalised to green = 1).
    pub as_shot_wb: [f32; 3],
    pub is_raw: bool,
    pub info: SourceInfo,
}

impl SourceImage {
    pub fn long_edge(&self) -> usize {
        self.width.max(self.height)
    }
}

/// Load an image. With `max_long_edge`, RAW files use a fast binning path and
/// the result is downscaled so its long edge is at most that size.
pub fn load(path: &Path, max_long_edge: Option<usize>) -> Result<SourceImage> {
    // One sequential read: decoders seeking over a network drive, and the
    // metadata probes opening the file again, are what make it slow.
    let bytes = std::fs::read(path).with_context(|| format!("read {}", path.display()))?;
    let mut img = if is_raw(path) {
        develop::load_raw(path, bytes, max_long_edge)?
    } else {
        load_bitmap(path, &bytes)?
    };
    if let Some(m) = max_long_edge
        && img.long_edge() > m
    {
        let (d, w, h) = downscale(&img.data, img.width, img.height, m);
        img.data = d;
        img.width = w;
        img.height = h;
    }
    Ok(img)
}

fn load_bitmap(path: &Path, bytes: &[u8]) -> Result<SourceImage> {
    use image::ImageDecoder;
    let mut decoder = image::ImageReader::new(std::io::Cursor::new(bytes))
        .with_guessed_format()?
        .into_decoder()
        .with_context(|| format!("decode {}", path.display()))?;
    let profile = decoder
        .icc_profile()
        .ok()
        .flatten()
        .and_then(|b| icc::parse(&b));
    let dynimg = image::DynamicImage::from_decoder(decoder)
        .with_context(|| format!("decode {}", path.display()))?;
    use rayon::prelude::*;
    let (w, h) = (dynimg.width() as usize, dynimg.height() as usize);
    let rgb = dynimg.into_rgb32f();
    // Scans are read in their embedded profile's primaries and tone curve.
    // Without one (or with sRGB's) they are taken as sRGB.
    let srgb = color::rgb_to_rgb(&color::SRGB, &color::MELISSA);
    let to_mel = match &profile {
        Some(p) if !p.is_srgb_primaries() => p.to_melissa(),
        _ => srgb,
    };
    let trc = profile.filter(|p| !p.is_srgb_trc()).map(|p| p.trc);
    let data: Vec<[f32; 3]> = match &trc {
        None => {
            let dec = color::srgb_decode_lut();
            rgb.as_raw()
                .par_chunks_exact(3)
                .map(|p| [dec.get(p[0]), dec.get(p[1]), dec.get(p[2])])
                .collect()
        }
        Some(trc) => {
            const N: usize = 4096;
            let luts: Vec<Vec<f32>> = trc
                .iter()
                .map(|c| {
                    (0..=N)
                        .map(|i| c.eval(i as f64 / N as f64) as f32)
                        .collect()
                })
                .collect();
            let dec = |c: usize, v: f32| {
                let x = v.clamp(0.0, 1.0) * N as f32;
                let i = (x as usize).min(N - 1);
                luts[c][i] + (luts[c][i + 1] - luts[c][i]) * (x - i as f32)
            };
            rgb.as_raw()
                .par_chunks_exact(3)
                .map(|p| [dec(0, p[0]), dec(1, p[1]), dec(2, p[2])])
                .collect()
        }
    };
    Ok(SourceImage {
        width: w,
        height: h,
        data,
        to_melissa: color::to_f32(&to_mel),
        as_shot_wb: [1.0; 3],
        is_raw: false,
        info: SourceInfo {
            make: String::new(),
            model: String::new(),
            full_width: w,
            full_height: h,
            exposure: None,
            linear_raw: false,
            software: tiff_software(&mut std::io::Cursor::new(bytes)).unwrap_or_default(),
            icc_trc: trc.is_some(),
        },
    })
}

/// The Software tag (305) of a TIFF-based file's first IFD.
fn tiff_software<R: std::io::Read + std::io::Seek>(f: &mut R) -> Option<String> {
    use std::io::SeekFrom;
    let mut head = [0u8; 8];
    f.read_exact(&mut head).ok()?;
    let le = match &head[..4] {
        b"II*\0" => true,
        b"MM\0*" => false,
        _ => return None,
    };
    let u16_at = |b: &[u8]| {
        if le {
            u16::from_le_bytes([b[0], b[1]])
        } else {
            u16::from_be_bytes([b[0], b[1]])
        }
    };
    let u32_at = |b: &[u8]| {
        let a = [b[0], b[1], b[2], b[3]];
        if le {
            u32::from_le_bytes(a)
        } else {
            u32::from_be_bytes(a)
        }
    };
    f.seek(SeekFrom::Start(u32_at(&head[4..]) as u64)).ok()?;
    let mut n = [0u8; 2];
    f.read_exact(&mut n).ok()?;
    let mut entries = vec![0u8; u16_at(&n) as usize * 12];
    f.read_exact(&mut entries).ok()?;
    let e = entries
        .chunks_exact(12)
        .find(|e| u16_at(e) == 305 && u16_at(&e[2..]) == 2)?;
    let count = u32_at(&e[4..]) as usize;
    let mut s = if count <= 4 {
        e[8..8 + count].to_vec()
    } else {
        f.seek(SeekFrom::Start(u32_at(&e[8..]) as u64)).ok()?;
        let mut s = vec![0u8; count.min(256)];
        f.read_exact(&mut s).ok()?;
        s
    };
    s.retain(|&c| c != 0);
    Some(String::from_utf8_lossy(&s).trim().to_string())
}
