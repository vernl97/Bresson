//! Contact sheet: rendered frames tiled onto one sRGB JPEG.

use std::fs::File;
use std::io::BufWriter;
use std::path::Path;

use anyhow::{Context, Result};
use image::ImageEncoder;
use rayon::prelude::*;

/// A rendered frame (sRGB, 0..1).
pub struct Tile {
    pub name: String,
    pub w: usize,
    pub h: usize,
    pub px: Vec<[f32; 3]>,
}

const CELL_W: usize = 360;
const CELL_H: usize = 240;
const LABEL_H: usize = 34;
const GAP: usize = 16;
const MARGIN: usize = 32;
const FONT: &[u8] = include_bytes!("../../assets/fonts/Inter-Regular.ttf");
const FONT_PX: f32 = 15.0;

/// A frame viewed landscape: either as stored, or rotated a quarter turn for
/// a portrait frame. The source buffer is borrowed, never copied.
struct Landscape<'a> {
    w: usize,
    h: usize,
    px: &'a [[f32; 3]],
    turned: bool,
}

impl<'a> Landscape<'a> {
    fn new(t: &'a Tile) -> Self {
        if t.h <= t.w {
            Self {
                w: t.w,
                h: t.h,
                px: &t.px,
                turned: false,
            }
        } else {
            Self {
                w: t.h,
                h: t.w,
                px: &t.px,
                turned: true,
            }
        }
    }

    /// Render this frame into a `tw`×`th` sRGB cell, box-averaging the source.
    fn cell(&self, tw: usize, th: usize) -> Vec<u8> {
        let (sw, sh) = (self.w, self.h);
        if self.turned {
            // Destination (x, y) is a quarter turn: x is the original row
            // and y counts backwards along the original row.
            let ow = sh;
            render_cell(sw, sh, tw, th, |sx, sy| self.px[sx * ow + (ow - 1 - sy)])
        } else {
            render_cell(sw, sh, tw, th, |sx, sy| self.px[sy * sw + sx])
        }
    }
}

fn render_cell(
    sw: usize,
    sh: usize,
    tw: usize,
    th: usize,
    get: impl Fn(usize, usize) -> [f32; 3],
) -> Vec<u8> {
    // Column bounds depend only on the output column, so work them out once.
    let xb: Vec<(usize, usize)> = (0..tw)
        .map(|x| {
            let sx0 = x * sw / tw;
            (sx0, ((x + 1) * sw / tw).clamp(sx0 + 1, sw))
        })
        .collect();
    let mut cell = vec![0u8; tw * th * 3];
    for y in 0..th {
        // Box-average the source area behind each output pixel.
        let sy0 = y * sh / th;
        let sy1 = ((y + 1) * sh / th).clamp(sy0 + 1, sh);
        let row = y * tw * 3;
        for x in 0..tw {
            let (sx0, sx1) = xb[x];
            let mut acc = [0.0f32; 3];
            for sy in sy0..sy1 {
                for sx in sx0..sx1 {
                    let p = get(sx, sy);
                    for c in 0..3 {
                        acc[c] += p[c];
                    }
                }
            }
            let cnt = ((sy1 - sy0) * (sx1 - sx0)) as f32;
            let o = row + x * 3;
            for c in 0..3 {
                cell[o + c] = ((acc[c] / cnt).clamp(0.0, 1.0) * 255.0 + 0.5) as u8;
            }
        }
    }
    cell
}

/// Draw `text` centred on `cx`, with its top at `y`; long names are cut with "…".
fn label(font: &ab_glyph::FontRef<'_>, buf: &mut [u8], w: usize, cx: usize, y: usize, text: &str) {
    use ab_glyph::{Font, ScaleFont};
    let f = font.as_scaled(FONT_PX);
    let adv = |s: &str| s.chars().map(|c| f.h_advance(f.glyph_id(c))).sum::<f32>();
    let mut text = text.to_owned();
    while adv(&text) > CELL_W as f32 && text.chars().count() > 1 {
        text.pop();
        text.pop();
        text.push('…');
    }
    let mut x = cx as f32 - adv(&text) / 2.0;
    let base = y as f32 + f.ascent();
    for c in text.chars() {
        let id = f.glyph_id(c);
        let g = id.with_scale_and_position(FONT_PX, ab_glyph::point(x, base));
        if let Some(o) = font.outline_glyph(g) {
            let b = o.px_bounds();
            o.draw(|gx, gy, cov| {
                let (px, py) = (b.min.x as i32 + gx as i32, b.min.y as i32 + gy as i32);
                if px >= 0 && py >= 0 && (px as usize) < w {
                    let i = (py as usize * w + px as usize) * 3;
                    if i + 2 < buf.len() {
                        let v = (200.0 * cov) as u8;
                        for k in 0..3 {
                            buf[i + k] = buf[i + k].max(v);
                        }
                    }
                }
            });
        }
        x += f.h_advance(id);
    }
}

struct RenderedCell {
    k: usize,
    x0: usize,
    y0: usize,
    tw: usize,
    th: usize,
    px: Vec<u8>,
}

/// Tile the frames in order, each fitted into a square cell on a dark ground.
pub fn write_sheet(path: &Path, tiles: &[Tile]) -> Result<()> {
    anyhow::ensure!(!tiles.is_empty(), "no frames to place on the sheet");
    let n = tiles.len();
    // About a 3:2 sheet.
    let cols = (((n as f32) * 1.5).sqrt().ceil() as usize).clamp(1, n);
    let rows = n.div_ceil(cols);
    let row_h = CELL_H + LABEL_H;
    let w = MARGIN * 2 + cols * CELL_W + (cols - 1) * GAP;
    let h = MARGIN * 2 + rows * row_h + (rows - 1) * GAP;
    let font = ab_glyph::FontRef::try_from_slice(FONT).ok();
    // Render every cell in parallel into its own buffer, then compose the
    // sheet serially. Each cell's box-average stays in deterministic order.
    let cells: Vec<Option<RenderedCell>> = tiles
        .par_iter()
        .enumerate()
        .map(|(k, t)| {
            if t.w == 0 || t.h == 0 || t.px.len() < t.w * t.h {
                return None;
            }
            let view = Landscape::new(t);
            let scale = (CELL_W as f32 / view.w as f32).min(CELL_H as f32 / view.h as f32);
            let (tw, th) = (
                ((view.w as f32 * scale).round() as usize).clamp(1, CELL_W),
                ((view.h as f32 * scale).round() as usize).clamp(1, CELL_H),
            );
            let cx0 = MARGIN + (k % cols) * (CELL_W + GAP);
            let cy0 = MARGIN + (k / cols) * (row_h + GAP);
            let x0 = cx0 + (CELL_W - tw) / 2;
            let y0 = cy0 + (CELL_H - th) / 2;
            let px = view.cell(tw, th);
            Some(RenderedCell {
                k,
                x0,
                y0,
                tw,
                th,
                px,
            })
        })
        .collect();
    let mut buf = vec![0u8; w * h * 3];
    for cell in cells.into_iter().flatten() {
        let RenderedCell {
            k,
            x0,
            y0,
            tw,
            th,
            px,
        } = cell;
        let cx0 = MARGIN + (k % cols) * (CELL_W + GAP);
        let cy0 = MARGIN + (k / cols) * (row_h + GAP);
        if let Some(font) = &font {
            label(
                font,
                &mut buf,
                w,
                cx0 + CELL_W / 2,
                cy0 + CELL_H + 8,
                &tiles[k].name,
            );
        }
        for y in 0..th {
            let src = &px[y * tw * 3..(y + 1) * tw * 3];
            let dst = ((y0 + y) * w + x0) * 3;
            buf[dst..dst + tw * 3].copy_from_slice(src);
        }
    }
    let f =
        BufWriter::new(File::create(path).with_context(|| format!("create {}", path.display()))?);
    image::codecs::jpeg::JpegEncoder::new_with_quality(f, 92).write_image(
        &buf,
        w as u32,
        h as u32,
        image::ExtendedColorType::Rgb8,
    )?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use std::sync::atomic::{AtomicUsize, Ordering};

    use super::*;

    /// A uniquely named temp file (PID + atomic counter) removed on drop,
    /// so parallel or repeated tests never share a path and a failure
    /// still leaves nothing behind.
    struct TempFile(std::path::PathBuf);

    impl TempFile {
        fn new(tag: &str, ext: &str) -> Self {
            static COUNTER: AtomicUsize = AtomicUsize::new(0);
            let n = COUNTER.fetch_add(1, Ordering::Relaxed);
            Self(std::env::temp_dir().join(format!("{tag}-{}-{n}.{ext}", std::process::id())))
        }

        fn path(&self) -> &Path {
            &self.0
        }
    }

    impl Drop for TempFile {
        fn drop(&mut self) {
            let _ = std::fs::remove_file(&self.0);
        }
    }

    #[test]
    fn writes_a_sheet() {
        let tile = |w, h| Tile {
            name: "a.tif".into(),
            w,
            h,
            px: vec![[0.5; 3]; w * h],
        };
        let p = TempFile::new("nlp_contact_test", "jpg");
        write_sheet(p.path(), &[tile(30, 20), tile(20, 30), tile(10, 10)]).unwrap();
        assert!(std::fs::metadata(p.path()).unwrap().len() > 0);
        let p_none = TempFile::new("nlp_contact_none", "jpg");
        assert!(write_sheet(p_none.path(), &[]).is_err());
    }
}
