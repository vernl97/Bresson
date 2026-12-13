use super::*;
use image::ImageEncoder;

fn jpeg(w: u32, h: u32, ct: image::ExtendedColorType, data: &[u8]) -> Vec<u8> {
    let mut v = Vec::new();
    let mut enc = image::codecs::jpeg::JpegEncoder::new_with_quality(&mut v, 90);
    enc.set_icc_profile(vec![0; 64]).unwrap();
    enc.write_image(data, w, h, ct).unwrap();
    v
}

fn find(hay: &[u8], needle: &[u8]) -> Option<usize> {
    hay.windows(needle.len()).position(|w| w == needle)
}

#[test]
fn flat_gain_writes_no_map() {
    assert!(encode_gain_map(&[1.0; 64], 8, 8).is_none());
}

#[test]
fn gain_map_is_quarter_size_log2() {
    let mut g = vec![1.0f32; 10 * 6];
    g[9] = 4.0; // top right block: one pixel at +2 stops
    let (q, w, h, m) = encode_gain_map(&g, 10, 6).unwrap();
    assert_eq!((w, h), (3, 2));
    assert!((m.max_log2 - 2.0 / 8.0).abs() < 1e-6, "{m:?}"); // averaged over 2×4
    assert_eq!(q, vec![0, 0, 255, 0, 0, 0]);
}

/// The gain map straight from the negative — dodge & burn included —
/// matches the one taken from `Renderer::hdr_gain` and its buffer.
#[test]
fn negative_gain_map_matches_the_gain_buffer() {
    use crate::engine::curve::{ChannelLevels, CurveLut, Levels};
    use crate::engine::pipeline::{Negative, Renderer};
    use crate::engine::settings::{OutputSpace, Settings};

    let s = Settings::default();
    let levels: Levels = [ChannelLevels {
        lo: 0.10,
        hi: 2.60,
        mid: 1.35,
        bow: 0.0,
    }; 3];
    let lut = CurveLut::new(&levels, &s);
    let (w, h) = (37, 23);
    let n = w * h;
    // A density ramp over the whole negative plus a print-time wave.
    let data: Vec<[f32; 3]> = (0..n)
        .map(|i| {
            let d = 0.05 + 2.9 * i as f32 / (n - 1) as f32;
            [d, d * 0.95, d * 1.05]
        })
        .collect();
    let local: Vec<f32> = (0..n)
        .map(|i| (i % w) as f32 / w as f32 * 1.5 - 0.5)
        .collect();
    let mut neg = Negative::new(w, h, data);
    neg.local = Some(local);

    let r = Renderer::new(&s, Some(&levels), OutputSpace::Srgb);
    let gain = r.hdr_gain(&neg).expect("a converted print has HDR");
    let old = encode_gain_map(&gain, w, h).expect("the lamp has gain");
    let new = encode_gain_map_from_negative(&neg, &lut, true).expect("gain from the negative");
    assert_eq!((old.1, old.2), (new.1, new.2));
    assert!(
        (old.3.max_log2 - new.3.max_log2).abs() < 1e-4,
        "range {:?} vs {:?}",
        old.3,
        new.3
    );
    let diff = old
        .0
        .iter()
        .zip(&new.0)
        .map(|(a, b)| a.abs_diff(*b))
        .max()
        .unwrap_or(0);
    assert!(diff <= 1, "gain maps differ by {diff} code values");

    // Without the local flag the map ignores the dodge & burn map.
    let no_local = r.clone().without_local();
    let reference = encode_gain_map(&no_local.hdr_gain(&neg).unwrap(), w, h).unwrap();
    let plain = encode_gain_map_from_negative(&neg, &lut, false).expect("gain from the negative");
    let diff = reference
        .0
        .iter()
        .zip(&plain.0)
        .map(|(a, b)| a.abs_diff(*b))
        .max()
        .unwrap_or(0);
    assert!(diff <= 1, "gain maps differ by {diff} code values");
    assert_ne!(plain.0, new.0, "dodge & burn moves the gain");
}

/// The assembled file is the SDR JPEG with metadata, and its MPF index
/// leads to a gain map that decodes at the stored size.
#[test]
fn assembled_file_parses_back() {
    let sdr: Vec<u8> = (0..32 * 16 * 3).map(|i| (i % 251) as u8).collect();
    let primary = jpeg(32, 16, image::ExtendedColorType::Rgb8, &sdr);
    let gain = jpeg(8, 4, image::ExtendedColorType::L8, &[128; 32]);
    let meta = GainMeta { max_log2: 1.5 };
    let file = assemble(&primary, &gain, meta);

    let tiff = find(&file, b"MPF\0").unwrap() + 4;
    let at = |i: usize| u32::from_be_bytes(file[i..i + 4].try_into().unwrap()) as usize;
    let entries = tiff + 50;
    let (primary_len, gain_len, gain_off) = (at(entries + 4), at(entries + 20), at(entries + 24));
    assert_eq!(at(entries + 8), 0);
    assert_eq!(primary_len + gain_len, file.len());
    assert_eq!(tiff + gain_off, primary_len);
    assert_eq!(&file[primary_len..primary_len + 2], &[0xFF, 0xD8]);

    let a = image::load_from_memory(&file[..primary_len]).unwrap();
    assert_eq!((a.width(), a.height()), (32, 16));
    let b = image::load_from_memory(&file[primary_len..]).unwrap();
    assert_eq!((b.width(), b.height()), (8, 4));

    // The SDR image decodes exactly as it did without the gain map.
    let plain = image::load_from_memory(&primary).unwrap().to_rgb8();
    assert_eq!(a.to_rgb8().as_raw(), plain.as_raw());

    let head = String::from_utf8_lossy(&file[..primary_len]);
    assert!(head.contains(&format!("Item:Length=\"{gain_len}\"")));
    let tail = String::from_utf8_lossy(&file[primary_len..]);
    assert!(tail.contains("hdrgm:GainMapMax=\"1.500000\""));
    assert!(tail.contains("hdrgm:HDRCapacityMax=\"1.500000\""));
    let iso = primary_len + find(&file[primary_len..], ISO_NS).unwrap() + ISO_NS.len();
    assert_eq!(&file[iso..iso + 5], &[0, 0, 0, 0, 0x40]);
    assert_eq!((at(iso + 13), at(iso + 17)), (1_500_000, DENOM as usize)); // alternate headroom
}
