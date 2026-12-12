//! Minimal ICC profile generation for the output spaces.

use super::*;

pub enum Trc {
    Gamma(f64),
    Table(Vec<u16>),
}

fn s15(v: f64) -> [u8; 4] {
    ((v * 65536.0).round() as i32).to_be_bytes()
}

fn tag_xyz(v: [f64; 3]) -> Vec<u8> {
    let mut d = b"XYZ \0\0\0\0".to_vec();
    for c in v {
        d.extend_from_slice(&s15(c));
    }
    d
}

fn tag_curv(t: &Trc) -> Vec<u8> {
    let mut d = b"curv\0\0\0\0".to_vec();
    match t {
        Trc::Gamma(g) => {
            d.extend_from_slice(&1u32.to_be_bytes());
            d.extend_from_slice(&((g * 256.0).round() as u16).to_be_bytes());
        }
        Trc::Table(t) => {
            d.extend_from_slice(&(t.len() as u32).to_be_bytes());
            for v in t {
                d.extend_from_slice(&v.to_be_bytes());
            }
        }
    }
    d
}

fn tag_desc(s: &str) -> Vec<u8> {
    let mut d = b"desc\0\0\0\0".to_vec();
    d.extend_from_slice(&(s.len() as u32 + 1).to_be_bytes());
    d.extend_from_slice(s.as_bytes());
    d.push(0);
    d.extend_from_slice(&[0u8; 8]); // unicode lang + count
    d.extend_from_slice(&[0u8; 3]); // scriptcode code + count
    d.extend_from_slice(&[0u8; 67]);
    d
}

fn tag_text(s: &str) -> Vec<u8> {
    let mut d = b"text\0\0\0\0".to_vec();
    d.extend_from_slice(s.as_bytes());
    d.push(0);
    d
}

fn tag_sf32(m: &Mat3) -> Vec<u8> {
    let mut d = b"sf32\0\0\0\0".to_vec();
    for r in m {
        for v in r {
            d.extend_from_slice(&s15(*v));
        }
    }
    d
}

/// Build a v2 matrix/TRC display profile.
pub fn make_icc(name: &str, p: &Primaries, trc: Trc) -> Vec<u8> {
    let adapt = bradford(p.white, D50);
    let m = mat_mul(&adapt, &rgb_to_xyz(p));
    let col = |i: usize| [m[0][i], m[1][i], m[2][i]];
    let d50 = xy_to_xyz(D50);
    let curv = tag_curv(&trc);
    let tags: Vec<([u8; 4], Vec<u8>)> = vec![
        (*b"desc", tag_desc(name)),
        (*b"cprt", tag_text("No copyright, use freely")),
        (*b"wtpt", tag_xyz([0.9642, 1.0, 0.8249])),
        (*b"chad", tag_sf32(&adapt)),
        (*b"rXYZ", tag_xyz(col(0))),
        (*b"gXYZ", tag_xyz(col(1))),
        (*b"bXYZ", tag_xyz(col(2))),
        (*b"rTRC", curv.clone()),
        (*b"gTRC", curv.clone()),
        (*b"bTRC", curv),
    ];
    let table_len = 4 + 12 * tags.len();
    let mut offset = 128 + table_len;
    let mut table = (tags.len() as u32).to_be_bytes().to_vec();
    let mut data = Vec::new();
    for (sig, body) in &tags {
        while !(offset + data.len()).is_multiple_of(4) {
            data.push(0);
        }
        let off = offset + data.len();
        table.extend_from_slice(sig);
        table.extend_from_slice(&(off as u32).to_be_bytes());
        table.extend_from_slice(&(body.len() as u32).to_be_bytes());
        data.extend_from_slice(body);
    }
    offset = 128 + table.len() + data.len();
    let mut h = Vec::with_capacity(offset);
    h.extend_from_slice(&(offset as u32).to_be_bytes());
    h.extend_from_slice(b"none");
    h.extend_from_slice(&0x0210_0000u32.to_be_bytes());
    h.extend_from_slice(b"mntrRGB XYZ ");
    h.extend_from_slice(&[0x07, 0xEA, 0, 1, 0, 1, 0, 0, 0, 0, 0, 0]); // 2026-01-01
    h.extend_from_slice(b"acspAPPL");
    h.extend_from_slice(&[0u8; 4]); // flags
    h.extend_from_slice(&[0u8; 8]); // manufacturer + model
    h.extend_from_slice(&[0u8; 8]); // attributes
    h.extend_from_slice(&[0u8; 4]); // intent
    for c in d50 {
        h.extend_from_slice(&s15(c));
    }
    h.extend_from_slice(b"none");
    h.resize(128, 0);
    h.extend_from_slice(&table);
    h.extend_from_slice(&data);
    h
}

fn table_trc(f: impl Fn(f64) -> f64) -> Trc {
    // ICC TRC tables map encoded -> linear.
    Trc::Table(
        (0..1024)
            .map(|i| (f(i as f64 / 1023.0).clamp(0.0, 1.0) * 65535.0).round() as u16)
            .collect(),
    )
}

pub fn icc_for(space: super::super::settings::OutputSpace) -> Vec<u8> {
    use super::super::settings::OutputSpace::*;
    match space {
        Srgb => make_icc(
            "sRGB (NLP Studio)",
            &SRGB,
            table_trc(|v| srgb_decode(v as f32) as f64),
        ),
        AdobeRgb => make_icc(
            "Adobe RGB (1998) compatible (NLP Studio)",
            &ADOBE_RGB,
            Trc::Gamma(ADOBE_GAMMA as f64),
        ),
        ProPhoto => make_icc(
            "ProPhoto RGB (NLP Studio)",
            &PROPHOTO,
            table_trc(|v| {
                if v < 16.0 / 512.0 {
                    v / 16.0
                } else {
                    v.powf(1.8)
                }
            }),
        ),
    }
}
