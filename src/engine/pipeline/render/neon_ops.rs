use std::arch::aarch64::*;

/// `v` clamped to 0..=1 in four lanes.
#[inline(always)]
#[allow(unsafe_op_in_unsafe_fn)]
unsafe fn clamp01(v: float32x4_t) -> float32x4_t {
    vminq_f32(vmaxq_f32(v, vdupq_n_f32(0.0)), vdupq_n_f32(1.0))
}

/// One row of the 3×3 matrix in four lanes: fused multiply-adds, so the
/// output stage never loads a matrix element more than once.
#[inline(always)]
#[allow(unsafe_op_in_unsafe_fn)]
pub(super) unsafe fn mul_row(
    m: [f32; 3],
    r: float32x4_t,
    g: float32x4_t,
    b: float32x4_t,
) -> float32x4_t {
    vfmaq_n_f32(vfmaq_n_f32(vmulq_n_f32(r, m[0]), g, m[1]), b, m[2])
}

/// `color::compress_gamut` in four lanes, with its all-in-gamut fast
/// path as a quad-wide test: the common quad skips the divisions.
#[inline(always)]
#[allow(unsafe_op_in_unsafe_fn)]
pub(super) unsafe fn compress_gamut4(
    o0: float32x4_t,
    o1: float32x4_t,
    o2: float32x4_t,
    luma: [f32; 3],
) -> (float32x4_t, float32x4_t, float32x4_t) {
    // Where gamut compression starts, as a share of the distance from
    // grey to the boundary (`color::GAMUT_KNEE`).
    let knee = 0.8;
    let zero = vdupq_n_f32(0.0);
    let one = vdupq_n_f32(1.0);
    let g = clamp01(mul_row(luma, o0, o1, o2));
    let mn = vminq_f32(vminq_f32(o0, o1), o2);
    let mx = vmaxq_f32(vmaxq_f32(o0, o1), o2);
    let fast = vandq_u32(
        vandq_u32(
            vcgeq_f32(g, vdupq_n_f32(1e-6)),
            vcleq_f32(g, vdupq_n_f32(1.0 - 1e-6)),
        ),
        vandq_u32(
            vcgeq_f32(mn, vmulq_n_f32(g, 1.0 - knee)),
            vcleq_f32(mx, vfmaq_n_f32(g, vsubq_f32(one, g), knee)),
        ),
    );
    // The common quad is entirely inside the knee: no divisions at all.
    if vmaxvq_u32(vmvnq_u32(fast)) == 0 {
        return (o0, o1, o2);
    }
    let d1 = vdivq_f32(vsubq_f32(g, mn), vmaxq_f32(g, vdupq_n_f32(1e-6)));
    let d2 = vdivq_f32(
        vsubq_f32(mx, g),
        vmaxq_f32(vsubq_f32(one, g), vdupq_n_f32(1e-6)),
    );
    let d = vmaxq_f32(vmaxq_f32(zero, d1), d2);
    let need = vandq_u32(vmvnq_u32(fast), vcgtq_f32(d, vdupq_n_f32(knee)));
    if vmaxvq_u32(need) == 0 {
        return (o0, o1, o2);
    }
    let x = vmulq_n_f32(vsubq_f32(d, vdupq_n_f32(knee)), 1.0 / (1.0 - knee));
    let k = vdivq_f32(
        vfmaq_n_f32(
            vdupq_n_f32(knee),
            vdivq_f32(x, vaddq_f32(one, x)),
            1.0 - knee,
        ),
        d,
    );
    let blend = |o: float32x4_t| vfmaq_f32(g, vsubq_f32(o, g), k);
    (
        vbslq_f32(need, blend(o0), o0),
        vbslq_f32(need, blend(o1), o1),
        vbslq_f32(need, blend(o2), o2),
    )
}

/// Four interleaved RGB pixels → three four-lane channels.
#[inline(always)]
#[allow(unsafe_op_in_unsafe_fn)]
pub(super) unsafe fn load_rgb3(p: &[[f32; 3]; 4]) -> (float32x4_t, float32x4_t, float32x4_t) {
    // SAFETY: `p` is exactly 12 contiguous f32, the shape vld3q reads.
    let v = unsafe { vld3q_f32(p.as_ptr() as *const f32) };
    (v.0, v.1, v.2)
}

/// Three four-lane channels → four interleaved RGB pixels.
#[cfg(test)]
#[inline(always)]
#[allow(unsafe_op_in_unsafe_fn)]
pub(super) unsafe fn store_rgb3(
    o: &mut [[f32; 3]],
    r: float32x4_t,
    g: float32x4_t,
    b: float32x4_t,
) {
    // SAFETY: `o` has four pixels, 12 contiguous f32, the shape vst3q writes.
    unsafe {
        store_rgb3_ptr(o.as_mut_ptr(), r, g, b);
    }
}

/// [`store_rgb3`] to a possibly uninitialised four-pixel destination: the
/// frame loop writes into `MaybeUninit` slots instead of zero-filling the
/// whole output buffer first.
#[inline(always)]
#[allow(unsafe_op_in_unsafe_fn)]
pub(super) unsafe fn store_rgb3_ptr(
    o: *mut [f32; 3],
    r: float32x4_t,
    g: float32x4_t,
    b: float32x4_t,
) {
    // SAFETY: caller guarantees `o` points to four writable pixels.
    unsafe { vst3q_f32(o as *mut f32, float32x4x3_t(r, g, b)) };
}
