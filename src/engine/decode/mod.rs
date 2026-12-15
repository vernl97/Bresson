//! Image ingestion: camera RAW (via `rawler`) and TIFF / JPEG / PNG scans.
//!
//! RAW files are kept in linear *camera* space together with a matrix to
//! linear MelissaRGB, so that the film-base white balance can be applied in
//! camera space exactly like Lightroom's WB eyedropper on the film border.

use std::path::Path;

use anyhow::{Context, Result};
use serde::{Deserialize, Serialize};

use self::bitmap::bitmap_to_linear;
use self::tiff::{tiff_software, try_load_tiff_fast};
use super::color;
use super::icc;

mod bitmap;
mod develop;
mod geometry;
mod proxy;
mod proxy_deflate;
mod tiff;

#[cfg(test)]
mod tests;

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
    let mut img = if is_raw(path) {
        develop::load_raw(path, max_long_edge)?
    } else {
        // Map instead of copying the (often tens of MB) file into a Vec.
        let bytes = FileBytes::open(path)?;
        load_bitmap(path, bytes.as_slice(), max_long_edge)?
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

/// A read-only file mapping for the bitmap decoders, falling back to an owned
/// read for empty files or when `mmap` is unavailable.
enum FileBytes {
    #[cfg(unix)]
    Mapped {
        ptr: *mut libc::c_void,
        len: usize,
    },
    Owned(Vec<u8>),
}

impl FileBytes {
    fn open(path: &Path) -> Result<Self> {
        #[cfg(unix)]
        {
            use std::os::unix::io::AsRawFd;
            let err = |e: std::io::Error| {
                anyhow::Error::new(e).context(format!("read {}", path.display()))
            };
            let file = std::fs::File::open(path).map_err(err)?;
            let meta = file.metadata().map_err(err)?;
            if let Ok(len) = usize::try_from(meta.len())
                && len > 0
            {
                // SAFETY: mapping a read-only private view of an open regular
                // file; the mapping is unmapped in `Drop`.
                let ptr = unsafe {
                    libc::mmap(
                        std::ptr::null_mut(),
                        len,
                        libc::PROT_READ,
                        libc::MAP_PRIVATE,
                        file.as_raw_fd(),
                        0,
                    )
                };
                if ptr != libc::MAP_FAILED {
                    let _ = unsafe { libc::madvise(ptr.cast(), len, libc::MADV_SEQUENTIAL) };
                    return Ok(Self::Mapped { ptr, len });
                }
            }
        }
        let bytes = std::fs::read(path).with_context(|| format!("read {}", path.display()))?;
        Ok(Self::Owned(bytes))
    }

    fn as_slice(&self) -> &[u8] {
        match self {
            #[cfg(unix)]
            Self::Mapped { ptr, len } => {
                // SAFETY: the mapping is readable for `len` bytes and lives
                // for the borrow of `self`.
                unsafe { std::slice::from_raw_parts((*ptr).cast::<u8>(), *len) }
            }
            Self::Owned(bytes) => bytes,
        }
    }
}

impl Drop for FileBytes {
    fn drop(&mut self) {
        #[cfg(unix)]
        if let Self::Mapped { ptr, len } = *self {
            // SAFETY: the pointer and length come from this mapping.
            unsafe { libc::munmap(ptr, len) };
        }
    }
}

fn load_bitmap(path: &Path, bytes: &[u8], max_long_edge: Option<usize>) -> Result<SourceImage> {
    // Straight 8/16-bit RGB strips (the usual scanner TIFF) bypass `image`
    // entirely; anything unusual falls through to it.
    if let Some(res) = try_load_tiff_fast(bytes, max_long_edge) {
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
    let plan = max_long_edge.and_then(|m| proxy::Plan::new(w, h, m));
    let (out_w, out_h, data) = if let Some(plan) = plan {
        match proxy::bitmap_proxy(dynimg, trc.as_ref(), &plan) {
            Ok(data) => (plan.ow, plan.oh, data),
            Err(dynimg) => (w, h, bitmap_to_linear(dynimg, trc.as_ref())),
        }
    } else {
        (w, h, bitmap_to_linear(dynimg, trc.as_ref()))
    };
    Ok(SourceImage {
        width: out_w,
        height: out_h,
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
