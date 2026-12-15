//! EXIF metadata for exported copies: the TIFF/Exif IFD writer used by
//! TIFF and JPEG exports.

use super::*;

pub(super) enum Val {
    Ascii(String),
    Short(u16),
    Long(u32),
    Rational(u32, u32),
    Undefined(Vec<u8>),
}

impl Val {
    fn kind_count_bytes(&self) -> (u16, u32, Vec<u8>) {
        match self {
            Val::Ascii(s) => {
                let mut b = s.as_bytes().to_vec();
                b.push(0);
                (2, b.len() as u32, b)
            }
            Val::Short(v) => (3, 1, v.to_le_bytes().to_vec()),
            Val::Long(v) => (4, 1, v.to_le_bytes().to_vec()),
            Val::Rational(n, d) => (5, 1, [n.to_le_bytes(), d.to_le_bytes()].concat()),
            Val::Undefined(b) => (7, b.len() as u32, b.clone()),
        }
    }
}

/// Serialise an IFD at `offset`; returns bytes (IFD + its out-of-line data).
pub(super) fn ifd(entries: &[(u16, Val)], offset: u32) -> Vec<u8> {
    let n = entries.len();
    let header_len = 2 + n * 12 + 4;
    let mut out = (n as u16).to_le_bytes().to_vec();
    let mut extra = Vec::new();
    for (tag, v) in entries {
        let (kind, count, bytes) = v.kind_count_bytes();
        out.extend_from_slice(&tag.to_le_bytes());
        out.extend_from_slice(&kind.to_le_bytes());
        out.extend_from_slice(&count.to_le_bytes());
        if bytes.len() <= 4 {
            let mut b = bytes;
            b.resize(4, 0);
            out.extend_from_slice(&b);
        } else {
            let off = offset + header_len as u32 + extra.len() as u32;
            out.extend_from_slice(&off.to_le_bytes());
            extra.extend_from_slice(&bytes);
            if extra.len() % 2 == 1 {
                extra.push(0);
            }
        }
    }
    out.extend_from_slice(&0u32.to_le_bytes());
    out.extend_from_slice(&extra);
    out
}

pub(super) fn parse_rational(s: &str) -> Option<(u32, u32)> {
    let s = s
        .trim()
        .trim_start_matches(['f', 'F', '/'])
        .trim_end_matches(['s', '"'])
        .trim();
    if s.is_empty() {
        return None;
    }
    if let Some((a, b)) = s.split_once('/') {
        let (a, b) = (a.trim().parse::<f64>().ok()?, b.trim().parse::<f64>().ok()?);
        if b <= 0.0 {
            return None;
        }
        return Some(((a * 1000.0).round() as u32, (b * 1000.0).round() as u32));
    }
    let v: f64 = s.parse().ok()?;
    Some(((v * 1000.0).round() as u32, 1000))
}

/// TIFF-structured EXIF block (without the "Exif\0\0" prefix).
pub(super) fn build_exif(meta: &FilmMetadata) -> Vec<u8> {
    let mut ifd0: Vec<(u16, Val)> = Vec::new();
    let desc = description(meta);
    if !desc.is_empty() {
        ifd0.push((0x010E, Val::Ascii(desc)));
    }
    if !meta.camera_make.is_empty() {
        ifd0.push((0x010F, Val::Ascii(meta.camera_make.clone())));
    }
    if !meta.camera_model.is_empty() {
        ifd0.push((0x0110, Val::Ascii(meta.camera_model.clone())));
    }
    ifd0.push((0x0131, Val::Ascii(SOFTWARE.into())));
    let mut exif: Vec<(u16, Val)> = Vec::new();
    if let Some((n, d)) = parse_rational(&meta.shutter_speed) {
        exif.push((0x829A, Val::Rational(n, d)));
    }
    if let Some((n, d)) = parse_rational(&meta.aperture) {
        exif.push((0x829D, Val::Rational(n, d)));
    }
    if let Ok(iso) = meta.film_iso.trim().parse::<u16>() {
        exif.push((0x8827, Val::Short(iso)));
    }
    if !meta.film_stock.is_empty() {
        let mut b = b"ASCII\0\0\0".to_vec();
        b.extend_from_slice(meta.film_stock.as_bytes());
        exif.push((0x9286, Val::Undefined(b)));
    }
    if !meta.lens.is_empty() {
        exif.push((0xA434, Val::Ascii(meta.lens.clone())));
    }
    let has_exif = !exif.is_empty();
    if has_exif {
        ifd0.push((0x8769, Val::Long(0))); // patched below
    }
    // Layout: header(8) + IFD0 + Exif IFD.
    let mut first = ifd(&ifd0, 8);
    let mut out = b"II*\0".to_vec();
    out.extend_from_slice(&8u32.to_le_bytes());
    if has_exif {
        let exif_off = 8 + first.len() as u32;
        // 0x8769 is the last entry and its Long value is inline: patch it in
        // place instead of serialising IFD0 a second time.
        let n = ifd0.len();
        let val_at = 2 + (n - 1) * 12 + 8;
        first[val_at..val_at + 4].copy_from_slice(&exif_off.to_le_bytes());
        out.extend_from_slice(&first);
        out.extend_from_slice(&ifd(&exif, exif_off));
        return out;
    }
    out.extend_from_slice(&first);
    out
}
