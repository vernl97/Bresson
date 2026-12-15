use std::cell::RefCell;

use rayon::prelude::*;

use crate::engine::pipeline::Negative;

use super::box_blur::{BoxBlur, at, col_pass, row_pass};

/// Band-row buffers, reused per calling thread instead of reallocating a
/// multi-megabyte band for every frame. The six guide statistics channels are
/// split 4 + 2 so each half interleaves directly into four-pixel SIMD loads
/// and stores; the coefficients are four channels.
struct Bands {
    sa: Vec<[f32; 4]>,
    sb: Vec<[f32; 2]>,
    coef: Vec<[f32; 4]>,
}

impl Bands {
    const fn new() -> Self {
        Self {
            sa: Vec::new(),
            sb: Vec::new(),
            coef: Vec::new(),
        }
    }
}

/// Per-row working buffers for the band stages, reused per worker thread so
/// every parallel job does not allocate its own stats/coefficient rows.
struct Work {
    sa: Vec<[f32; 4]>,
    sb: Vec<[f32; 2]>,
    coef: Vec<[f32; 4]>,
}

impl Work {
    const fn new() -> Self {
        Self {
            sa: Vec::new(),
            sb: Vec::new(),
            coef: Vec::new(),
        }
    }
}

thread_local! {
    static BANDS: RefCell<Bands> = const { RefCell::new(Bands::new()) };
    static WORK: RefCell<Work> = const { RefCell::new(Work::new()) };
}

/// At least `len` elements of `buf`, keeping the existing allocation. Callers
/// overwrite every element they read, so reused contents need no clearing.
fn reuse<const N: usize>(buf: &mut Vec<[f32; N]>, len: usize) -> &mut [[f32; N]] {
    if buf.len() < len {
        buf.resize(len, [0.0; N]);
    }
    &mut buf[..len]
}

/// Guide statistics of one row, split into channels `[i, i², c1, c2]` and
/// `[i·c1, i·c2]` where `i` is luma and `c1, c2` the colour differences.
fn stats_row(p: &[[f32; 3]], out4: &mut [[f32; 4]], out2: &mut [[f32; 2]], yw: [f32; 3]) {
    #[cfg(target_arch = "aarch64")]
    {
        use std::arch::aarch64::*;
        let n = p.len();
        let full = n & !3;
        // SAFETY: each chunk reads 12 contiguous floats (four RGB pixels) and
        // writes eight and four floats into the matching slices.
        unsafe {
            let mut x = 0;
            while x < full {
                let rgb = vld3q_f32(p.as_ptr().add(x) as *const f32);
                let (r, g, b) = (rgb.0, rgb.1, rgb.2);
                let i = vaddq_f32(
                    vaddq_f32(vmulq_n_f32(r, yw[0]), vmulq_n_f32(g, yw[1])),
                    vmulq_n_f32(b, yw[2]),
                );
                let i2 = vmulq_f32(i, i);
                let c1 = vsubq_f32(r, g);
                let c2 = vsubq_f32(b, g);
                let ic1 = vmulq_f32(i, c1);
                let ic2 = vmulq_f32(i, c2);
                vst4q_f32(
                    out4.as_mut_ptr().add(x) as *mut f32,
                    float32x4x4_t(i, i2, c1, c2),
                );
                vst2q_f32(
                    out2.as_mut_ptr().add(x) as *mut f32,
                    float32x4x2_t(ic1, ic2),
                );
                x += 4;
            }
        }
        for ((o4, o2), p) in out4[full..]
            .iter_mut()
            .zip(&mut out2[full..])
            .zip(&p[full..])
        {
            let i = p[0] * yw[0] + p[1] * yw[1] + p[2] * yw[2];
            let (c1, c2) = (p[0] - p[1], p[2] - p[1]);
            *o4 = [i, i * i, c1, c2];
            *o2 = [i * c1, i * c2];
        }
    }
    #[cfg(not(target_arch = "aarch64"))]
    for ((o4, o2), p) in out4.iter_mut().zip(out2).zip(p) {
        let i = p[0] * yw[0] + p[1] * yw[1] + p[2] * yw[2];
        let (c1, c2) = (p[0] - p[1], p[2] - p[1]);
        *o4 = [i, i * i, c1, c2];
        *o2 = [i * c1, i * c2];
    }
}

/// Guided-filter coefficients `a1, b1, a2, b2` from the blurred statistics.
fn coef_row(m4: &[[f32; 4]], m2: &[[f32; 2]], out: &mut [[f32; 4]], eps: f32) {
    #[cfg(target_arch = "aarch64")]
    {
        use std::arch::aarch64::*;
        let n = m4.len();
        let full = n & !3;
        // SAFETY: each chunk reads sixteen and eight contiguous floats and
        // writes sixteen into the matching slice; no lane crosses another.
        unsafe {
            let zero = vdupq_n_f32(0.0);
            let ep = vdupq_n_f32(eps);
            let mut x = 0;
            while x < full {
                let a = vld4q_f32(m4.as_ptr().add(x) as *const f32);
                let b = vld2q_f32(m2.as_ptr().add(x) as *const f32);
                let (m0, m1, m2v, m3) = (a.0, a.1, a.2, a.3);
                let (m4v, m5) = (b.0, b.1);
                let var = vaddq_f32(vmaxq_f32(vsubq_f32(m1, vmulq_f32(m0, m0)), zero), ep);
                let a1 = vdivq_f32(vsubq_f32(m4v, vmulq_f32(m0, m2v)), var);
                let b1 = vsubq_f32(m2v, vmulq_f32(a1, m0));
                let a2 = vdivq_f32(vsubq_f32(m5, vmulq_f32(m0, m3)), var);
                let b2 = vsubq_f32(m3, vmulq_f32(a2, m0));
                vst4q_f32(
                    out.as_mut_ptr().add(x) as *mut f32,
                    float32x4x4_t(a1, b1, a2, b2),
                );
                x += 4;
            }
        }
        for ((o, m4), m2) in out[full..].iter_mut().zip(&m4[full..]).zip(&m2[full..]) {
            let m = [m4[0], m4[1], m4[2], m4[3], m2[0], m2[1]];
            let var = (m[1] - m[0] * m[0]).max(0.0) + eps;
            let a1 = (m[4] - m[0] * m[2]) / var;
            let a2 = (m[5] - m[0] * m[3]) / var;
            *o = [a1, m[2] - a1 * m[0], a2, m[3] - a2 * m[0]];
        }
    }
    #[cfg(not(target_arch = "aarch64"))]
    for ((o, m4), m2) in out.iter_mut().zip(m4).zip(m2) {
        let m = [m4[0], m4[1], m4[2], m4[3], m2[0], m2[1]];
        let var = (m[1] - m[0] * m[0]).max(0.0) + eps;
        let a1 = (m[4] - m[0] * m[2]) / var;
        let a2 = (m[5] - m[0] * m[3]) / var;
        *o = [a1, m[2] - a1 * m[0], a2, m[3] - a2 * m[0]];
    }
}

/// The colour rebuild of one row in place, with luma unchanged.
fn rebuild_row(p: &mut [[f32; 3]], c: &[[f32; 4]], yw: [f32; 3], mix: f32) {
    #[cfg(target_arch = "aarch64")]
    {
        use std::arch::aarch64::*;
        let n = p.len();
        let full = n & !3;
        // SAFETY: each chunk reads twelve and sixteen contiguous floats and
        // writes twelve back over the matching pixels.
        unsafe {
            let mixv = vdupq_n_f32(mix);
            let mut x = 0;
            while x < full {
                let rgb = vld3q_f32(p.as_ptr().add(x) as *const f32);
                let cf = vld4q_f32(c.as_ptr().add(x) as *const f32);
                let (r, g, b) = (rgb.0, rgb.1, rgb.2);
                let i = vaddq_f32(
                    vaddq_f32(vmulq_n_f32(r, yw[0]), vmulq_n_f32(g, yw[1])),
                    vmulq_n_f32(b, yw[2]),
                );
                let c1 = vsubq_f32(r, g);
                let c2 = vsubq_f32(b, g);
                let t1 = vsubq_f32(vaddq_f32(vmulq_f32(cf.0, i), cf.1), c1);
                let t2 = vsubq_f32(vaddq_f32(vmulq_f32(cf.2, i), cf.3), c2);
                let c1 = vaddq_f32(c1, vmulq_f32(t1, mixv));
                let c2 = vaddq_f32(c2, vmulq_f32(t2, mixv));
                let g = vsubq_f32(vsubq_f32(i, vmulq_n_f32(c1, yw[0])), vmulq_n_f32(c2, yw[2]));
                vst3q_f32(
                    p.as_mut_ptr().add(x) as *mut f32,
                    float32x4x3_t(vaddq_f32(g, c1), g, vaddq_f32(g, c2)),
                );
                x += 4;
            }
        }
        for (p, c) in p[full..].iter_mut().zip(&c[full..]) {
            let i = p[0] * yw[0] + p[1] * yw[1] + p[2] * yw[2];
            let (c1, c2) = (p[0] - p[1], p[2] - p[1]);
            let c1 = c1 + (c[0] * i + c[1] - c1) * mix;
            let c2 = c2 + (c[2] * i + c[3] - c2) * mix;
            let g = i - yw[0] * c1 - yw[2] * c2;
            *p = [g + c1, g, g + c2];
        }
    }
    #[cfg(not(target_arch = "aarch64"))]
    for (p, c) in p.iter_mut().zip(c) {
        let i = p[0] * yw[0] + p[1] * yw[1] + p[2] * yw[2];
        let (c1, c2) = (p[0] - p[1], p[2] - p[1]);
        let c1 = c1 + (c[0] * i + c[1] - c1) * mix;
        let c2 = c2 + (c[2] * i + c[3] - c2) * mix;
        let g = i - yw[0] * c1 - yw[2] * c2;
        *p = [g + c1, g, g + c2];
    }
}

/// The guided filter, band by band. Each band holds the horizontally blurred
/// statistics and coefficients for its rows plus the halo the vertical pass
/// reads. A band's window ends `halo` rows below it, and the next band's
/// window starts `halo` rows above its own first row, so the two overlap by
/// `2 * halo` rows: those are carried across instead of being blurred twice,
/// which also means no original has to be kept aside for a later band.
pub(super) fn blur_guided(
    neg: &mut Negative,
    b: BoxBlur,
    eps: f32,
    mix: f32,
    yw: [f32; 3],
    band: usize,
) {
    let h = neg.height;
    let halo = 2 * b.outer;
    // A band always covers the halo, so it carries the whole overlap itself.
    let band = band.max(halo).min(h);
    // A nested call on the same thread (another preview/denoise job) finds
    // the thread-local buffers already borrowed: it uses fresh local buffers
    // instead of panicking. The common non-overlapping call reuses them.
    BANDS.with(|cell| match cell.try_borrow_mut() {
        Ok(mut bufs) => blur_bands(neg, b, eps, mix, yw, band, &mut bufs),
        Err(_) => {
            let mut local = Bands::new();
            blur_bands(neg, b, eps, mix, yw, band, &mut local);
        }
    });
}

fn blur_bands(
    neg: &mut Negative,
    b: BoxBlur,
    eps: f32,
    mix: f32,
    yw: [f32; 3],
    band: usize,
    bufs: &mut Bands,
) {
    let (w, h) = (neg.width, neg.height);
    let halo = 2 * b.outer;
    let need6 = w * (band + 2 * halo);
    let need4 = w * (band + halo);
    let rows_a = reuse(&mut bufs.sa, need6);
    let rows_b = reuse(&mut bufs.sb, need6);
    let rows_c = reuse(&mut bufs.coef, need4);
    let mut y0 = 0;
    let mut first = true;
    // The previous band's window, whose tail this band's window starts with.
    let (mut prev_n6, mut prev_n4) = (0usize, 0usize);
    while y0 < h {
        let y1 = (y0 + band).min(h);
        let nrows = y1 - y0;
        let first6 = y0 as isize - halo as isize;
        let first4 = y0 as isize - b.outer as isize;
        let n6 = nrows + 2 * halo;
        let n4 = nrows + halo;
        // The window's first `2 * halo` rows are image rows `y0 - halo` up to
        // `y0 + halo`; the previous band blurred exactly those rows, before
        // the smoothed pixels below `y0` were written. Every row left to
        // compute starts at `y0 + halo`, which nothing has overwritten yet.
        let (start6, start4) = if first { (0, 0) } else { (2 * halo, halo) };
        if !first {
            let tail = (prev_n6 - 2 * halo) * w;
            rows_a.copy_within(tail..prev_n6 * w, 0);
            rows_b.copy_within(tail..prev_n6 * w, 0);
        }
        // Horizontal pass, fed straight from the guide statistics.
        {
            let src = &neg.data[..];
            rows_a[start6 * w..n6 * w]
                .par_chunks_mut(w)
                .zip(rows_b[start6 * w..n6 * w].par_chunks_mut(w))
                .enumerate()
                .for_each(|(i, (out_a, out_b))| {
                    let gy = at(first6 + (start6 + i) as isize, h);
                    let row = &src[gy * w..(gy + 1) * w];
                    WORK.with(|work| {
                        let mut work = work.borrow_mut();
                        let work = &mut *work;
                        let sa = reuse(&mut work.sa, w);
                        let sb = reuse(&mut work.sb, w);
                        stats_row(row, sa, sb, yw);
                        row_pass(sa, out_a, b);
                        row_pass(sb, out_b, b);
                    });
                });
        }
        // Coefficients from the vertical pass, then their own horizontal pass.
        if !first {
            rows_c.copy_within((prev_n4 - halo) * w..prev_n4 * w, 0);
        }
        {
            let blurred_a = &rows_a[..n6 * w];
            let blurred_b = &rows_b[..n6 * w];
            rows_c[start4 * w..n4 * w]
                .par_chunks_mut(w)
                .enumerate()
                .for_each(|(i, out)| {
                    let gy = at(first4 + (start4 + i) as isize, h);
                    WORK.with(|work| {
                        let mut work = work.borrow_mut();
                        let work = &mut *work;
                        let ma = reuse(&mut work.sa, w);
                        let mb = reuse(&mut work.sb, w);
                        let coef = reuse(&mut work.coef, w);
                        col_pass(blurred_a, w, first6, gy, h, b, ma);
                        col_pass(blurred_b, w, first6, gy, h, b, mb);
                        coef_row(ma, mb, coef, eps);
                        row_pass(coef, out, b);
                    });
                });
        }
        // Vertical pass, then the colour rebuild in place.
        {
            let coef = &rows_c[..n4 * w];
            neg.data[y0 * w..y1 * w]
                .par_chunks_mut(w)
                .enumerate()
                .for_each(|(i, row)| {
                    WORK.with(|work| {
                        let mut work = work.borrow_mut();
                        let work = &mut *work;
                        let c = reuse(&mut work.coef, w);
                        col_pass(coef, w, first4, y0 + i, h, b, c);
                        rebuild_row(row, c, yw, mix);
                    });
                });
        }
        prev_n6 = n6;
        prev_n4 = n4;
        first = false;
        y0 = y1;
    }
}
