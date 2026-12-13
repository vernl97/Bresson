/// Horizontal strip of the vertical pass, in floats: 4 KiB, so the output
/// accumulator stays in L1d across every tap of the window.
const STRIP: usize = 1024;

/// Geometry of a fractional box: the taps that weigh 1 on each side, the tap
/// distance of the fractional pair, its weight and the box's total weight.
#[derive(Clone, Copy)]
pub(super) struct BoxBlur {
    pub(super) inner: usize,
    pub(super) outer: usize,
    pub(super) frac: f32,
    pub(super) norm: f32,
}

impl BoxBlur {
    pub(super) fn new(r: f32) -> Self {
        let inner = r.floor() as usize;
        let frac = r.fract();
        Self {
            inner,
            outer: inner + 1,
            frac,
            norm: (2 * inner + 1) as f32 + 2.0 * frac,
        }
    }
}

/// `i` clamped into `0..len`.
pub(super) fn at(i: isize, len: usize) -> usize {
    i.clamp(0, len as isize - 1) as usize
}

/// One pixel of the horizontal pass where the window reaches past an end of
/// the row, so its taps are clamped like the whole-frame pass's.
#[inline]
fn row_tap<const N: usize>(
    src: &[[f32; N]],
    x: usize,
    w: usize,
    acc: &mut [f32; N],
    out: &mut [[f32; N]],
    b: BoxBlur,
) {
    let xi = x as isize;
    let (ri, ro) = (b.inner as isize, b.outer as isize);
    let (lo, hi) = (src[at(xi - ro, w)], src[at(xi + ro, w)]);
    let o = &mut out[x];
    for c in 0..N {
        o[c] = (acc[c] + b.frac * (lo[c] + hi[c])) / b.norm;
    }
    // The tap added on the right is the same sample as `hi`.
    let sub = src[at(xi - ri, w)];
    for c in 0..N {
        acc[c] += hi[c] - sub[c];
    }
}

/// One row of the horizontal pass: the running sum of the whole taps, plus
/// the fractional pair, divided by the box's weight. The running sum's order
/// (`acc += add - sub`) is part of the output and must not change.
pub(super) fn row_pass<const N: usize>(src: &[[f32; N]], out: &mut [[f32; N]], b: BoxBlur) {
    let w = src.len();
    let ri = b.inner as isize;
    let mut acc = [0.0f32; N];
    for k in -ri..=ri {
        let v = src[at(k, w)];
        for c in 0..N {
            acc[c] += v[c];
        }
    }
    // The window only reaches past an end of the row on the border, so the
    // row is walked as three runs and only the borders pay for a clamp.
    let left_end = b.outer.min(w);
    let right_start = w.saturating_sub(b.outer).max(left_end);
    for x in 0..left_end {
        row_tap(src, x, w, &mut acc, out, b);
    }
    if left_end < right_start {
        let lo_s = &src[left_end - b.outer..right_start - b.outer];
        let hi_s = &src[left_end + b.outer..right_start + b.outer];
        let sub_s = &src[left_end - b.inner..right_start - b.inner];
        let out_s = &mut out[left_end..right_start];
        let (frac, norm) = (b.frac, b.norm);
        for (((o, lo), hi), sub) in out_s.iter_mut().zip(lo_s).zip(hi_s).zip(sub_s) {
            for c in 0..N {
                o[c] = (acc[c] + frac * (lo[c] + hi[c])) / norm;
            }
            for c in 0..N {
                acc[c] += hi[c] - sub[c];
            }
        }
    }
    for x in right_start..w {
        row_tap(src, x, w, &mut acc, out, b);
    }
}

/// One horizontally blurred row of `rows` as a flat run of channels.
fn flat_row<const N: usize>(rows: &[[f32; N]], local: usize, w: usize) -> &[f32] {
    bytemuck::cast_slice(&rows[local * w..(local + 1) * w])
}

/// One horizontal strip of a row of `rows`, as a flat run of channels.
#[inline]
fn flat_strip<const N: usize>(
    rows: &[[f32; N]],
    local: usize,
    w: usize,
    x0: usize,
    x1: usize,
) -> &[f32] {
    &flat_row(rows, local, w)[x0..x1]
}

/// One row of the vertical pass over `rows`, a band of horizontally blurred
/// rows whose first one is image row `base`. Rows of the image are clamped at
/// the edges and summed in the same order as a full-frame pass.
///
/// The row is walked flat (channels of one row are summed at once) in strips
/// small enough that the accumulator stays in L1d, and four interior taps at
/// a time so its load/store traffic is shared four ways. Both the strip and
/// the four-way unroll keep the per-element accumulation order of four
/// sequential `+=` steps, so the bits are unchanged.
pub(super) fn col_pass<const N: usize>(
    rows: &[[f32; N]],
    w: usize,
    base: isize,
    y: usize,
    h: usize,
    b: BoxBlur,
    out: &mut [[f32; N]],
) {
    let out_f: &mut [f32] = bytemuck::cast_slice_mut(out);
    let local = |k: isize| (at(y as isize + k, h) as isize - base) as usize;
    let (ri, ro) = (b.inner as isize, b.outer as isize);
    let (frac, norm) = (b.frac, b.norm);
    let n = out_f.len();
    let mut x0 = 0;
    while x0 < n {
        let x1 = (x0 + STRIP).min(n);
        let dst = &mut out_f[x0..x1];
        dst.fill(0.0);
        if frac != 0.0 {
            let top = flat_strip(rows, local(-ro), w, x0, x1);
            for (o, &v) in dst.iter_mut().zip(top) {
                *o += frac * v;
            }
        }
        let mut k = -ri;
        while k + 3 <= ri {
            let r0 = flat_strip(rows, local(k), w, x0, x1);
            let r1 = flat_strip(rows, local(k + 1), w, x0, x1);
            let r2 = flat_strip(rows, local(k + 2), w, x0, x1);
            let r3 = flat_strip(rows, local(k + 3), w, x0, x1);
            for ((((o, &v0), &v1), &v2), &v3) in dst.iter_mut().zip(r0).zip(r1).zip(r2).zip(r3) {
                *o = (((*o + v0) + v1) + v2) + v3;
            }
            k += 4;
        }
        while k < ri {
            let r0 = flat_strip(rows, local(k), w, x0, x1);
            let r1 = flat_strip(rows, local(k + 1), w, x0, x1);
            for ((o, &v0), &v1) in dst.iter_mut().zip(r0).zip(r1) {
                *o = (*o + v0) + v1;
            }
            k += 2;
        }
        if k <= ri {
            let r = flat_strip(rows, local(k), w, x0, x1);
            for (o, &v) in dst.iter_mut().zip(r) {
                *o += v;
            }
        }
        if frac != 0.0 {
            let bottom = flat_strip(rows, local(ro), w, x0, x1);
            for (o, &v) in dst.iter_mut().zip(bottom) {
                *o += frac * v;
            }
        }
        for o in dst.iter_mut() {
            *o /= norm;
        }
        x0 = x1;
    }
}
