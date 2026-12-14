use super::{EPS, Rect};

/// Direction per pixel: 3×3-box-summed activity along step `d` with the other
/// axis' activity as the denominator.
#[allow(clippy::too_many_arguments)]
pub(super) fn fill_ratio(
    mt: &[f32],
    tw: usize,
    da: isize,
    db: isize,
    act_a: &mut [f32],
    act_b: &mut [f32],
    out: &mut [f32],
    act: Rect,
    dst: Rect,
) {
    tile_activity(mt, tw, da, act_a, act);
    tile_activity(mt, tw, db, act_b, act);
    tile_ratio(act_a, act_b, tw, out, dst);
}

/// One axis' activity over `r`: first and second differences along step `d`.
/// The row slices are contiguous and of exactly the read length, so the loop
/// carries no bounds checks and vectorizes.
fn tile_activity(mt: &[f32], tw: usize, d: isize, out: &mut [f32], r: Rect) {
    let d = d.unsigned_abs();
    let (d2, d3, d4) = (2 * d, 3 * d, 4 * d);
    let len = r.x1 - r.x0;
    for tr in r.y0..r.y1 {
        let base = tr * tw + r.x0;
        let start = base - 2 * d;
        let s = &mt[start..][..len + d4];
        let dst = &mut out[base..][..len];
        for i in 0..len {
            dst[i] = (s[i + d] - s[i + d3]).abs() + (2.0 * s[i + d2] - s[i] - s[i + d4]).abs();
        }
    }
}

/// Box-sum both activities and take their ratio over `r`.
fn tile_ratio(a: &[f32], b: &[f32], tw: usize, out: &mut [f32], r: Rect) {
    let len = r.x1 - r.x0;
    for tr in r.y0..r.y1 {
        let base = tr * tw + r.x0;
        let start = base - tw - 1;
        let (a0, a1, a2) = (
            &a[start..][..len + 2],
            &a[start + tw..][..len + 2],
            &a[start + 2 * tw..][..len + 2],
        );
        let (b0, b1, b2) = (
            &b[start..][..len + 2],
            &b[start + tw..][..len + 2],
            &b[start + 2 * tw..][..len + 2],
        );
        let dst = &mut out[base..][..len];
        // The nine terms are summed in the whole-frame order, left to right, so
        // the result matches it bit for bit.
        for i in 0..len {
            let sa = a0[i]
                + a0[i + 1]
                + a0[i + 2]
                + a1[i]
                + a1[i + 1]
                + a1[i + 2]
                + a2[i]
                + a2[i + 1]
                + a2[i + 2];
            let sb = b0[i]
                + b0[i + 1]
                + b0[i + 2]
                + b1[i]
                + b1[i + 1]
                + b1[i + 2]
                + b2[i]
                + b2[i + 1]
                + b2[i + 2];
            dst[i] = sa / (sa + sb + EPS);
        }
    }
}

/// Low-pass (luminance-like) image of the tile's mosaic samples over `r`.
pub(super) fn tile_lpf(mt: &[f32], tw: usize, out: &mut [f32], r: Rect) {
    let len = r.x1 - r.x0;
    for tr in r.y0..r.y1 {
        let base = tr * tw + r.x0;
        let start = base - tw - 1;
        let (m0, m1, m2) = (
            &mt[start..][..len + 2],
            &mt[start + tw..][..len + 2],
            &mt[start + 2 * tw..][..len + 2],
        );
        let dst = &mut out[base..][..len];
        for i in 0..len {
            dst[i] = 0.25 * m1[i + 1]
                + 0.125 * (m1[i] + m1[i + 2] + m0[i + 1] + m2[i + 1])
                + 0.0625 * (m0[i] + m0[i + 2] + m2[i] + m2[i + 2]);
        }
    }
}

/// The padded tile's sample at `i`.
///
/// Only called for sites at least `BORDER` pixels inside the padded tile:
/// every caller checks that the pixel is inside the frame's own border, and the
/// stages' furthest reach (four pixels) then stays within the tile.
#[inline(always)]
fn tile_at(t: &[f32], i: usize) -> f32 {
    debug_assert!(i < t.len(), "{i} outside {}", t.len());
    // SAFETY: the padded tile extends at least `HALO` = 9 pixels past the
    // output block, and `i` is frame-interior, so `i` is inside the tile.
    unsafe { *t.get_unchecked(i) }
}

/// Refined direction over `r` (valid one pixel inside the source plane's own
/// filled box): each pixel takes the diagonal-neighbour mean when that mean is
/// more decided than its own value. Written out in one contiguous pass so the
/// per-pixel branch and neighbour reads vectorize.
pub(super) fn tile_refined(dir: &[f32], tw: usize, out: &mut [f32], r: Rect) {
    if r.x0 >= r.x1 || r.y0 >= r.y1 {
        return;
    }
    let len = r.x1 - r.x0;
    for tr in r.y0..r.y1 {
        let base = tr * tw + r.x0;
        let (nw, ne, sw, se) = (
            &dir[base - tw - 1..][..len],
            &dir[base - tw + 1..][..len],
            &dir[base + tw - 1..][..len],
            &dir[base + tw + 1..][..len],
        );
        let c = &dir[base..][..len];
        let dst = &mut out[base..][..len];
        for i in 0..len {
            // Same left-to-right sum order as `refined`.
            let nb = (nw[i] + ne[i] + sw[i] + se[i]) / 4.0;
            let v = c[i];
            dst[i] = if (0.5 - v).abs() < (0.5 - nb).abs() {
                nb
            } else {
                v
            };
        }
    }
}

/// Green at a red / blue site from the two axes, weighted by the already
/// refined direction `k`.
#[inline(always)]
pub(super) fn green_at(mt: &[f32], lpf: &[f32], tw: usize, idx: usize, k: f32) -> f32 {
    let mc = tile_at(mt, idx);
    let lc = tile_at(lpf, idx);
    let pair = |d: usize| {
        let (m_lo, m_hi) = (tile_at(mt, idx - d), tile_at(mt, idx + d));
        let (m2_lo, m2_hi) = (tile_at(mt, idx - 2 * d), tile_at(mt, idx + 2 * d));
        // `back` samples `-d` (and the second / third / fourth sample beyond it).
        let val_a = m_lo * 2.0 * lc / (EPS + lc + tile_at(lpf, idx - 2 * d));
        let grad_a = EPS
            + (m_lo - m_hi).abs()
            + (mc - m2_lo).abs()
            + (m_lo - tile_at(mt, idx - 3 * d)).abs()
            + (m2_lo - tile_at(mt, idx - 4 * d)).abs();
        // Forward samples `+d` instead.
        let val_b = m_hi * 2.0 * lc / (EPS + lc + tile_at(lpf, idx + 2 * d));
        let grad_b = EPS
            + (m_hi - m_lo).abs()
            + (mc - m2_hi).abs()
            + (m_hi - tile_at(mt, idx + 3 * d)).abs()
            + (m2_hi - tile_at(mt, idx + 4 * d)).abs();
        (grad_b * val_a + grad_a * val_b) / (grad_a + grad_b)
    };
    (k * pair(1) + (1.0 - k) * pair(tw)).max(0.0)
}

/// The opposite colour at a red / blue site from the diagonals, weighted by
/// the already refined direction `k`.
#[inline(always)]
pub(super) fn diag_at(mt: &[f32], green: &[f32], tw: usize, idx: usize, k: f32) -> f32 {
    let gc = tile_at(green, idx);
    let pair = |d: usize| {
        let (m_lo, m_hi) = (tile_at(mt, idx - d), tile_at(mt, idx + d));
        let (g_lo, g_hi) = (tile_at(green, idx - d), tile_at(green, idx + d));
        let grad_a = EPS
            + (m_lo - m_hi).abs()
            + (m_lo - tile_at(mt, idx - 3 * d)).abs()
            + (gc - tile_at(green, idx - 2 * d)).abs()
            + (g_lo - g_hi).abs();
        let val_a = m_lo - g_lo;
        let grad_b = EPS
            + (m_hi - m_lo).abs()
            + (m_hi - tile_at(mt, idx + 3 * d)).abs()
            + (gc - tile_at(green, idx + 2 * d)).abs()
            + (g_hi - g_lo).abs();
        let val_b = m_hi - g_hi;
        (grad_b * val_a + grad_a * val_b) / (grad_a + grad_b)
    };
    (gc + k * pair(tw - 1) + (1.0 - k) * pair(tw + 1)).max(0.0)
}

/// Red and blue at a green site from the cardinals, weighted by the already
/// refined `k` of `vh`. Both colours share the green-site terms; per-colour
/// arithmetic is unchanged from two separate calls.
#[inline(always)]
pub(super) fn cardinal_rb_at(
    green: &[f32],
    red: &[f32],
    blue: &[f32],
    k: f32,
    tw: usize,
    idx: usize,
) -> (f32, f32) {
    let gi = tile_at(green, idx);
    let pair = |d: usize| {
        let g2_lo = tile_at(green, idx - 2 * d);
        let g2_hi = tile_at(green, idx + 2 * d);
        let g_lo = tile_at(green, idx - d);
        let g_hi = tile_at(green, idx + d);
        // Backward (`-d`).
        let gdiff_a = (gi - g2_lo).abs();
        let rj = tile_at(red, idx - d);
        let rga = EPS
            + gdiff_a
            + (rj - tile_at(red, idx + d)).abs()
            + (rj - tile_at(red, idx - 3 * d)).abs();
        let bj = tile_at(blue, idx - d);
        let bga = EPS
            + gdiff_a
            + (bj - tile_at(blue, idx + d)).abs()
            + (bj - tile_at(blue, idx - 3 * d)).abs();
        let (ra, ba) = (rj - g_lo, bj - g_lo);
        // Forward (`+d`).
        let gdiff_b = (gi - g2_hi).abs();
        let rj = tile_at(red, idx + d);
        let rgb = EPS
            + gdiff_b
            + (rj - tile_at(red, idx - d)).abs()
            + (rj - tile_at(red, idx + 3 * d)).abs();
        let bj = tile_at(blue, idx + d);
        let bgb = EPS
            + gdiff_b
            + (bj - tile_at(blue, idx - d)).abs()
            + (bj - tile_at(blue, idx + 3 * d)).abs();
        let (rb, bb) = (rj - g_hi, bj - g_hi);
        (
            (rgb * ra + rga * rb) / (rga + rgb),
            (bgb * ba + bga * bb) / (bga + bgb),
        )
    };
    let (r1, b1) = pair(1);
    let (rt, bt) = pair(tw);
    (
        (gi + k * r1 + (1.0 - k) * rt).max(0.0),
        (gi + k * b1 + (1.0 - k) * bt).max(0.0),
    )
}
