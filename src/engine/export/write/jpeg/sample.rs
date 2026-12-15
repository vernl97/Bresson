//! RGB/YCbCr block extraction and coefficient quantization for the JPEG
//! encoder. Every path matches the reference encoder bit for bit.

use super::tables::quant_tables;

/// Exact divider for `round(a / q)` (ties away from zero): the quantized
/// coefficient magnitude is `(a.abs() + q / 2) * magic >> 20`, where `magic`
/// is `ceil(2^20 / q)`. The coefficients of a 8-bit DCT fit in ±1024, so
/// `(a.abs() + q/2) * q < 2^20` for every divisor (1..=255) and the product
/// fits in `u32`.
const QUANT_SHIFT: u32 = 20;

#[derive(Clone, Copy)]
pub(super) struct Quant {
    magic: u32,
    bias: u32,
}

impl Quant {
    pub(super) fn new(q: u8) -> Self {
        let q = u32::from(q);
        Self {
            magic: (1u32 << QUANT_SHIFT).div_ceil(q),
            bias: q / 2,
        }
    }
}

/// The scaled luma and chroma coefficient quantizers for `quality`.
pub(super) struct QuantTable {
    magic: [u32; 64],
    bias: [u32; 64],
}

impl QuantTable {
    fn new(q: [u8; 64]) -> Self {
        Self {
            magic: q.map(|v| Quant::new(v).magic),
            bias: q.map(|v| Quant::new(v).bias),
        }
    }
}

pub(super) fn quantizers(quality: u8) -> (QuantTable, QuantTable) {
    let (luma, chroma) = quant_tables(quality);
    (QuantTable::new(luma), QuantTable::new(chroma))
}

#[cfg(any(test, not(target_arch = "aarch64")))]
#[inline(always)]
pub(super) fn quantize_one(a: i32, q: Quant) -> i32 {
    let m = a.unsigned_abs();
    let r = (((m + q.bias) * q.magic) >> QUANT_SHIFT) as i32;
    if a < 0 { -r } else { r }
}

#[cfg(not(target_arch = "aarch64"))]
#[inline(always)]
fn quantize_coeff(dct: i32, q: Quant) -> i32 {
    quantize_one(dct / 8, q)
}

/// Quantize the 64 DCT coefficients in place, identical to
/// `((dct / 8) as f32 / q as f32).round() as i32`.
#[inline(always)]
pub(super) fn quantize_block(dct: &mut [i32; 64], q: &QuantTable) {
    #[cfg(target_arch = "aarch64")]
    {
        use std::arch::aarch64::*;
        // SAFETY: 64 coefficients = 16 groups of four `i32`; each load/store
        // covers four of them and the magic/bias tables hold 64 entries.
        unsafe {
            let k7 = vdupq_n_s32(7);
            let zero = vdupq_n_s32(0);
            let mut i = 0;
            while i < 64 {
                let x = vld1q_s32(dct.as_ptr().add(i));
                // Signed integer division by 8 truncates toward zero.
                let sign = vshrq_n_s32::<31>(x);
                let a = vshrq_n_s32::<3>(vaddq_s32(x, vandq_s32(sign, k7)));
                let mag = vreinterpretq_u32_s32(vabsq_s32(a));
                let bias = vld1q_u32(q.bias.as_ptr().add(i));
                let magic = vld1q_u32(q.magic.as_ptr().add(i));
                let n = vaddq_u32(mag, bias);
                let r = vreinterpretq_s32_u32(vshrq_n_u32::<20>(vmulq_u32(n, magic)));
                let neg = vcltq_s32(a, zero);
                let out = vbslq_s32(neg, vnegq_s32(r), r);
                vst1q_s32(dct.as_mut_ptr().add(i), out);
                i += 4;
            }
        }
    }
    #[cfg(not(target_arch = "aarch64"))]
    for i in 0..64 {
        dct[i] = quantize_coeff(
            dct[i],
            Quant {
                magic: q.magic[i],
                bias: q.bias[i],
            },
        );
    }
}

/// Fixed-point BT.601 full-range RGB -> YCbCr, identical to `image`'s.
#[inline(always)]
fn rgb_to_ycbcr(r: u8, g: u8, b: u8) -> (u8, u8, u8) {
    let r = i32::from(r);
    let g = i32::from(g);
    let b = i32::from(b);
    const C_YR: i32 = 19595;
    const C_YG: i32 = 38469;
    const C_YB: i32 = 7471;
    const Y_ROUNDING: i32 = (1 << 15) - 1;
    const C_UR: i32 = 11059;
    const C_UG: i32 = 21709;
    const C_UB: i32 = 32768;
    const UV_BIAS_ROUNDING: i32 = (128 * (1 << 16)) + ((1 << 15) - 1);
    const C_VR: i32 = C_UB;
    const C_VG: i32 = 27439;
    const C_VB: i32 = 5329;

    let y = (C_YR * r + C_YG * g + C_YB * b + Y_ROUNDING) >> 16;
    let cb = (-C_UR * r - C_UG * g + C_UB * b + UV_BIAS_ROUNDING) >> 16;
    let cr = (C_VR * r - C_VG * g - C_VB * b + UV_BIAS_ROUNDING) >> 16;
    (y as u8, cb as u8, cr as u8)
}

/// Convert one interior row of eight RGB pixels into its Y/Cb/Cr bytes.
#[cfg(target_arch = "aarch64")]
#[inline(always)]
fn row_ycbcr(row: &[u8], yb: &mut [u8; 64], cbb: &mut [u8; 64], crb: &mut [u8; 64], off: usize) {
    use std::arch::aarch64::*;
    const Y_ROUNDING: u32 = (1 << 15) - 1;
    const UV_BIAS_ROUNDING: u32 = (128 * (1 << 16)) + ((1 << 15) - 1);
    // SAFETY: `row` is 24 bytes (the 8 RGB pixels); the reads are 24 bytes
    // and each block store writes 8 bytes at `off` (`off + 8 <= 64`).
    unsafe {
        let rgb = vld3_u8(row.as_ptr());
        let r = vmovl_u8(rgb.0);
        let g = vmovl_u8(rgb.1);
        let b = vmovl_u8(rgb.2);
        let (rlo, rhi) = (vget_low_u16(r), vget_high_u16(r));
        let (glo, ghi) = (vget_low_u16(g), vget_high_u16(g));
        let (blo, bhi) = (vget_low_u16(b), vget_high_u16(b));
        let yc = (vdup_n_u16(19595), vdup_n_u16(38469), vdup_n_u16(7471));
        let y_lo = vmlal_u16(
            vmlal_u16(vmlal_u16(vdupq_n_u32(Y_ROUNDING), rlo, yc.0), glo, yc.1),
            blo,
            yc.2,
        );
        let y_hi = vmlal_u16(
            vmlal_u16(vmlal_u16(vdupq_n_u32(Y_ROUNDING), rhi, yc.0), ghi, yc.1),
            bhi,
            yc.2,
        );
        let cb_lo = vmlsl_u16(
            vmlsl_u16(
                vmlal_u16(vdupq_n_u32(UV_BIAS_ROUNDING), blo, vdup_n_u16(32768)),
                rlo,
                vdup_n_u16(11059),
            ),
            glo,
            vdup_n_u16(21709),
        );
        let cb_hi = vmlsl_u16(
            vmlsl_u16(
                vmlal_u16(vdupq_n_u32(UV_BIAS_ROUNDING), bhi, vdup_n_u16(32768)),
                rhi,
                vdup_n_u16(11059),
            ),
            ghi,
            vdup_n_u16(21709),
        );
        let cr_lo = vmlsl_u16(
            vmlsl_u16(
                vmlal_u16(vdupq_n_u32(UV_BIAS_ROUNDING), rlo, vdup_n_u16(32768)),
                glo,
                vdup_n_u16(27439),
            ),
            blo,
            vdup_n_u16(5329),
        );
        let cr_hi = vmlsl_u16(
            vmlsl_u16(
                vmlal_u16(vdupq_n_u32(UV_BIAS_ROUNDING), rhi, vdup_n_u16(32768)),
                ghi,
                vdup_n_u16(27439),
            ),
            bhi,
            vdup_n_u16(5329),
        );
        let pack = |lo, hi| {
            vqmovn_u16(vcombine_u16(
                vqmovn_u32(vshrq_n_u32::<16>(lo)),
                vqmovn_u32(vshrq_n_u32::<16>(hi)),
            ))
        };
        vst1_u8(yb.as_mut_ptr().add(off), pack(y_lo, y_hi));
        vst1_u8(cbb.as_mut_ptr().add(off), pack(cb_lo, cb_hi));
        vst1_u8(crb.as_mut_ptr().add(off), pack(cr_lo, cr_hi));
    }
}

/// Fill one 8x8 block's Y/Cb/Cr planes from an RGB strip of `w` x `h`.
#[allow(clippy::too_many_arguments)]
#[inline(always)]
pub(super) fn fill_ycbcr_block(
    data: &[u8],
    w: usize,
    h: usize,
    x0: usize,
    y0: usize,
    yb: &mut [u8; 64],
    cbb: &mut [u8; 64],
    crb: &mut [u8; 64],
) {
    if x0 + 8 <= w && y0 + 8 <= h {
        for yy in 0..8 {
            let start = ((y0 + yy) * w + x0) * 3;
            let row = &data[start..start + 24];
            #[cfg(target_arch = "aarch64")]
            {
                row_ycbcr(row, yb, cbb, crb, yy * 8);
                continue;
            }
            #[cfg(not(target_arch = "aarch64"))]
            for xx in 0..8 {
                let p = xx * 3;
                let (y, cb, cr) = rgb_to_ycbcr(row[p], row[p + 1], row[p + 2]);
                yb[yy * 8 + xx] = y;
                cbb[yy * 8 + xx] = cb;
                crb[yy * 8 + xx] = cr;
            }
        }
    } else {
        for yy in 0..8 {
            let sy = (y0 + yy).min(h - 1);
            for xx in 0..8 {
                let sx = (x0 + xx).min(w - 1);
                let p = (sy * w + sx) * 3;
                let (y, cb, cr) = rgb_to_ycbcr(data[p], data[p + 1], data[p + 2]);
                yb[yy * 8 + xx] = y;
                cbb[yy * 8 + xx] = cb;
                crb[yy * 8 + xx] = cr;
            }
        }
    }
}

/// Fill one 8x8 grey block from a `w` x `h` 8-bit image, edge-clamped.
#[inline(always)]
pub(super) fn fill_gray_block(
    data: &[u8],
    w: usize,
    h: usize,
    x0: usize,
    y0: usize,
    block: &mut [u8; 64],
) {
    if x0 + 8 <= w && y0 + 8 <= h {
        for yy in 0..8 {
            let row = &data[(y0 + yy) * w + x0..][..8];
            block[yy * 8..yy * 8 + 8].copy_from_slice(row);
        }
    } else {
        for yy in 0..8 {
            let sy = (y0 + yy).min(h - 1);
            for xx in 0..8 {
                let sx = (x0 + xx).min(w - 1);
                block[yy * 8 + xx] = data[sy * w + sx];
            }
        }
    }
}
