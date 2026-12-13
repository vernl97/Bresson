use std::io::Cursor;

use tiff::decoder::Decoder;

use super::*;

const ICC: &[u8] = b"an ICC profile stands here, honestly";
const MAKE: &str = "Leica";
const MODEL: &str = "M6";
const DESC: &str = "Film: Portra 400";

/// A deterministic ramp whose values use the full sample range.
fn samples(w: usize, h: usize, bits: u16) -> Vec<u8> {
    let mask = (1u32 << bits) - 1;
    let mut v = Vec::with_capacity(w * h * 3 * usize::from(bits / 8));
    for i in 0..w * h * 3 {
        let value = (i as u32 * 37 + 11) & mask;
        if bits == 8 {
            v.push(value as u8);
        } else {
            v.extend_from_slice(&(value as u16).to_ne_bytes());
        }
    }
    v
}

/// The same samples as the floats [`write_pixels_file`] takes: every
/// value is exactly one sample of the ramp.
fn pixels(w: usize, h: usize, bits: u16) -> Vec<[f32; 3]> {
    let mask = (1u32 << bits) - 1;
    let v: Vec<f32> = (0..w * h * 3)
        .map(|i| ((i as u32 * 37 + 11) & mask) as f32 / mask as f32)
        .collect();
    v.chunks_exact(3).map(|c| [c[0], c[1], c[2]]).collect()
}

/// The samples quantized to `bits` per channel, as the export stores them.
fn from_pixels(px: &[[f32; 3]], bits: u16) -> Vec<u8> {
    let mask = (1u32 << bits) - 1;
    let mut v = Vec::with_capacity(px.len() * 3 * usize::from(bits / 8));
    for p in px {
        for &s in p {
            let q = (s.clamp(0.0, 1.0) * mask as f32).round() as u32;
            if bits == 8 {
                v.push(q as u8);
            } else {
                v.extend_from_slice(&(q as u16).to_ne_bytes());
            }
        }
    }
    v
}

fn encoded_data(w: usize, h: usize, data: &[u8], bits: u16) -> Vec<u8> {
    let mut out = Cursor::new(Vec::new());
    write(&mut out, w, h, data, bits, ICC, MAKE, MODEL, DESC).unwrap();
    out.into_inner()
}

fn encoded(w: usize, h: usize, bits: u16) -> Vec<u8> {
    encoded_data(w, h, &samples(w, h, bits), bits)
}

fn encoded_pixels(px: &[[f32; 3]], w: usize, h: usize, sixteen: bool) -> Vec<u8> {
    let mut out = Cursor::new(Vec::new());
    write_pixels(&mut out, w, h, px, sixteen, ICC, MAKE, MODEL, DESC).unwrap();
    out.into_inner()
}

fn round_trip(w: usize, h: usize, bits: u16) {
    let data = samples(w, h, bits);
    let bytes = encoded(w, h, bits);
    let mut dec = Decoder::new(Cursor::new(bytes)).unwrap();
    assert_eq!(dec.dimensions().unwrap(), (w as u32, h as u32));

    // The tag set of the former `ImageEncoder` path.
    assert_eq!(dec.get_tag_u32(Tag::ImageWidth).unwrap(), w as u32);
    assert_eq!(dec.get_tag_u32(Tag::ImageLength).unwrap(), h as u32);
    let short = |v: tiff::decoder::ifd::Value| v.into_u16().unwrap();
    assert_eq!(short(dec.get_tag(Tag::Compression).unwrap()), 8);
    assert_eq!(short(dec.get_tag(Tag::Predictor).unwrap()), 1);
    assert_eq!(
        short(dec.get_tag(Tag::PhotometricInterpretation).unwrap()),
        2
    );
    assert_eq!(short(dec.get_tag(Tag::SamplesPerPixel).unwrap()), 3);
    assert_eq!(
        dec.get_tag_u16_vec(Tag::BitsPerSample).unwrap(),
        vec![bits; 3]
    );
    assert_eq!(dec.get_tag_u16_vec(Tag::SampleFormat).unwrap(), vec![1; 3]);
    let rows_per_strip = dec.get_tag_u32(Tag::RowsPerStrip).unwrap() as usize;
    assert!((1..=h).contains(&rows_per_strip));
    let counts = dec.get_tag_u32_vec(Tag::StripByteCounts).unwrap();
    assert_eq!(counts.len(), h.div_ceil(rows_per_strip));

    assert_eq!(dec.get_tag_ascii_string(Tag::Software).unwrap(), SOFTWARE);
    assert_eq!(dec.get_tag_ascii_string(Tag::Make).unwrap(), MAKE);
    assert_eq!(dec.get_tag_ascii_string(Tag::Model).unwrap(), MODEL);
    assert_eq!(
        dec.get_tag_ascii_string(Tag::ImageDescription).unwrap(),
        DESC
    );
    assert_eq!(dec.get_tag_u8_vec(Tag::IccProfile).unwrap(), ICC);

    let image = dec.read_image().unwrap();
    if bits == 8 {
        match image {
            tiff::decoder::DecodingResult::U8(v) => assert_eq!(v, data),
            other => panic!("expected 8-bit samples, got {other:?}"),
        }
    } else {
        let expected: Vec<u16> = data
            .chunks_exact(2)
            .map(|c| u16::from_ne_bytes([c[0], c[1]]))
            .collect();
        match image {
            tiff::decoder::DecodingResult::U16(v) => assert_eq!(v, expected),
            other => panic!("expected 16-bit samples, got {other:?}"),
        }
    }
}

#[test]
fn single_pixel() {
    round_trip(1, 1, 8);
    round_trip(1, 1, 16);
}

#[test]
fn odd_size() {
    round_trip(37, 19, 8);
    round_trip(37, 19, 16);
}

#[test]
fn many_strips() {
    round_trip(300, 200, 8);
    round_trip(300, 200, 16);
}

/// A tall 16-bit image is split into several strips whose streams decode
/// back-to-back to the original samples.
#[test]
fn every_strip_round_trips() {
    let (w, h) = (64, 1000);
    let bytes = encoded(w, h, 16);
    let mut dec = Decoder::new(Cursor::new(bytes)).unwrap();
    let rows_per_strip = dec.get_tag_u32(Tag::RowsPerStrip).unwrap() as usize;
    assert!(h.div_ceil(rows_per_strip) > 1, "expected several strips");
    let expected: Vec<u16> = samples(w, h, 16)
        .chunks_exact(2)
        .map(|c| u16::from_ne_bytes([c[0], c[1]]))
        .collect();
    match dec.read_image().unwrap() {
        tiff::decoder::DecodingResult::U16(v) => assert_eq!(v, expected),
        other => panic!("expected 16-bit samples, got {other:?}"),
    }
}

/// Writing the floats straight into the strips gives the same file as
/// writing an already quantized sample buffer, and the same samples back.
#[test]
fn pixels_match_the_sample_buffer() {
    for (bits, sixteen) in [(8u16, false), (16, true)] {
        let (w, h) = (301, 155);
        let px = pixels(w, h, bits);
        let data = from_pixels(&px, bits);
        assert_eq!(data, samples(w, h, bits), "{bits}-bit samples");

        let from_floats = encoded_pixels(&px, w, h, sixteen);
        assert_eq!(
            from_floats,
            encoded_data(w, h, &data, bits),
            "{bits}-bit file"
        );

        let mut dec = Decoder::new(Cursor::new(from_floats.as_slice())).unwrap();
        let image = dec.read_image().unwrap();
        if sixteen {
            let expected: Vec<u16> = data
                .chunks_exact(2)
                .map(|c| u16::from_ne_bytes([c[0], c[1]]))
                .collect();
            match image {
                tiff::decoder::DecodingResult::U16(v) => assert_eq!(v, expected),
                other => panic!("expected 16-bit samples, got {other:?}"),
            }
        } else {
            match image {
                tiff::decoder::DecodingResult::U8(v) => assert_eq!(v, data),
                other => panic!("expected 8-bit samples, got {other:?}"),
            }
        }
    }
}
