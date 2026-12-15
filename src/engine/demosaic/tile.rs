use std::cell::RefCell;
use std::ops::{Deref, DerefMut};

use super::border_pixel;
use super::passes::{cardinal_rb_at, diag_at, fill_ratio, green_at, tile_lpf, tile_refined};
use super::{BORDER, HALO, MAX_N, Rect};

/// Per-thread working set for one padded tile; reused across tiles and calls.
pub(super) struct TileScratch {
    m: Vec<f32>,
    act_a: Vec<f32>,
    act_b: Vec<f32>,
    vh: Vec<f32>,
    pq: Vec<f32>,
    lpf: Vec<f32>,
    green: Vec<f32>,
    red: Vec<f32>,
    blue: Vec<f32>,
}

thread_local! {
    static SCRATCH: RefCell<Option<TileScratch>> = const { RefCell::new(None) };
}

impl TileScratch {
    fn new() -> Self {
        Self {
            m: vec![0.0; MAX_N],
            act_a: vec![0.0; MAX_N],
            act_b: vec![0.0; MAX_N],
            vh: vec![0.0; MAX_N],
            pq: vec![0.0; MAX_N],
            lpf: vec![0.0; MAX_N],
            green: vec![0.0; MAX_N],
            red: vec![0.0; MAX_N],
            blue: vec![0.0; MAX_N],
        }
    }
}

/// Borrows the calling thread's scratch buffer and returns it on drop.
pub(super) struct ScratchGuard(Option<TileScratch>);

impl ScratchGuard {
    pub(super) fn take() -> Self {
        let sc = SCRATCH
            .with(|s| s.borrow_mut().take())
            .unwrap_or_else(TileScratch::new);
        Self(Some(sc))
    }
}

impl Deref for ScratchGuard {
    type Target = TileScratch;
    fn deref(&self) -> &TileScratch {
        self.0.as_ref().unwrap()
    }
}

impl DerefMut for ScratchGuard {
    fn deref_mut(&mut self) -> &mut TileScratch {
        self.0.as_mut().unwrap()
    }
}

impl Drop for ScratchGuard {
    fn drop(&mut self) {
        if let Some(sc) = self.0.take() {
            let _ = SCRATCH.try_with(|s| *s.borrow_mut() = Some(sc));
        }
    }
}

/// Local column span of `r` whose image columns lie in `[BORDER, w - BORDER)`.
fn interior_span(r: Rect, px0: usize, w: usize) -> (usize, usize) {
    let left = BORDER.saturating_sub(px0).max(r.x0);
    let right = (w - BORDER).saturating_sub(px0).min(r.x1);
    (left, right)
}

/// Run all five stages over one padded tile, writing its `x0..x1` × `y0..y1`
/// output block into `band_out` (which starts at row `y0`).
#[allow(clippy::too_many_arguments)]
pub(super) fn demosaic_tile(
    m: &[f32],
    w: usize,
    h: usize,
    pat: [[u8; 2]; 2],
    x0: usize,
    y0: usize,
    x1: usize,
    y1: usize,
    band_out: &mut [[f32; 3]],
    sc: &mut TileScratch,
) {
    let py0 = y0.saturating_sub(HALO);
    let py1 = (y1 + HALO).min(h);
    let px0 = x0.saturating_sub(HALO);
    let px1 = (x1 + HALO).min(w);
    let tw = px1 - px0;
    let th = py1 - py0;
    let tn = tw * th;
    debug_assert!(tn <= MAX_N);
    let twi = tw as isize;
    // Column parity of the tile's left edge; turns a local column parity into
    // the image-wide one used by `pat`.
    let px_par = px0 & 1;
    // The tile's output block; each stage fills a grown copy of it.
    let out = Rect {
        y0: y0 - py0,
        y1: y1 - py0,
        x0: x0 - px0,
        x1: x1 - px0,
    };

    for (tr, dst) in sc.m[..tn].chunks_mut(tw).enumerate() {
        let src = (py0 + tr) * w + px0;
        dst.copy_from_slice(&m[src..src + tw]);
    }

    // 1. Direction: vertical vs horizontal activity, 3×3 box-summed. Green
    //    reads `vh` one pixel diagonally outside its own 5-pixel box.
    let act_box = out.grown(7, 2, tw, th);
    let vh_box = out.grown(6, 3, tw, th);
    fill_ratio(
        &sc.m[..tn],
        tw,
        twi,
        1,
        &mut sc.act_a[..tn],
        &mut sc.act_b[..tn],
        &mut sc.vh[..tn],
        act_box,
        vh_box,
    );

    // 2. Low-pass (luminance-like) image of the mosaic.
    let lpf_box = out.grown(7, 1, tw, th);
    tile_lpf(&sc.m[..tn], tw, &mut sc.lpf[..tn], lpf_box);

    // 3. Green at red / blue sites, over the margin stage 4 reads. The
    //    refined `vh` is cached in `act_a` (dead until stage 4); stage 4 uses
    //    `lpf` and `act_b` as its activity planes so `act_a` survives to
    //    stage 5.
    let green_box = out.grown(5, 0, tw, th);
    let refined_vh_box = out.grown(5, 4, tw, th);
    tile_refined(&sc.vh[..tn], tw, &mut sc.act_a[..tn], refined_vh_box);
    for tr in green_box.y0..green_box.y1 {
        let gr = py0 + tr;
        let row = tr * tw;
        // Local column parity of the non-green sites on this row (each Bayer
        // row alternates between green and one colour).
        let ngp = usize::from(pat[gr & 1][px_par] == 1);
        let border_row = gr < BORDER || gr >= h - BORDER;
        // Green sites keep their own sample everywhere.
        let mut tc = first_with_parity(green_box.x0, ngp ^ 1);
        while tc < green_box.x1 {
            sc.green[row + tc] = sc.m[row + tc];
            tc += 2;
        }
        let (left, right) = interior_span(green_box, px0, w);
        if border_row || left >= right {
            let mut tc = first_with_parity(green_box.x0, ngp);
            while tc < green_box.x1 {
                let gc = px0 + tc;
                sc.green[row + tc] = border_pixel(m, w, h, pat, gr, gc)[1];
                tc += 2;
            }
            continue;
        }
        // Image border sites are averaged like the whole border; interior
        // ones use the directional ratio estimate.
        let mut tc = first_with_parity(green_box.x0, ngp);
        while tc < left {
            let gc = px0 + tc;
            sc.green[row + tc] = border_pixel(m, w, h, pat, gr, gc)[1];
            tc += 2;
        }
        let mut tc = first_with_parity(left, ngp);
        while tc + 2 < right {
            let (i1, i2) = (row + tc, row + tc + 2);
            let g1 = green_at(&sc.m[..tn], &sc.lpf[..tn], tw, i1, sc.act_a[i1]);
            let g2 = green_at(&sc.m[..tn], &sc.lpf[..tn], tw, i2, sc.act_a[i2]);
            sc.green[i1] = g1;
            sc.green[i2] = g2;
            tc += 4;
        }
        while tc < right {
            let idx = row + tc;
            sc.green[idx] = green_at(&sc.m[..tn], &sc.lpf[..tn], tw, idx, sc.act_a[idx]);
            tc += 2;
        }
        let mut tc = first_with_parity(right, ngp);
        while tc < green_box.x1 {
            let gc = px0 + tc;
            sc.green[row + tc] = border_pixel(m, w, h, pat, gr, gc)[1];
            tc += 2;
        }
    }

    // 4. Blue at red sites and red at blue sites, along the diagonals.
    let dact_box = out.grown(5, 2, tw, th);
    let pq_box = out.grown(4, 3, tw, th);
    fill_ratio(
        &sc.m[..tn],
        tw,
        twi + 1,
        twi - 1,
        &mut sc.lpf[..tn],
        &mut sc.act_b[..tn],
        &mut sc.pq[..tn],
        dact_box,
        pq_box,
    );
    let refined_pq_box = out.grown(3, 4, tw, th);
    tile_refined(&sc.pq[..tn], tw, &mut sc.lpf[..tn], refined_pq_box);
    // Only rows and columns that stage 5 will read need red / blue.
    let rb_box = out.grown(3, 0, tw, th);
    for tr in rb_box.y0..rb_box.y1 {
        let gr = py0 + tr;
        let row = tr * tw;
        let ngp = usize::from(pat[gr & 1][px_par] == 1);
        let non_green_blue = pat[gr & 1][px_par ^ ngp] == 2;
        let border_row = gr < BORDER || gr >= h - BORDER;
        let (left, right) = interior_span(rb_box, px0, w);
        if border_row || left >= right {
            let mut tc = first_with_parity(rb_box.x0, ngp);
            while tc < rb_box.x1 {
                let gc = px0 + tc;
                let idx = row + tc;
                let bp = border_pixel(m, w, h, pat, gr, gc);
                sc.red[idx] = bp[0];
                sc.blue[idx] = bp[2];
                tc += 2;
            }
            continue;
        }
        let mut tc = first_with_parity(rb_box.x0, ngp);
        while tc < left {
            let gc = px0 + tc;
            let idx = row + tc;
            let bp = border_pixel(m, w, h, pat, gr, gc);
            sc.red[idx] = bp[0];
            sc.blue[idx] = bp[2];
            tc += 2;
        }
        let mut tc = first_with_parity(left, ngp);
        while tc + 2 < right {
            let (i1, i2) = (row + tc, row + tc + 2);
            if non_green_blue {
                let (k1, k2) = (sc.lpf[i1], sc.lpf[i2]);
                let (r1, r2) = (
                    diag_at(&sc.m[..tn], &sc.green[..tn], tw, i1, k1),
                    diag_at(&sc.m[..tn], &sc.green[..tn], tw, i2, k2),
                );
                sc.blue[i1] = sc.m[i1];
                sc.blue[i2] = sc.m[i2];
                sc.red[i1] = r1;
                sc.red[i2] = r2;
            } else {
                let (k1, k2) = (sc.lpf[i1], sc.lpf[i2]);
                let (b1, b2) = (
                    diag_at(&sc.m[..tn], &sc.green[..tn], tw, i1, k1),
                    diag_at(&sc.m[..tn], &sc.green[..tn], tw, i2, k2),
                );
                sc.red[i1] = sc.m[i1];
                sc.red[i2] = sc.m[i2];
                sc.blue[i1] = b1;
                sc.blue[i2] = b2;
            }
            tc += 4;
        }
        while tc < right {
            let idx = row + tc;
            if non_green_blue {
                sc.blue[idx] = sc.m[idx];
                let k = sc.lpf[idx];
                sc.red[idx] = diag_at(&sc.m[..tn], &sc.green[..tn], tw, idx, k);
            } else {
                sc.red[idx] = sc.m[idx];
                let k = sc.lpf[idx];
                sc.blue[idx] = diag_at(&sc.m[..tn], &sc.green[..tn], tw, idx, k);
            }
            tc += 2;
        }
        let mut tc = first_with_parity(right, ngp);
        while tc < rb_box.x1 {
            let gc = px0 + tc;
            let idx = row + tc;
            let bp = border_pixel(m, w, h, pat, gr, gc);
            sc.red[idx] = bp[0];
            sc.blue[idx] = bp[2];
            tc += 2;
        }
    }

    // 5. Red and blue at green sites, along the cardinals (every cardinal
    //    neighbour of a green site now has all three colours).
    for gr in y0..y1 {
        let tr = gr - py0;
        let row = tr * tw;
        let orow = (gr - y0) * w;
        let out_row = &mut band_out[orow + x0..orow + x1];
        if gr < BORDER || gr >= h - BORDER {
            for (o, gc) in out_row.iter_mut().zip(x0..x1) {
                *o = border_pixel(m, w, h, pat, gr, gc);
            }
            continue;
        }
        // Image-wide column parity of this row's green sites.
        let gpar = usize::from(pat[gr & 1][0] != 1);
        let left = BORDER.max(x0);
        let right = (w - BORDER).min(x1);
        if left >= right {
            for (o, gc) in out_row.iter_mut().zip(x0..x1) {
                *o = border_pixel(m, w, h, pat, gr, gc);
            }
            continue;
        }
        // Non-green sites already have all three colours.
        let mut gc = first_with_parity(left, gpar ^ 1);
        while gc < right {
            let idx = row + gc - px0;
            out_row[gc - x0] = [sc.red[idx], sc.green[idx], sc.blue[idx]];
            gc += 2;
        }
        // Green sites interpolate the other two from the cardinals.
        let mut gc = first_with_parity(left, gpar);
        while gc + 2 < right {
            let (i1, i2) = (row + gc - px0, row + gc + 2 - px0);
            let (k1, k2) = (sc.act_a[i1], sc.act_a[i2]);
            let (r1, b1) =
                cardinal_rb_at(&sc.green[..tn], &sc.red[..tn], &sc.blue[..tn], k1, tw, i1);
            let (r2, b2) =
                cardinal_rb_at(&sc.green[..tn], &sc.red[..tn], &sc.blue[..tn], k2, tw, i2);
            out_row[gc - x0] = [r1, sc.green[i1], b1];
            out_row[gc + 2 - x0] = [r2, sc.green[i2], b2];
            gc += 4;
        }
        while gc < right {
            let idx = row + gc - px0;
            let k = sc.act_a[idx];
            let (r_val, b_val) =
                cardinal_rb_at(&sc.green[..tn], &sc.red[..tn], &sc.blue[..tn], k, tw, idx);
            out_row[gc - x0] = [r_val, sc.green[idx], b_val];
            gc += 2;
        }
        // Image border columns are averaged like the whole border.
        for gc in x0..left {
            out_row[gc - x0] = border_pixel(m, w, h, pat, gr, gc);
        }
        for gc in right..x1 {
            out_row[gc - x0] = border_pixel(m, w, h, pat, gr, gc);
        }
    }
}

/// Local column index at or after `from` with the given parity.
fn first_with_parity(from: usize, par: usize) -> usize {
    if from & 1 == par { from } else { from + 1 }
}
