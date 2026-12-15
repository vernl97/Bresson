/// Horizontal strip of the vertical pass, in floats: 4 KiB, so the output
/// accumulator stays in L1d across every tap of the window.
const STRIP: usize = 1024;

#[cfg(target_arch = "aarch64")]
use super::simd::{row_pass2_neon, row_pass4_neon};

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
    #[cfg(target_arch = "aarch64")]
    {
        // SAFETY: `N` is checked at compile time; the slices hold `w * N`
        // contiguous floats, matching what the lane helpers read and write.
        if N == 4 {
            unsafe {
                row_pass4_neon(
                    src.as_ptr() as *const f32,
                    out.as_mut_ptr() as *mut f32,
                    w,
                    b,
                );
            }
            return;
        }
        if N == 2 {
            unsafe {
                row_pass2_neon(
                    src.as_ptr() as *const f32,
                    out.as_mut_ptr() as *mut f32,
                    w,
                    b,
                );
            }
            return;
        }
    }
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

/// One row of the vertical pass over `rows`, a band of horizontally blurred
/// rows whose first one is image row `base`. Rows of the image are clamped at
/// the edges and summed in the same order as a full-frame pass.
///
/// The row is walked flat (channels of one row are summed at once) in strips
/// small enough that the accumulator stays in L1d, and four interior taps at
/// a time so its load/store traffic is shared four ways. Both the strip and
/// the four-way unroll keep the per-element accumulation order of four
/// sequential `+=` steps, so the bits are unchanged. The tap rows are looked
/// up once per output row, not once per strip.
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
    let flat: &[f32] = bytemuck::cast_slice(rows);
    let stride = w * N;
    let local = |k: isize| (at(y as isize + k, h) as isize - base) as usize;
    let (ri, ro) = (b.inner as isize, b.outer as isize);
    let (frac, norm) = (b.frac, b.norm);
    let frac_on = frac != 0.0;
    let first_k = if frac_on { -ro } else { -ri };
    let span = if frac_on { 2 * ro } else { 2 * ri };
    let taps = (span + 1) as usize;
    // Stack offsets cover every practical radius; a heap fallback keeps
    // arbitrarily wide boxes correct.
    let mut stack = [0usize; 64];
    let heap: Vec<usize> = if taps > stack.len() {
        (0..taps)
            .map(|j| local(first_k + j as isize) * stride)
            .collect()
    } else {
        Vec::new()
    };
    let offsets: &[usize] = if taps <= stack.len() {
        for (j, slot) in stack[..taps].iter_mut().enumerate() {
            *slot = local(first_k + j as isize) * stride;
        }
        &stack[..taps]
    } else {
        &heap
    };
    let top = if frac_on { Some(offsets[0]) } else { None };
    let bottom = if frac_on {
        Some(offsets[taps - 1])
    } else {
        None
    };
    let first = usize::from(frac_on);
    let strip = |off: usize, x0: usize, x1: usize| &flat[off + x0..off + x1];
    let n = out_f.len();
    let mut x0 = 0;
    while x0 < n {
        let x1 = (x0 + STRIP).min(n);
        let dst = &mut out_f[x0..x1];
        dst.fill(0.0);
        if let Some(top) = top {
            let top = strip(top, x0, x1);
            for (o, &v) in dst.iter_mut().zip(top) {
                *o += frac * v;
            }
        }
        let mut k = -ri;
        let mut j = first;
        while k + 3 <= ri {
            let r0 = strip(offsets[j], x0, x1);
            let r1 = strip(offsets[j + 1], x0, x1);
            let r2 = strip(offsets[j + 2], x0, x1);
            let r3 = strip(offsets[j + 3], x0, x1);
            for ((((o, &v0), &v1), &v2), &v3) in dst.iter_mut().zip(r0).zip(r1).zip(r2).zip(r3) {
                *o = (((*o + v0) + v1) + v2) + v3;
            }
            k += 4;
            j += 4;
        }
        while k < ri {
            let r0 = strip(offsets[j], x0, x1);
            let r1 = strip(offsets[j + 1], x0, x1);
            for ((o, &v0), &v1) in dst.iter_mut().zip(r0).zip(r1) {
                *o = (*o + v0) + v1;
            }
            k += 2;
            j += 2;
        }
        if k <= ri {
            let r = strip(offsets[j], x0, x1);
            for (o, &v) in dst.iter_mut().zip(r) {
                *o += v;
            }
        }
        if let Some(bottom) = bottom {
            let bottom = strip(bottom, x0, x1);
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
