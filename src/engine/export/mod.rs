//! Positive copies (NLPExportServiceProviderV3.lua / ExifV3.lua) and the
//! TIF Scan Prep utility (GammaUtilityV3.lua).

use std::path::{Path, PathBuf};

use anyhow::{Context, Result};
use rayon::prelude::*;

use super::color;
use super::decode;
use super::gainmap;
use super::pipeline::{self, Analysis, Renderer};
use super::settings::{ExportFormat, ExportSettings, FilmMetadata, ImageType, Placement, Settings};
use super::sidecar::RollData;

mod exif;
#[cfg(test)]
mod tests;
mod write;

use exif::build_exif;
use write::encode_jpeg;
pub use write::write_tiff;

pub const SOFTWARE: &str = concat!("NLP Studio ", env!("CARGO_PKG_VERSION"));

/// One frame of an export batch, for the name template.
pub struct NameCtx<'a> {
    /// 1-based position in the batch.
    pub n: usize,
    pub meta: &'a FilmMetadata,
}

/// Output file name from `ex.name_template`. Tokens: `{name}` (source file
/// stem), `{suffix}`, `{n}` or `{n:03}` (position in the batch), `{stock}`,
/// `{iso}` and `{date}` (the scan's file date, YYYY-MM-DD). Unknown tokens
/// stay as typed.
pub fn file_name(src: &Path, ex: &ExportSettings, ctx: &NameCtx) -> String {
    let stem = src.file_stem().and_then(|s| s.to_str()).unwrap_or("image");
    let mut out = String::new();
    let mut rest = ex.name_template.as_str();
    while let Some(open) = rest.find('{') {
        out.push_str(&rest[..open]);
        let Some(len) = rest[open..].find('}') else {
            break;
        };
        let token = &rest[open + 1..open + len];
        match token {
            "name" => out.push_str(stem),
            "suffix" => out.push_str(&ex.suffix),
            "stock" => out.push_str(ctx.meta.film_stock.trim()),
            "iso" => out.push_str(ctx.meta.film_iso.trim()),
            "date" => out.push_str(&file_date(src).unwrap_or_default()),
            "n" => out.push_str(&ctx.n.to_string()),
            t => match t.strip_prefix("n:").and_then(|w| w.parse::<usize>().ok()) {
                Some(w) => out.push_str(&format!("{:0w$}", ctx.n)),
                None => out.push_str(&rest[open..=open + len]),
            },
        }
        rest = &rest[open + len + 1..];
    }
    out.push_str(rest);
    let out: String = out
        .chars()
        .map(|c| match c {
            '/' | '\\' | ':' | '*' | '?' | '"' | '<' | '>' | '|' => '-',
            c if c.is_control() => '-',
            c => c,
        })
        .collect();
    let out = out.trim_matches(|c: char| c.is_whitespace() || c == '_' || c == '-' || c == '.');
    let name = if out.is_empty() { stem } else { out };
    let ext = match ex.format {
        ExportFormat::Tiff => "tif",
        ExportFormat::Jpeg => "jpg",
    };
    format!("{name}.{ext}")
}

/// The source file's modification date (the scan date), YYYY-MM-DD.
fn file_date(src: &Path) -> Option<String> {
    let t = std::fs::metadata(src).ok()?.modified().ok()?;
    let days = t.duration_since(std::time::UNIX_EPOCH).ok()?.as_secs() as i64 / 86_400;
    // Civil date from days since 1970-01-01 (Howard Hinnant's algorithm).
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = yoe + era * 400 + i64::from(m <= 2);
    Some(format!("{y:04}-{m:02}-{d:02}"))
}

/// Output paths for an export batch. When the template gives two frames the
/// same name, the later ones get `-2`, `-3`, … so none overwrites another.
pub fn batch_paths(items: &[(&Path, &FilmMetadata)], ex: &ExportSettings) -> Vec<PathBuf> {
    let mut seen = std::collections::HashSet::new();
    items
        .iter()
        .enumerate()
        .map(|(i, (src, meta))| {
            let p = output_path(src, ex, &NameCtx { n: i + 1, meta });
            let (stem, ext) = (
                p.file_stem()
                    .and_then(|s| s.to_str())
                    .unwrap_or("image")
                    .to_string(),
                p.extension()
                    .and_then(|s| s.to_str())
                    .unwrap_or("")
                    .to_string(),
            );
            let mut q = p.clone();
            let mut k = 2;
            while !seen.insert(q.clone()) {
                q = p.with_file_name(format!("{stem}-{k}.{ext}"));
                k += 1;
            }
            q
        })
        .collect()
}

pub fn output_path(src: &Path, ex: &ExportSettings, ctx: &NameCtx) -> PathBuf {
    let dir = if let Some(ref out_dir) = ex.output_dir {
        if !out_dir.as_os_str().is_empty() {
            out_dir.clone()
        } else {
            default_dir(src, ex)
        }
    } else {
        default_dir(src, ex)
    };
    dir.join(file_name(src, ex, ctx))
}

fn default_dir(src: &Path, ex: &ExportSettings) -> PathBuf {
    let dir = src.parent().unwrap_or(Path::new("."));
    match ex.placement {
        Placement::Subfolder => dir.join(if ex.subfolder.trim().is_empty() {
            "Positives"
        } else {
            ex.subfolder.trim()
        }),
        Placement::SameFolder => dir.to_path_buf(),
    }
}

/// Render a frame at full resolution and write the positive copy to `out`
/// (`output_path` / `batch_paths`).
pub fn export_frame(
    src_path: &Path,
    s: &Settings,
    analysis: Option<&Analysis>,
    roll: Option<&RollData>,
    meta: &FilmMetadata,
    ex: &ExportSettings,
    out: &Path,
) -> Result<PathBuf> {
    let src = decode::load(src_path, None)?;
    let src_info = src.info.clone();
    let base = analysis
        .map(|a| a.base)
        .unwrap_or_else(|| pipeline::resolve_base(&src, s, None));
    let mut neg = pipeline::prepare_negative(&src, s, base);
    let mp = (src_info.full_width * src_info.full_height) as f32 / 1e6;
    // The full-size source is a few hundred MB and only its info is still
    // needed (for the TIFF tags): free it before the render allocates.
    drop(src);
    let full_long = neg.width.max(neg.height);
    if ex.long_edge > 0 && (ex.long_edge as usize) < full_long {
        neg = neg.downscaled(ex.long_edge as usize);
    }
    let scale = neg.width.max(neg.height) as f32 / full_long as f32;
    let levels = pipeline::levels_for(s, analysis, roll);
    let mut sharp = s.clone();
    if ex.sharpening != super::settings::Sharpening::LeaveAsSet {
        sharp.sharpening = ex.sharpening;
    }
    let r = Renderer::new(&sharp, levels.as_ref(), ex.space).with_megapixels(mp);
    let px = r.render(&neg, scale);
    let out = out.to_path_buf();
    if let Some(p) = out.parent() {
        std::fs::create_dir_all(p).with_context(|| format!("create {}", p.display()))?;
    }
    let icc = color::icc_for(ex.space);
    match ex.format {
        ExportFormat::Tiff => write_tiff(
            &out,
            neg.width,
            neg.height,
            &px,
            ex.sixteen_bit,
            ex.zip_compression,
            &icc,
            meta,
            &src_info,
        )?,
        ExportFormat::Jpeg => {
            // HDR takes a converted print that is not already a positive
            // (`Renderer::hdr`). The gain map comes straight from the
            // negative, so it is made alongside the JPEG rather than after it.
            let lut = r
                .curve_lut()
                .filter(|_| ex.hdr && s.image_type != ImageType::EditOnly);
            let (jpeg, map) = match lut {
                Some(lut) => {
                    let (jpeg, map) = rayon::join(
                        || encode_jpeg(neg.width, neg.height, &px, ex.jpeg_quality, &icc, meta),
                        || gainmap::encode_gain_map_from_negative(&neg, lut, true),
                    );
                    (jpeg?, map)
                }
                None => (
                    encode_jpeg(neg.width, neg.height, &px, ex.jpeg_quality, &icc, meta)?,
                    None,
                ),
            };
            let bytes = match map {
                Some((q, w, h, m)) => {
                    let g = write::jpeg::encode_gray(w, h, &q, 90)?;
                    gainmap::assemble(&jpeg, &g, m)
                }
                None => jpeg,
            };
            std::fs::write(&out, bytes).with_context(|| format!("write {}", out.display()))?;
        }
    }
    Ok(out)
}

fn description(meta: &FilmMetadata) -> String {
    let mut parts = Vec::new();
    if !meta.film_stock.is_empty() {
        parts.push(format!("Film: {}", meta.film_stock));
    }
    if !meta.shot_at_iso.is_empty() {
        parts.push(format!("Shot at ISO {}", meta.shot_at_iso));
    }
    if !meta.developer.is_empty() {
        parts.push(format!("Developer: {}", meta.developer));
    }
    if !meta.development_notes.is_empty() {
        parts.push(meta.development_notes.clone());
    }
    parts.join("; ")
}

// ---- EXIF ------------------------------------------------------------------------

// ---- TIF Scan Prep -------------------------------------------------------------------

/// Normalise a linear (gamma 1.0) flatbed scan: level each channel to its
/// maximum and re-encode with gamma 2.2. Writes `<stem>-prepped.tif` and returns it.
pub fn tif_scan_prep(path: &Path) -> Result<PathBuf> {
    let img = image::ImageReader::open(path)?
        .with_guessed_format()?
        .decode()
        .with_context(|| format!("decode {}", path.display()))?;
    let (w, h) = (img.width() as usize, img.height() as usize);
    let rgb = img.into_rgb32f().into_raw();
    // The brightest sample per channel (the film base) sets the white point.
    let max = rgb
        .par_chunks_exact(3)
        .fold(
            || [1e-6f32; 3],
            |mut m, p| {
                for (m, &v) in m.iter_mut().zip(p) {
                    *m = m.max(v);
                }
                m
            },
        )
        .reduce(
            || [1e-6f32; 3],
            |a, b| [a[0].max(b[0]), a[1].max(b[1]), a[2].max(b[2])],
        );
    let px: Vec<[f32; 3]> = rgb
        .par_chunks_exact(3)
        .map(|p| [0, 1, 2].map(|c| (p[c] / max[c]).clamp(0.0, 1.0).powf(1.0 / 2.2)))
        .collect();
    drop(rgb);
    let stem = path.file_stem().and_then(|s| s.to_str()).unwrap_or("scan");
    let out = path.with_file_name(format!("{stem}-prepped.tif"));
    let icc = color::make_icc(
        "Gamma 2.2 sRGB primaries (NLP Studio)",
        &color::SRGB,
        color::Trc::Gamma(2.2),
    );
    write_tiff(
        &out,
        w,
        h,
        &px,
        true,
        true,
        &icc,
        &FilmMetadata::default(),
        &decode::SourceInfo::default(),
    )?;
    Ok(out)
}
