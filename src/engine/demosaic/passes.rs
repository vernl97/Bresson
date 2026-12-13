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

/// Direction refined against the four diagonal neighbours (NW first).
#[inline(always)]
pub(super) fn refined(dir: &[f32], tw: usize, idx: usize) -> f32 {
    let nb = (tile_at(dir, idx - tw - 1)
        + tile_at(dir, idx - tw + 1)
        + tile_at(dir, idx + tw - 1)
        + tile_at(dir, idx + tw + 1))
        / 4.0;
    if (0.5 - tile_at(dir, idx)).abs() < (0.5 - nb).abs() {
        nb
    } else {
        tile_at(dir, idx)
    }
}

/// Green at a red / blue site from the two axes, weighted by `vh`.
#[inline(always)]
pub(super) fn green_at(mt: &[f32], lpf: &[f32], vh: &[f32], tw: usize, idx: usize) -> f32 {
    // `back` samples `-d` (and the second / third / fourth sample beyond it).
    let est = |d: usize, back: bool| {
        let (near, far, twice, thrice, four) = if back {
            (idx - d, idx + d, idx - 2 * d, idx - 3 * d, idx - 4 * d)
        } else {
            (idx + d, idx - d, idx + 2 * d, idx + 3 * d, idx + 4 * d)
        };
        let md = tile_at(mt, near);
        let grad = EPS
            + (md - tile_at(mt, far)).abs()
            + (tile_at(mt, idx) - tile_at(mt, twice)).abs()
            + (md - tile_at(mt, thrice)).abs()
            + (tile_at(mt, twice) - tile_at(mt, four)).abs();
        let centre = tile_at(lpf, idx);
        let val = md * 2.0 * centre / (EPS + centre + tile_at(lpf, twice));
        (val, grad)
    };
    let pair = |d: usize| {
        let (a, ga) = est(d, true);
        let (b, gb) = est(d, false);
        (gb * a + ga * b) / (ga + gb)
    };
    let k = refined(vh, tw, idx);
    (k * pair(1) + (1.0 - k) * pair(tw)).max(0.0)
}

/// The opposite colour at a red / blue site from the diagonals, weighted by
/// `pq`.
#[inline(always)]
pub(super) fn diag_at(mt: &[f32], green: &[f32], pq: &[f32], tw: usize, idx: usize) -> f32 {
    let est = |d: usize, back: bool| {
        let (j, far, k3, g2) = if back {
            (idx - d, idx + d, idx - 3 * d, idx - 2 * d)
        } else {
            (idx + d, idx - d, idx + 3 * d, idx + 2 * d)
        };
        let md = tile_at(mt, j);
        let grad = EPS
            + (md - tile_at(mt, far)).abs()
            + (md - tile_at(mt, k3)).abs()
            + (tile_at(green, idx) - tile_at(green, g2)).abs()
            + (tile_at(green, j) - tile_at(green, far)).abs();
        (md - tile_at(green, j), grad)
    };
    let pair = |d: usize| {
        let (a, ga) = est(d, true);
        let (b, gb) = est(d, false);
        (gb * a + ga * b) / (ga + gb)
    };
    let k = refined(pq, tw, idx);
    (tile_at(green, idx) + k * pair(tw - 1) + (1.0 - k) * pair(tw + 1)).max(0.0)
}

/// One colour at a green site from the cardinals, weighted by the already
/// refined `k` of `vh`.
#[inline(always)]
pub(super) fn cardinal_at(green: &[f32], done: &[f32], k: f32, tw: usize, idx: usize) -> f32 {
    let est = |d: usize, back: bool| {
        let (j, far, k3, g2) = if back {
            (idx - d, idx + d, idx - 3 * d, idx - 2 * d)
        } else {
            (idx + d, idx - d, idx + 3 * d, idx + 2 * d)
        };
        let grad = EPS
            + (tile_at(green, idx) - tile_at(green, g2)).abs()
            + (tile_at(done, j) - tile_at(done, far)).abs()
            + (tile_at(done, j) - tile_at(done, k3)).abs();
        (tile_at(done, j) - tile_at(green, j), grad)
    };
    let pair = |d: usize| {
        let (a, ga) = est(d, true);
        let (b, gb) = est(d, false);
        (gb * a + ga * b) / (ga + gb)
    };
    (tile_at(green, idx) + k * pair(1) + (1.0 - k) * pair(tw)).max(0.0)
}
