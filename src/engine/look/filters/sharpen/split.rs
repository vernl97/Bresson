//! Split one interleaved RGB row into three channel rows.

/// Split one interleaved RGB row into three channel rows.
#[cfg(target_arch = "aarch64")]
pub(super) fn split_row(src: &[[f32; 3]], r0: &mut [f32], r1: &mut [f32], r2: &mut [f32]) {
    use std::arch::aarch64::*;
    let n = src.len();
    let p = src.as_ptr() as *const f32;
    let (d0, d1, d2) = (r0.as_mut_ptr(), r1.as_mut_ptr(), r2.as_mut_ptr());
    let mut x = 0;
    // SAFETY: x + 4 <= n, so the loads/stores cover four whole pixels inside
    // the source and destination rows; the tail stays inside as well.
    unsafe {
        while x + 4 <= n {
            let v = vld3q_f32(p.add(x * 3));
            vst1q_f32(d0.add(x), v.0);
            vst1q_f32(d1.add(x), v.1);
            vst1q_f32(d2.add(x), v.2);
            x += 4;
        }
        while x < n {
            let v = *src.get_unchecked(x);
            *d0.add(x) = v[0];
            *d1.add(x) = v[1];
            *d2.add(x) = v[2];
            x += 1;
        }
    }
}

#[cfg(not(target_arch = "aarch64"))]
pub(super) fn split_row(src: &[[f32; 3]], r0: &mut [f32], r1: &mut [f32], r2: &mut [f32]) {
    for x in 0..src.len() {
        let p = src[x];
        r0[x] = p[0];
        r1[x] = p[1];
        r2[x] = p[2];
    }
}
