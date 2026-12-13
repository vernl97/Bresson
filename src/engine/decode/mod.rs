//! Image ingestion: camera RAW (via `rawler`) and TIFF / JPEG / PNG scans.
//!
//! RAW files are kept in linear *camera* space together with a matrix to
//! linear MelissaRGB, so that the film-base white balance can be applied in
//! camera space exactly like Lightroom's WB eyedropper on the film border.

use std::path::Path;
use std::sync::OnceLock;

use anyhow::{Context, Result};
use serde::{Deserialize, Serialize};

use super::color;
use super::icc;

mod develop;
mod geometry;

#[cfg(test)]
pub use geometry::crop;
pub(crate) use geometry::geometry_cow;
pub use geometry::{GeometryMap, downscale, geometry, rotate_flip, straighten};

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
    // Straight 8/16-bit RGB strips (the usual scanner TIFF) bypass `image`
    // entirely; anything unusual falls through to it.
    if let Some(res) = try_load_tiff_fast(bytes) {
        return res.with_context(|| format!("decode {}", path.display()));
    }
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
    let (w, h) = (dynimg.width() as usize, dynimg.height() as usize);
    // Scans are read in their embedded profile's primaries and tone curve.
    // Without one (or with sRGB's) they are taken as sRGB.
    let srgb = color::rgb_to_rgb(&color::SRGB, &color::MELISSA);
    let to_mel = match &profile {
        Some(p) if !p.is_srgb_primaries() => p.to_melissa(),
        _ => srgb,
    };
    let trc = profile.filter(|p| !p.is_srgb_trc()).map(|p| p.trc);
    let data = bitmap_to_linear(dynimg, trc.as_ref());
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

/// Decode a `w`×`h` scan's palette of values into linear RGB.
///
/// The 8- and 16-bit RGB(A) variants are converted straight from the sample
/// buffer through a single table lookup per channel; other layouts (grey,
/// float, palette) still go through `into_rgb32f`.
fn bitmap_to_linear(dynimg: image::DynamicImage, trc: Option<&[icc::Curve; 3]>) -> Vec<[f32; 3]> {
    use image::DynamicImage as D;
    use rayon::prelude::*;
    match trc {
        None => match dynimg {
            D::ImageRgb8(img) => {
                let lut = srgb_u8_lut();
                img.as_raw()
                    .par_chunks_exact(3)
                    .map(|p| [lut[p[0] as usize], lut[p[1] as usize], lut[p[2] as usize]])
                    .collect()
            }
            D::ImageRgba8(img) => {
                let lut = srgb_u8_lut();
                img.as_raw()
                    .par_chunks_exact(4)
                    .map(|p| [lut[p[0] as usize], lut[p[1] as usize], lut[p[2] as usize]])
                    .collect()
            }
            D::ImageRgb16(img) => {
                let lut = srgb_u16_lut();
                img.as_raw()
                    .par_chunks_exact(3)
                    .map(|p| [lut[p[0] as usize], lut[p[1] as usize], lut[p[2] as usize]])
                    .collect()
            }
            D::ImageRgba16(img) => {
                let lut = srgb_u16_lut();
                img.as_raw()
                    .par_chunks_exact(4)
                    .map(|p| [lut[p[0] as usize], lut[p[1] as usize], lut[p[2] as usize]])
                    .collect()
            }
            other => {
                let rgb = other.into_rgb32f();
                let dec = color::srgb_decode_lut();
                rgb.as_raw()
                    .par_chunks_exact(3)
                    .map(|p| [dec.get(p[0]), dec.get(p[1]), dec.get(p[2])])
                    .collect()
            }
        },
        Some(trc) => match dynimg {
            D::ImageRgb8(img) => {
                let lut = trc_table_u8(trc);
                img.as_raw()
                    .par_chunks_exact(3)
                    .map(|p| {
                        [
                            lut[0][p[0] as usize],
                            lut[1][p[1] as usize],
                            lut[2][p[2] as usize],
                        ]
                    })
                    .collect()
            }
            D::ImageRgba8(img) => {
                let lut = trc_table_u8(trc);
                img.as_raw()
                    .par_chunks_exact(4)
                    .map(|p| {
                        [
                            lut[0][p[0] as usize],
                            lut[1][p[1] as usize],
                            lut[2][p[2] as usize],
                        ]
                    })
                    .collect()
            }
            D::ImageRgb16(img) => {
                let lut = trc_table_u16(trc);
                img.as_raw()
                    .par_chunks_exact(3)
                    .map(|p| {
                        [
                            lut[0][p[0] as usize],
                            lut[1][p[1] as usize],
                            lut[2][p[2] as usize],
                        ]
                    })
                    .collect()
            }
            D::ImageRgba16(img) => {
                let lut = trc_table_u16(trc);
                img.as_raw()
                    .par_chunks_exact(4)
                    .map(|p| {
                        [
                            lut[0][p[0] as usize],
                            lut[1][p[1] as usize],
                            lut[2][p[2] as usize],
                        ]
                    })
                    .collect()
            }
            other => {
                let rgb = other.into_rgb32f();
                let tables = trc_tables(trc);
                rgb.as_raw()
                    .par_chunks_exact(3)
                    .map(|p| {
                        [
                            trc_eval(&tables[0], p[0]),
                            trc_eval(&tables[1], p[1]),
                            trc_eval(&tables[2], p[2]),
                        ]
                    })
                    .collect()
            }
        },
    }
}

/// Resolution of the per-channel tone tables the profile curves are sampled
/// into (the same 4096-entry table the old per-pixel decoder interpolated).
const TRC_STEPS: usize = 4096;

fn trc_tables(trc: &[icc::Curve; 3]) -> [Vec<f32>; 3] {
    std::array::from_fn(|c| {
        (0..=TRC_STEPS)
            .map(|i| trc[c].eval(i as f64 / TRC_STEPS as f64) as f32)
            .collect()
    })
}

fn trc_eval(table: &[f32], v: f32) -> f32 {
    let x = v.clamp(0.0, 1.0) * TRC_STEPS as f32;
    let i = (x as usize).min(TRC_STEPS - 1);
    table[i] + (table[i + 1] - table[i]) * (x - i as f32)
}

/// 8-bit sRGB → linear, evaluated once.
fn srgb_u8_lut() -> &'static [f32; 256] {
    static L: OnceLock<[f32; 256]> = OnceLock::new();
    L.get_or_init(|| {
        let dec = color::srgb_decode_lut();
        std::array::from_fn(|i| dec.get(i as f32 / 255.0))
    })
}

/// 16-bit sRGB → linear, evaluated once (heap-allocated so debug builds don't
/// blow the stack constructing a 256 KB array by value).
fn srgb_u16_lut() -> &'static [f32; 65536] {
    static L: OnceLock<Box<[f32; 65536]>> = OnceLock::new();
    L.get_or_init(|| {
        let dec = color::srgb_decode_lut();
        let v: Vec<f32> = (0..65536).map(|i| dec.get(i as f32 / 65535.0)).collect();
        v.into_boxed_slice()
            .try_into()
            .expect("65536 entries for u16 LUT")
    })
}

fn trc_table_u8(trc: &[icc::Curve; 3]) -> [[f32; 256]; 3] {
    let tables = trc_tables(trc);
    std::array::from_fn(|c| std::array::from_fn(|i| trc_eval(&tables[c], i as f32 / 255.0)))
}

fn trc_table_u16(trc: &[icc::Curve; 3]) -> [Vec<f32>; 3] {
    let tables = trc_tables(trc);
    std::array::from_fn(|c| {
        let t = &tables[c];
        (0..65536)
            .map(|i| trc_eval(t, i as f32 / 65535.0))
            .collect()
    })
}

/// One lookup table per channel for the strip decoder.
enum PxLut {
    Srgb8(&'static [f32; 256]),
    Srgb16(&'static [f32; 65536]),
    Icc8(Box<[[f32; 256]; 3]>),
    Icc16([Vec<f32>; 3]),
}

#[inline]
fn u16_at(raw: &[u8], i: usize, le: bool) -> u16 {
    let b = [raw[i], raw[i + 1]];
    if le {
        u16::from_le_bytes(b)
    } else {
        u16::from_be_bytes(b)
    }
}

/// Convert four pixels per iteration so the twelve table loads are independent
/// and the backend can overlap their latency.
fn convert8(raw: &[u8], out: &mut [[f32; 3]], f: impl Fn(usize, u8) -> f32) {
    let mut i = 0;
    for (o, r) in out.chunks_exact_mut(4).zip(raw.chunks_exact(12)) {
        let r: &[u8; 12] = r.try_into().unwrap();
        o[0] = [f(0, r[0]), f(1, r[1]), f(2, r[2])];
        o[1] = [f(0, r[3]), f(1, r[4]), f(2, r[5])];
        o[2] = [f(0, r[6]), f(1, r[7]), f(2, r[8])];
        o[3] = [f(0, r[9]), f(1, r[10]), f(2, r[11])];
        i += 4;
    }
    for (k, p) in out[i..].iter_mut().enumerate() {
        let b = (i + k) * 3;
        *p = [f(0, raw[b]), f(1, raw[b + 1]), f(2, raw[b + 2])];
    }
}

/// The same four-pixel unrolling for 16-bit samples. `SWAP` is false when the
/// file is in the host byte order, so the sample load needs no byte swap.
fn convert16<const SWAP: bool>(raw: &[u8], out: &mut [[f32; 3]], f: impl Fn(usize, u16) -> f32) {
    let mut i = 0;
    for (o, r) in out.chunks_exact_mut(4).zip(raw.chunks_exact(24)) {
        let r: &[u8; 24] = r.try_into().unwrap();
        let s = |k: usize| {
            if SWAP {
                u16::from_ne_bytes([r[k + 1], r[k]])
            } else {
                u16::from_ne_bytes([r[k], r[k + 1]])
            }
        };
        o[0] = [f(0, s(0)), f(1, s(2)), f(2, s(4))];
        o[1] = [f(0, s(6)), f(1, s(8)), f(2, s(10))];
        o[2] = [f(0, s(12)), f(1, s(14)), f(2, s(16))];
        o[3] = [f(0, s(18)), f(1, s(20)), f(2, s(22))];
        i += 4;
    }
    for (k, p) in out[i..].iter_mut().enumerate() {
        let b = (i + k) * 6;
        let s = |k: usize| {
            if SWAP {
                u16::from_ne_bytes([raw[b + k + 1], raw[b + k]])
            } else {
                u16::from_ne_bytes([raw[b + k], raw[b + k + 1]])
            }
        };
        *p = [f(0, s(0)), f(1, s(2)), f(2, s(4))];
    }
}

fn convert_strip(raw: &[u8], out: &mut [[f32; 3]], sample_bytes: usize, le: bool, lut: &PxLut) {
    if sample_bytes == 1 {
        match lut {
            PxLut::Srgb8(l) => convert8(raw, out, |_, v| l[v as usize]),
            PxLut::Icc8(l) => convert8(raw, out, |c, v| l[c][v as usize]),
            _ => unreachable!("8-bit strip with a 16-bit table"),
        }
    } else if le == cfg!(target_endian = "little") {
        match lut {
            PxLut::Srgb16(l) => convert16::<false>(raw, out, |_, v| l[v as usize]),
            PxLut::Icc16(l) => convert16::<false>(raw, out, |c, v| l[c][v as usize]),
            _ => unreachable!("16-bit strip with an 8-bit table"),
        }
    } else {
        match lut {
            PxLut::Srgb16(l) => convert16::<true>(raw, out, |_, v| l[v as usize]),
            PxLut::Icc16(l) => convert16::<true>(raw, out, |c, v| l[c][v as usize]),
            _ => unreachable!("16-bit strip with an 8-bit table"),
        }
    }
}

/// Undo TIFF horizontal differencing (Predictor 2) row by row, in place.
#[allow(clippy::needless_range_loop)]
fn undo_predictor(buf: &mut [u8], w: usize, rows: usize, sample_bytes: usize, le: bool) {
    let stride = w * 3;
    if sample_bytes == 1 {
        for row in buf[..rows * stride].chunks_exact_mut(stride) {
            for i in 3..stride {
                let v = row[i].wrapping_add(row[i - 3]);
                row[i] = v;
            }
        }
    } else {
        for row in buf[..rows * stride * 2].chunks_exact_mut(stride * 2) {
            for i in 3..stride {
                let (p, q) = (i * 2, (i - 3) * 2);
                let v = u16_at(row, p, le).wrapping_add(u16_at(row, q, le));
                let e = if le { v.to_le_bytes() } else { v.to_be_bytes() };
                row[p] = e[0];
                row[p + 1] = e[1];
            }
        }
    }
}

/// Decode the common scanner TIFF directly: chunky 8/16-bit RGB strips,
/// uncompressed or Deflate, optional horizontal predictor. Returns `None` for
/// anything it does not fully understand, so the caller can use `image`.
fn try_load_tiff_fast(bytes: &[u8]) -> Option<Result<SourceImage>> {
    use rayon::prelude::*;
    use std::io::Read;
    use tiff::tags::Tag;
    let le = match bytes.get(..4) {
        Some(b"II*\0") => true,
        Some(b"MM\0*") => false,
        _ => return None,
    };
    let mut dec = tiff::decoder::Decoder::new(std::io::Cursor::new(bytes)).ok()?;
    let (uw, uh) = dec.dimensions().ok()?;
    let (w, h) = (uw as usize, uh as usize);
    if w == 0 || h == 0 {
        return None;
    }
    if dec
        .find_tag_unsigned::<u32>(Tag::PhotometricInterpretation)
        .ok()?
        != Some(2)
    {
        return None;
    }
    if dec.find_tag_unsigned::<u32>(Tag::SamplesPerPixel).ok()? != Some(3) {
        return None;
    }
    match dec
        .find_tag_unsigned::<u32>(Tag::PlanarConfiguration)
        .ok()?
    {
        None | Some(1) => {}
        _ => return None,
    }
    let bps = dec
        .find_tag_unsigned_vec::<u32>(Tag::BitsPerSample)
        .ok()??;
    let sample_bytes = match bps.as_slice() {
        [8, 8, 8] => 1usize,
        [16, 16, 16] => 2,
        _ => return None,
    };
    if let Some(formats) = dec.find_tag_unsigned_vec::<u32>(Tag::SampleFormat).ok()?
        && formats.iter().any(|f| *f != 1)
    {
        return None;
    }
    let compression = dec
        .find_tag_unsigned::<u32>(Tag::Compression)
        .ok()?
        .unwrap_or(1);
    if !matches!(compression, 1 | 8 | 32946) {
        return None;
    }
    let predictor = dec
        .find_tag_unsigned::<u32>(Tag::Predictor)
        .ok()?
        .unwrap_or(1);
    if !matches!(predictor, 1 | 2) {
        return None;
    }
    if dec.find_tag(Tag::TileWidth).ok()?.is_some() {
        return None;
    }
    let offsets = dec.find_tag_unsigned_vec::<u64>(Tag::StripOffsets).ok()??;
    let counts = dec
        .find_tag_unsigned_vec::<u64>(Tag::StripByteCounts)
        .ok()??;
    if offsets.is_empty() || offsets.len() != counts.len() {
        return None;
    }
    let rows_per_strip = dec
        .find_tag_unsigned::<usize>(Tag::RowsPerStrip)
        .ok()?
        .unwrap_or(h)
        .clamp(1, h);
    if offsets.len() != h.div_ceil(rows_per_strip) {
        return None;
    }
    for (&off, &cnt) in offsets.iter().zip(&counts) {
        if off
            .checked_add(cnt)
            .is_none_or(|end| end > bytes.len() as u64)
        {
            return None;
        }
    }
    let profile = dec
        .get_tag_u8_vec(Tag::IccProfile)
        .ok()
        .and_then(|b| icc::parse(&b));
    let srgb = color::rgb_to_rgb(&color::SRGB, &color::MELISSA);
    let to_mel = match &profile {
        Some(p) if !p.is_srgb_primaries() => p.to_melissa(),
        _ => srgb,
    };
    let trc = profile.filter(|p| !p.is_srgb_trc()).map(|p| p.trc);
    let lut = match (&trc, sample_bytes) {
        (None, 1) => PxLut::Srgb8(srgb_u8_lut()),
        (None, _) => PxLut::Srgb16(srgb_u16_lut()),
        (Some(t), 1) => PxLut::Icc8(Box::new(trc_table_u8(t))),
        (Some(t), _) => PxLut::Icc16(trc_table_u16(t)),
    };
    let row_bytes = w * 3 * sample_bytes;
    let mut data = vec![[0.0f32; 3]; w * h];
    let res = data
        .par_chunks_mut(rows_per_strip * w)
        .enumerate()
        .try_for_each_init(Vec::<u8>::new, |buf, (si, out)| -> Result<(), ()> {
            let off = offsets[si] as usize;
            let cnt = counts[si] as usize;
            let rows = out.len() / w;
            let expected = rows * row_bytes;
            if compression == 1 && cnt < expected {
                return Err(());
            }
            if compression == 1 && predictor == 1 {
                let raw = bytes.get(off..off + expected).ok_or(())?;
                convert_strip(raw, out, sample_bytes, le, &lut);
                return Ok(());
            }
            if compression == 1 {
                buf.clear();
                buf.extend_from_slice(bytes.get(off..off + expected).ok_or(())?);
            } else {
                buf.clear();
                buf.resize(expected, 0);
                let mut z = flate2::read::ZlibDecoder::new(bytes.get(off..off + cnt).ok_or(())?);
                z.read_exact(buf.as_mut_slice()).map_err(|_| ())?;
            }
            if predictor == 2 {
                undo_predictor(buf.as_mut_slice(), w, rows, sample_bytes, le);
            }
            convert_strip(buf.as_slice(), out, sample_bytes, le, &lut);
            Ok(())
        });
    if res.is_err() {
        return None;
    }
    Some(Ok(SourceImage {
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
    }))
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
