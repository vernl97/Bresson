//! A fast baseline JPEG encoder whose bytes match the `image` crate's.
//!
//! The reference encoder walks a generic `GenericImageView` with per-pixel
//! bounds checks and writes the entropy stream through `Write::write_all` a
//! byte at a time. Here the pixel source is a plain slice (with NEON RGB to
//! YCbCr), the bit writer appends into the output `Vec` directly, and the DCT,
//! quantization rounding and Huffman tables are identical, so each strip's
//! JPEG is byte for byte what the reference produced.

use super::fdct::fdct;
use super::sample::{fill_gray_block, fill_ycbcr_block, quantize_block, quantizers};
use super::tables::*;

/// Maximum ICC profile payload per APP2 segment.
const ICC_CHUNK: usize = 65533 - 14;

struct BitWriter {
    out: Vec<u8>,
    acc: u64,
    nbits: u8,
}

impl BitWriter {
    fn new(capacity: usize) -> Self {
        Self {
            out: Vec::with_capacity(capacity),
            acc: 0,
            nbits: 0,
        }
    }

    #[inline(always)]
    fn write_bits(&mut self, bits: u32, size: u8) {
        if size == 0 {
            return;
        }
        self.nbits += size;
        self.acc |= u64::from(bits) << (64 - self.nbits);
        while self.nbits >= 8 {
            let byte = (self.acc >> 56) as u8;
            self.out.push(byte);
            if byte == 0xFF {
                self.out.push(0x00);
            }
            self.nbits -= 8;
            self.acc <<= 8;
        }
    }

    #[inline(always)]
    fn huffman(&mut self, val: u8, table: &[(u8, u16); 256]) {
        let (size, code) = table[val as usize];
        self.write_bits(u32::from(code), size);
    }

    /// Write the Huffman code of `symbol` followed by `value`'s `size` bits in
    /// one go (one bit-buffer append instead of two).
    #[inline(always)]
    fn write_symbol(&mut self, symbol: u8, size: u8, value: u16, table: &[(u8, u16); 256]) {
        let (code_size, code) = table[symbol as usize];
        let bits = (u32::from(code) << size) | u32::from(value);
        self.write_bits(bits, code_size + size);
    }

    #[inline(always)]
    fn write_block(
        &mut self,
        block: &[i32; 64],
        prevdc: i32,
        dctable: &[(u8, u16); 256],
        actable: &[(u8, u16); 256],
    ) -> i32 {
        let dcval = block[0];
        let diff = dcval - prevdc;
        let (size, value) = encode_coefficient(diff);
        self.write_symbol(size, size, value, dctable);

        let mut zero_run = 0u8;
        for &k in &UNZIGZAG[1..] {
            let coeff = block[k as usize];
            if coeff == 0 {
                zero_run += 1;
            } else {
                while zero_run > 15 {
                    self.huffman(0xF0, actable);
                    zero_run -= 16;
                }
                let (size, value) = encode_coefficient(coeff);
                let symbol = (zero_run << 4) | size;
                self.write_symbol(symbol, size, value, actable);
                zero_run = 0;
            }
        }
        if block[UNZIGZAG[63] as usize] == 0 {
            self.huffman(0x00, actable);
        }
        dcval
    }

    fn pad_byte(&mut self) {
        self.write_bits(0x7F, 7);
    }
}

#[inline(always)]
fn encode_coefficient(coefficient: i32) -> (u8, u16) {
    let magnitude = coefficient.unsigned_abs() as u16;
    let size = (16 - magnitude.leading_zeros()) as u8;
    let mask = (1u32 << size as usize) - 1;
    let val = if coefficient < 0 {
        (coefficient - 1) as u16 & mask as u16
    } else {
        coefficient as u16 & mask as u16
    };
    (size, val)
}

fn write_rgb_header(
    out: &mut Vec<u8>,
    w: u16,
    h: u16,
    quality: u8,
    exif: Option<&[u8]>,
    icc: Option<&[u8]>,
) -> anyhow::Result<()> {
    out.extend_from_slice(&[0xFF, 0xD8]);
    // APP0 JFIF 1.2, 1x1 aspect ratio, no density unit, no thumbnail.
    segment(
        out,
        0xE0,
        &[b'J', b'F', b'I', b'F', 0, 1, 2, 0, 0, 1, 0, 1, 0, 0],
    );
    if let Some(exif) = exif.filter(|e| !e.is_empty()) {
        let mut payload = Vec::with_capacity(6 + exif.len());
        payload.extend_from_slice(b"Exif\0\0");
        payload.extend_from_slice(exif);
        segment(out, 0xE1, &payload);
    }
    if let Some(icc) = icc.filter(|p| !p.is_empty()) {
        if icc.len() > ICC_CHUNK * 255 {
            anyhow::bail!("ICC profile too large");
        }
        let num_chunks = icc.len().div_ceil(ICC_CHUNK) as u8;
        let mut payload = Vec::with_capacity(14 + ICC_CHUNK.min(icc.len()));
        for (i, chunk) in icc.chunks(ICC_CHUNK).enumerate() {
            payload.clear();
            payload.extend_from_slice(b"ICC_PROFILE\0");
            payload.push(i as u8 + 1);
            payload.push(num_chunks);
            payload.extend_from_slice(chunk);
            segment(out, 0xE2, &payload);
        }
    }
    let (luma, chroma) = quant_tables(quality);
    frame_header(out, w, h, &[(1, 0x11, 0), (2, 0x11, 1), (3, 0x11, 1)]);
    quant_segment(out, 0, &luma);
    quant_segment(out, 1, &chroma);
    huffman_segment(out, 0, 0, &LUMA_DC_CODE_LENGTHS, &LUMA_DC_VALUES);
    huffman_segment(out, 1, 0, &LUMA_AC_CODE_LENGTHS, &LUMA_AC_VALUES);
    huffman_segment(out, 0, 1, &CHROMA_DC_CODE_LENGTHS, &CHROMA_DC_VALUES);
    huffman_segment(out, 1, 1, &CHROMA_AC_CODE_LENGTHS, &CHROMA_AC_VALUES);
    scan_header(out, &[(1, 0x00), (2, 0x11), (3, 0x11)]);
    Ok(())
}

/// Encode an `w` x `h` 8-bit RGB strip as a baseline 4:4:4 JPEG.
pub(super) fn encode_rgb(
    data: &[u8],
    w: usize,
    h: usize,
    quality: u8,
    exif: Option<&[u8]>,
    icc: Option<&[u8]>,
) -> anyhow::Result<Vec<u8>> {
    let mut bw = BitWriter::new(w * h / 2 + 4096);
    write_rgb_header(&mut bw.out, w as u16, h as u16, quality, exif, icc)?;
    let (luma_q, chroma_q) = quantizers(quality);
    let mut yblock = [0u8; 64];
    let mut cb_block = [0u8; 64];
    let mut cr_block = [0u8; 64];
    let mut y_dct = [0i32; 64];
    let mut cb_dct = [0i32; 64];
    let mut cr_dct = [0i32; 64];
    let (mut y_dc, mut cb_dc, mut cr_dc) = (0i32, 0i32, 0i32);
    for y0 in (0..h).step_by(8) {
        for x0 in (0..w).step_by(8) {
            fill_ycbcr_block(
                data,
                w,
                h,
                x0,
                y0,
                &mut yblock,
                &mut cb_block,
                &mut cr_block,
            );
            fdct(&yblock, &mut y_dct);
            fdct(&cb_block, &mut cb_dct);
            fdct(&cr_block, &mut cr_dct);
            quantize_block(&mut y_dct, &luma_q);
            quantize_block(&mut cb_dct, &chroma_q);
            quantize_block(&mut cr_dct, &chroma_q);
            y_dc = bw.write_block(&y_dct, y_dc, &LUMA_DC_LUT, &LUMA_AC_LUT);
            cb_dc = bw.write_block(&cb_dct, cb_dc, &CHROMA_DC_LUT, &CHROMA_AC_LUT);
            cr_dc = bw.write_block(&cr_dct, cr_dc, &CHROMA_DC_LUT, &CHROMA_AC_LUT);
        }
    }
    bw.pad_byte();
    bw.out.extend_from_slice(&[0xFF, 0xD9]);
    Ok(bw.out)
}

/// Encode an `w` x `h` 8-bit greyscale image as a baseline JPEG.
pub(super) fn encode_gray(data: &[u8], w: usize, h: usize, quality: u8) -> Vec<u8> {
    let mut bw = BitWriter::new(w * h / 2 + 4096);
    bw.out.extend_from_slice(&[0xFF, 0xD8]);
    segment(
        &mut bw.out,
        0xE0,
        &[b'J', b'F', b'I', b'F', 0, 1, 2, 0, 0, 1, 0, 1, 0, 0],
    );
    let (luma, _) = quant_tables(quality);
    frame_header(&mut bw.out, w as u16, h as u16, &[(1, 0x11, 0)]);
    quant_segment(&mut bw.out, 0, &luma);
    huffman_segment(&mut bw.out, 0, 0, &LUMA_DC_CODE_LENGTHS, &LUMA_DC_VALUES);
    huffman_segment(&mut bw.out, 1, 0, &LUMA_AC_CODE_LENGTHS, &LUMA_AC_VALUES);
    scan_header(&mut bw.out, &[(1, 0x00)]);
    let (luma_q, _) = quantizers(quality);
    let mut block = [0u8; 64];
    let mut dct = [0i32; 64];
    let mut dc = 0i32;
    for y0 in (0..h).step_by(8) {
        for x0 in (0..w).step_by(8) {
            fill_gray_block(data, w, h, x0, y0, &mut block);
            fdct(&block, &mut dct);
            quantize_block(&mut dct, &luma_q);
            dc = bw.write_block(&dct, dc, &LUMA_DC_LUT, &LUMA_AC_LUT);
        }
    }
    bw.pad_byte();
    bw.out.extend_from_slice(&[0xFF, 0xD9]);
    bw.out
}
