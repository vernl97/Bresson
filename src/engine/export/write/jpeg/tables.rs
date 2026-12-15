//! Standard baseline JPEG tables and header helpers.
//!
//! The quantization scaling, Huffman tables, zigzag order and segment layout
//! are the `image` crate's, so the encoded stream is byte for byte the same.

/// Standard luma quantization table (ITU T.81 K.1).
#[rustfmt::skip]
pub(super) const STD_LUMA_QTABLE: [u8; 64] = [
    16, 11, 10, 16, 24, 40, 51, 61,
    12, 12, 14, 19, 26, 58, 60, 55,
    14, 13, 16, 24, 40, 57, 69, 56,
    14, 17, 22, 29, 51, 87, 80, 62,
    18, 22, 37, 56, 68, 109, 103, 77,
    24, 35, 55, 64, 81, 104, 113, 92,
    49, 64, 78, 87, 103, 121, 120, 101,
    72, 92, 95, 98, 112, 100, 103, 99,
];

/// Standard chroma quantization table (ITU T.81 K.2).
#[rustfmt::skip]
pub(super) const STD_CHROMA_QTABLE: [u8; 64] = [
    17, 18, 24, 47, 99, 99, 99, 99,
    18, 21, 26, 66, 99, 99, 99, 99,
    24, 26, 56, 99, 99, 99, 99, 99,
    47, 66, 99, 99, 99, 99, 99, 99,
    99, 99, 99, 99, 99, 99, 99, 99,
    99, 99, 99, 99, 99, 99, 99, 99,
    99, 99, 99, 99, 99, 99, 99, 99,
    99, 99, 99, 99, 99, 99, 99, 99,
];

/// Zigzag permutation of the 8 x 8 coefficient block.
#[rustfmt::skip]
pub(super) const UNZIGZAG: [u8; 64] = [
     0,  1,  8, 16,  9,  2,  3, 10,
    17, 24, 32, 25, 18, 11,  4,  5,
    12, 19, 26, 33, 40, 48, 41, 34,
    27, 20, 13,  6,  7, 14, 21, 28,
    35, 42, 49, 56, 57, 50, 43, 36,
    29, 22, 15, 23, 30, 37, 44, 51,
    58, 59, 52, 45, 38, 31, 39, 46,
    53, 60, 61, 54, 47, 55, 62, 63,
];

/// Table K.3: luma DC code lengths.
pub(super) static LUMA_DC_CODE_LENGTHS: [u8; 16] = [
    0x00, 0x01, 0x05, 0x01, 0x01, 0x01, 0x01, 0x01, 0x01, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
];
pub(super) static LUMA_DC_VALUES: [u8; 12] = [
    0x00, 0x01, 0x02, 0x03, 0x04, 0x05, 0x06, 0x07, 0x08, 0x09, 0x0A, 0x0B,
];
/// Table K.4: chroma DC code lengths.
pub(super) static CHROMA_DC_CODE_LENGTHS: [u8; 16] = [
    0x00, 0x03, 0x01, 0x01, 0x01, 0x01, 0x01, 0x01, 0x01, 0x01, 0x01, 0x00, 0x00, 0x00, 0x00, 0x00,
];
pub(super) static CHROMA_DC_VALUES: [u8; 12] = [
    0x00, 0x01, 0x02, 0x03, 0x04, 0x05, 0x06, 0x07, 0x08, 0x09, 0x0A, 0x0B,
];
/// Table K.5: luma AC code lengths.
pub(super) static LUMA_AC_CODE_LENGTHS: [u8; 16] = [
    0x00, 0x02, 0x01, 0x03, 0x03, 0x02, 0x04, 0x03, 0x05, 0x05, 0x04, 0x04, 0x00, 0x00, 0x01, 0x7D,
];
pub(super) static LUMA_AC_VALUES: [u8; 162] = [
    0x01, 0x02, 0x03, 0x00, 0x04, 0x11, 0x05, 0x12, 0x21, 0x31, 0x41, 0x06, 0x13, 0x51, 0x61, 0x07,
    0x22, 0x71, 0x14, 0x32, 0x81, 0x91, 0xA1, 0x08, 0x23, 0x42, 0xB1, 0xC1, 0x15, 0x52, 0xD1, 0xF0,
    0x24, 0x33, 0x62, 0x72, 0x82, 0x09, 0x0A, 0x16, 0x17, 0x18, 0x19, 0x1A, 0x25, 0x26, 0x27, 0x28,
    0x29, 0x2A, 0x34, 0x35, 0x36, 0x37, 0x38, 0x39, 0x3A, 0x43, 0x44, 0x45, 0x46, 0x47, 0x48, 0x49,
    0x4A, 0x53, 0x54, 0x55, 0x56, 0x57, 0x58, 0x59, 0x5A, 0x63, 0x64, 0x65, 0x66, 0x67, 0x68, 0x69,
    0x6A, 0x73, 0x74, 0x75, 0x76, 0x77, 0x78, 0x79, 0x7A, 0x83, 0x84, 0x85, 0x86, 0x87, 0x88, 0x89,
    0x8A, 0x92, 0x93, 0x94, 0x95, 0x96, 0x97, 0x98, 0x99, 0x9A, 0xA2, 0xA3, 0xA4, 0xA5, 0xA6, 0xA7,
    0xA8, 0xA9, 0xAA, 0xB2, 0xB3, 0xB4, 0xB5, 0xB6, 0xB7, 0xB8, 0xB9, 0xBA, 0xC2, 0xC3, 0xC4, 0xC5,
    0xC6, 0xC7, 0xC8, 0xC9, 0xCA, 0xD2, 0xD3, 0xD4, 0xD5, 0xD6, 0xD7, 0xD8, 0xD9, 0xDA, 0xE1, 0xE2,
    0xE3, 0xE4, 0xE5, 0xE6, 0xE7, 0xE8, 0xE9, 0xEA, 0xF1, 0xF2, 0xF3, 0xF4, 0xF5, 0xF6, 0xF7, 0xF8,
    0xF9, 0xFA,
];
/// Table K.6: chroma AC code lengths.
pub(super) static CHROMA_AC_CODE_LENGTHS: [u8; 16] = [
    0x00, 0x02, 0x01, 0x02, 0x04, 0x04, 0x03, 0x04, 0x07, 0x05, 0x04, 0x04, 0x00, 0x01, 0x02, 0x77,
];
pub(super) static CHROMA_AC_VALUES: [u8; 162] = [
    0x00, 0x01, 0x02, 0x03, 0x11, 0x04, 0x05, 0x21, 0x31, 0x06, 0x12, 0x41, 0x51, 0x07, 0x61, 0x71,
    0x13, 0x22, 0x32, 0x81, 0x08, 0x14, 0x42, 0x91, 0xA1, 0xB1, 0xC1, 0x09, 0x23, 0x33, 0x52, 0xF0,
    0x15, 0x62, 0x72, 0xD1, 0x0A, 0x16, 0x24, 0x34, 0xE1, 0x25, 0xF1, 0x17, 0x18, 0x19, 0x1A, 0x26,
    0x27, 0x28, 0x29, 0x2A, 0x35, 0x36, 0x37, 0x38, 0x39, 0x3A, 0x43, 0x44, 0x45, 0x46, 0x47, 0x48,
    0x49, 0x4A, 0x53, 0x54, 0x55, 0x56, 0x57, 0x58, 0x59, 0x5A, 0x63, 0x64, 0x65, 0x66, 0x67, 0x68,
    0x69, 0x6A, 0x73, 0x74, 0x75, 0x76, 0x77, 0x78, 0x79, 0x7A, 0x82, 0x83, 0x84, 0x85, 0x86, 0x87,
    0x88, 0x89, 0x8A, 0x92, 0x93, 0x94, 0x95, 0x96, 0x97, 0x98, 0x99, 0x9A, 0xA2, 0xA3, 0xA4, 0xA5,
    0xA6, 0xA7, 0xA8, 0xA9, 0xAA, 0xB2, 0xB3, 0xB4, 0xB5, 0xB6, 0xB7, 0xB8, 0xB9, 0xBA, 0xC2, 0xC3,
    0xC4, 0xC5, 0xC6, 0xC7, 0xC8, 0xC9, 0xCA, 0xD2, 0xD3, 0xD4, 0xD5, 0xD6, 0xD7, 0xD8, 0xD9, 0xDA,
    0xE2, 0xE3, 0xE4, 0xE5, 0xE6, 0xE7, 0xE8, 0xE9, 0xEA, 0xF2, 0xF3, 0xF4, 0xF5, 0xF6, 0xF7, 0xF8,
    0xF9, 0xFA,
];

const fn derive_codes_and_sizes(bits: &[u8; 16]) -> ([u8; 256], [u16; 256]) {
    let mut huffsize = [0u8; 256];
    let mut huffcode = [0u16; 256];
    let mut k = 0;
    let mut i = 0;
    while i < 16 {
        let mut j = 0;
        while j < bits[i as usize] {
            huffsize[k] = i + 1;
            k += 1;
            j += 1;
        }
        i += 1;
    }
    huffsize[k] = 0;
    k = 0;
    let mut code = 0u16;
    let mut size = huffsize[0];
    while huffsize[k] != 0 {
        huffcode[k] = code;
        code += 1;
        k += 1;
        if huffsize[k] == size {
            continue;
        }
        let diff = huffsize[k].wrapping_sub(size);
        code = if diff < 16 { code << diff as usize } else { 0 };
        size = size.wrapping_add(diff);
    }
    (huffsize, huffcode)
}

const fn build_huff_lut_const(bits: &[u8; 16], huffval: &[u8]) -> [(u8, u16); 256] {
    let mut lut = [(17u8, 0u16); 256];
    let (huffsize, huffcode) = derive_codes_and_sizes(bits);
    let mut i = 0;
    while i < huffval.len() {
        lut[huffval[i] as usize] = (huffsize[i], huffcode[i]);
        i += 1;
    }
    lut
}

pub(super) const LUMA_DC_LUT: [(u8, u16); 256] =
    build_huff_lut_const(&LUMA_DC_CODE_LENGTHS, &LUMA_DC_VALUES);
pub(super) const CHROMA_DC_LUT: [(u8, u16); 256] =
    build_huff_lut_const(&CHROMA_DC_CODE_LENGTHS, &CHROMA_DC_VALUES);
pub(super) const LUMA_AC_LUT: [(u8, u16); 256] =
    build_huff_lut_const(&LUMA_AC_CODE_LENGTHS, &LUMA_AC_VALUES);
pub(super) const CHROMA_AC_LUT: [(u8, u16); 256] =
    build_huff_lut_const(&CHROMA_AC_CODE_LENGTHS, &CHROMA_AC_VALUES);

/// The scaled luma and chroma quantization tables for `quality`, as `image`
/// derives them with the libjpeg algorithm.
pub(super) fn quant_tables(quality: u8) -> ([u8; 64], [u8; 64]) {
    let scale = u32::from(quality.clamp(1, 100));
    let scale = if scale < 50 {
        5000 / scale
    } else {
        200 - scale * 2
    };
    let scale_table = |t: [u8; 64]| {
        t.map(|v| ((u32::from(v) * scale + 50) / 100).clamp(1, u32::from(u8::MAX)) as u8)
    };
    (scale_table(STD_LUMA_QTABLE), scale_table(STD_CHROMA_QTABLE))
}

/// Append a JPEG segment (`FF marker`, big-endian length, payload).
pub(super) fn segment(out: &mut Vec<u8>, marker: u8, payload: &[u8]) {
    let len = payload.len() + 2;
    debug_assert!(len <= u16::MAX as usize);
    out.extend_from_slice(&[0xFF, marker, (len >> 8) as u8, len as u8]);
    out.extend_from_slice(payload);
}

/// Append a DHT segment.
pub(super) fn huffman_segment(
    out: &mut Vec<u8>,
    class: u8,
    destination: u8,
    numcodes: &[u8; 16],
    values: &[u8],
) {
    let mut payload = Vec::with_capacity(1 + 16 + values.len());
    payload.push((class << 4) | destination);
    payload.extend_from_slice(numcodes);
    payload.extend_from_slice(values);
    segment(out, 0xC4, &payload);
}

/// Append a DQT segment for one table.
pub(super) fn quant_segment(out: &mut Vec<u8>, id: u8, table: &[u8; 64]) {
    let mut payload = [0u8; 65];
    payload[0] = id;
    for (i, &k) in UNZIGZAG.iter().enumerate() {
        payload[i + 1] = table[k as usize];
    }
    segment(out, 0xDB, &payload);
}

/// Append the SOF0 segment; `components` are `(id, sampling, quant table)`.
pub(super) fn frame_header(
    out: &mut Vec<u8>,
    width: u16,
    height: u16,
    components: &[(u8, u8, u8)],
) {
    let mut payload = Vec::with_capacity(6 + components.len() * 3);
    payload.push(8);
    payload.extend_from_slice(&height.to_be_bytes());
    payload.extend_from_slice(&width.to_be_bytes());
    payload.push(components.len() as u8);
    for &(id, hv, tq) in components {
        payload.extend_from_slice(&[id, hv, tq]);
    }
    segment(out, 0xC0, &payload);
}

/// Append the SOS segment; `components` are `(id, dc/ac table selector)`.
pub(super) fn scan_header(out: &mut Vec<u8>, components: &[(u8, u8)]) {
    let mut payload = Vec::with_capacity(4 + components.len() * 2);
    payload.push(components.len() as u8);
    for &(id, tables) in components {
        payload.extend_from_slice(&[id, tables]);
    }
    payload.extend_from_slice(&[0, 63, 0]);
    segment(out, 0xDA, &payload);
}
