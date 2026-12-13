//! Baseline 4:4:4 JPEG encoding in parallel strips.
//!
//! The `image` crate's encoder writes one scan stream single-threaded. Here
//! the picture is cut into horizontal strips of whole MCU rows; each strip is
//! encoded on its own and the scans are joined with restart markers, with a
//! DRI segment telling the decoder the interval. A restart marker resets the
//! DC predictors exactly as the start of a strip does, so the merged file
//! decodes to the same pixels as one single-stream encode. The only cost is a
//! couple of bytes per strip, so the output stays the same quality, tables,
//! subsampling and metadata as before.

use image::ImageEncoder;
use rayon::prelude::*;

use super::*;

/// A baseline 4:4:4 MCU is one 8 × 8 block of every component.
const MCU: usize = 8;
/// Strips per thread. Small units matter more than stream overhead: a 12 MP
/// frame becomes ~48 strips, so a slow E-core picking up the last one cannot
/// leave the P-cores idle at the tail, and each strip only pays for its own
/// restart marker (a couple of bytes).
const STRIPS_PER_THREAD: usize = 6;

/// One JPEG of `rows` pixel rows of RGB data, optionally with EXIF and ICC.
fn encode_strip(
    data: &[u8],
    w: usize,
    rows: usize,
    quality: u8,
    exif: Option<&[u8]>,
    icc: Option<&[u8]>,
) -> Result<Vec<u8>> {
    // A 4:4:4 scan of a photographic strip is under a byte per pixel; the
    // slack covers the header, the metadata and the odd worst case, so the
    // entropy coder does not grow the buffer strip after strip.
    let mut out = Vec::with_capacity(w * rows / 2 + 4096);
    let mut enc = image::codecs::jpeg::JpegEncoder::new_with_quality(&mut out, quality);
    // The encoder cannot reject these two, it only stores them.
    if let Some(exif) = exif {
        let _ = enc.set_exif_metadata(exif.to_vec());
    }
    if let Some(icc) = icc {
        let _ = enc.set_icc_profile(icc.to_vec());
    }
    enc.write_image(data, w as u32, rows as u32, image::ExtendedColorType::Rgb8)?;
    Ok(out)
}

/// The strip plan in MCU rows: how many MCU rows per strip and how many
/// strips. `None` when the picture is too small or too wide to split.
fn strip_plan(w: usize, h: usize) -> Option<(usize, usize)> {
    let mcu_cols = w.div_ceil(MCU);
    // The restart interval counts MCUs, so a strip's count must fit in u16.
    if mcu_cols == 0 || mcu_cols > u16::MAX as usize {
        return None;
    }
    let mcu_rows = h.div_ceil(MCU);
    let max_per_strip = (u16::MAX as usize / mcu_cols).max(1);
    let wanted = (rayon::current_num_threads() * STRIPS_PER_THREAD).max(1);
    let per = mcu_rows
        .div_ceil(wanted.min(mcu_rows))
        .min(max_per_strip)
        .max(1);
    let strips = mcu_rows.div_ceil(per);
    (strips > 1).then_some((per, strips))
}

/// Where a strip's 8-bit RGB samples come from: the rendered frame, which is
/// quantized strip by strip so a 16 MP export never materialises its 46 MB
/// `u8` image (the tests feed the encoder an 8-bit buffer instead).
#[derive(Clone, Copy)]
enum Source<'a> {
    /// An 8-bit sample buffer (the tests' reference path).
    #[cfg(test)]
    Bytes(&'a [u8]),
    Pixels(&'a [[f32; 3]]),
}

impl Source<'_> {
    /// `buf` = the 8-bit RGB samples of rows `y0 .. y1`.
    fn fill(&self, buf: &mut Vec<u8>, w: usize, y0: usize, y1: usize) {
        match *self {
            #[cfg(test)]
            Source::Bytes(data) => {
                buf.clear();
                buf.extend_from_slice(&data[y0 * w * 3..y1 * w * 3]);
            }
            Source::Pixels(px) => {
                // Sixteen samples at a time on NEON, straight into the strip's
                // own buffer: no 46 MB `u8` frame ever exists.
                let rows = &px[y0 * w..y1 * w];
                buf.resize(rows.len() * 3, 0);
                super::quantize_u8_slice(rows, buf);
            }
        }
    }
}

/// The strips of `h` rows (the plan splits a 12 MP frame into dozens) or, for
/// a small picture, the whole frame as one stream.
fn encode_source(
    w: usize,
    h: usize,
    src: Source<'_>,
    quality: u8,
    icc: &[u8],
    meta: &FilmMetadata,
) -> Result<Vec<u8>> {
    anyhow::ensure!(w > 0 && h > 0, "empty image");
    anyhow::ensure!(
        w <= u16::MAX as usize && h <= u16::MAX as usize,
        "image too large for baseline JPEG"
    );
    let exif = build_exif(meta);
    let exif = (!exif.is_empty()).then_some(exif);
    let icc = (!icc.is_empty()).then_some(icc);
    let Some((mcu_rows_per_strip, strips)) = strip_plan(w, h) else {
        let mut buf = Vec::with_capacity(w * h * 3);
        src.fill(&mut buf, w, 0, h);
        return encode_strip(&buf, w, h, quality, exif.as_deref(), icc);
    };
    let rows_per_strip = mcu_rows_per_strip * MCU;
    let restart = (mcu_rows_per_strip * w.div_ceil(MCU)) as u16;
    let parts: Vec<Vec<u8>> = (0..strips)
        .into_par_iter()
        .map_init(Vec::new, |buf, i| {
            let y0 = i * rows_per_strip;
            let y1 = (y0 + rows_per_strip).min(h);
            // Only the first strip carries the file's metadata segments.
            let (exif, icc) = if i == 0 {
                (exif.as_deref(), icc)
            } else {
                (None, None)
            };
            src.fill(buf, w, y0, y1);
            encode_strip(buf, w, y1 - y0, quality, exif, icc)
        })
        .collect::<Result<Vec<_>>>()?;
    join_strips(parts, h, restart)
}

/// Encode 8-bit RGB pixels as a baseline JPEG (the tests' reference path).
#[cfg(test)]
pub(super) fn encode_rgb(
    w: usize,
    h: usize,
    data: &[u8],
    quality: u8,
    icc: &[u8],
    meta: &FilmMetadata,
) -> Result<Vec<u8>> {
    anyhow::ensure!(
        data.len() == w.saturating_mul(h).saturating_mul(3),
        "JPEG buffer size mismatch"
    );
    encode_source(w, h, Source::Bytes(data), quality, icc, meta)
}

/// Encode the rendered frame as a baseline JPEG, quantizing `px` to 8 bits
/// inside each strip.
pub(super) fn encode_pixels(
    w: usize,
    h: usize,
    px: &[[f32; 3]],
    quality: u8,
    icc: &[u8],
    meta: &FilmMetadata,
) -> Result<Vec<u8>> {
    anyhow::ensure!(px.len() == w.saturating_mul(h), "JPEG buffer size mismatch");
    encode_source(w, h, Source::Pixels(px), quality, icc, meta)
}

/// Encode an 8-bit greyscale image (the HDR gain map) as one stream.
pub(crate) fn encode_gray(w: usize, h: usize, data: &[u8], quality: u8) -> Result<Vec<u8>> {
    anyhow::ensure!(w > 0 && h > 0, "empty image");
    anyhow::ensure!(data.len() == w * h, "JPEG buffer size mismatch");
    anyhow::ensure!(
        w <= u16::MAX as usize && h <= u16::MAX as usize,
        "image too large for baseline JPEG"
    );
    let mut out = Vec::new();
    image::codecs::jpeg::JpegEncoder::new_with_quality(&mut out, quality).write_image(
        data,
        w as u32,
        h as u32,
        image::ExtendedColorType::L8,
    )?;
    Ok(out)
}

/// Walk the leading markers of a JPEG to the segment with `wanted`.
fn find_segment(jpeg: &[u8], wanted: u8) -> Option<usize> {
    let mut i = 2;
    while i + 4 <= jpeg.len() {
        if jpeg[i] != 0xFF {
            return None;
        }
        let marker = jpeg[i + 1];
        if marker == wanted {
            return Some(i);
        }
        // Standalone markers carry no length.
        if marker == 0x01 || (0xD0..=0xD9).contains(&marker) {
            i += 2;
            continue;
        }
        let len = u16::from_be_bytes([jpeg[i + 2], jpeg[i + 3]]) as usize;
        i += 2 + len;
    }
    None
}

/// Offset just past the SOS segment: the start of the entropy-coded data.
fn scan_start(jpeg: &[u8]) -> Option<usize> {
    let at = find_segment(jpeg, 0xDA)?;
    let len = u16::from_be_bytes([jpeg[at + 2], jpeg[at + 3]]) as usize;
    let end = at + 2 + len;
    (end <= jpeg.len()).then_some(end)
}

/// Set the frame height in the SOF segment of a header (the first strip was
/// encoded with the strip's height).
fn set_sof_height(header: &mut [u8], h: u16) -> Result<()> {
    let i = find_segment(header, 0xC0)
        .ok_or_else(|| anyhow::anyhow!("JPEG header has no baseline SOF segment"))?;
    anyhow::ensure!(i + 7 <= header.len(), "truncated SOF segment");
    header[i + 5..i + 7].copy_from_slice(&h.to_be_bytes());
    Ok(())
}

/// Insert a DRI segment (restart interval in MCUs) before the SOS segment.
fn insert_dri(header: &mut Vec<u8>, interval: u16) -> Result<()> {
    let i = find_segment(header, 0xDA)
        .ok_or_else(|| anyhow::anyhow!("JPEG header has no SOS segment"))?;
    let [hi, lo] = interval.to_be_bytes();
    header.splice(i..i, [0xFF, 0xDD, 0x00, 0x04, hi, lo]);
    Ok(())
}

/// The header and scans of the strips as one JPEG: the first strip's header
/// (with the full height and a restart interval) and every scan, separated by
/// RST markers.
fn join_strips(parts: Vec<Vec<u8>>, h: usize, interval: u16) -> Result<Vec<u8>> {
    let first = &parts[0];
    let at = scan_start(first).ok_or_else(|| anyhow::anyhow!("JPEG header has no SOS segment"))?;
    anyhow::ensure!(first.len() >= at + 2, "truncated JPEG scan");
    let mut out = Vec::with_capacity(parts.iter().map(Vec::len).sum::<usize>() + 16);
    out.extend_from_slice(&first[..at]);
    set_sof_height(&mut out, h as u16)?;
    insert_dri(&mut out, interval)?;
    out.extend_from_slice(&first[at..first.len() - 2]);
    for (i, part) in parts.iter().enumerate().skip(1) {
        let at =
            scan_start(part).ok_or_else(|| anyhow::anyhow!("JPEG header has no SOS segment"))?;
        anyhow::ensure!(part.len() >= at + 2, "truncated JPEG scan");
        out.extend_from_slice(&[0xFF, 0xD0 + (i as u8 & 7)]);
        out.extend_from_slice(&part[at..part.len() - 2]);
    }
    out.extend_from_slice(&[0xFF, 0xD9]);
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;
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
                let wave = (fx * 6.0 * std::f32::consts::PI).sin()
                    * (fy * 4.0 * std::f32::consts::PI).cos();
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
}
