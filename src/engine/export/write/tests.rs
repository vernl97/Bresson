use super::*;

/// The scalar form the export stores, the reference a sample must match.
fn reference(v: f32, scale: f32) -> u32 {
    (v.clamp(0.0, 1.0) * scale).round() as u32
}

/// Every value a tie could land on (each half-way boundary of both widths),
/// the specials (clamping, NaN, infinities, `-0.0`) and a deterministic
/// sweep of the whole bit space, subnormals and huge magnitudes included.
fn boundary_values() -> Vec<f32> {
    let mut v: Vec<f32> = (0..=u16::MAX as u32)
        .map(|k| (k as f32 + 0.5) / 65535.0)
        .collect();
    v.extend((0..=u8::MAX as u32).map(|k| (k as f32 + 0.5) / 255.0));
    v.extend([
        f32::NAN,
        -f32::NAN,
        -0.0,
        0.0,
        -1.0,
        1.0,
        2.0,
        f32::INFINITY,
        f32::NEG_INFINITY,
        f32::MIN_POSITIVE,
        f32::MIN,
        f32::MAX,
        0.5 / 255.0,
        1.5 / 255.0,
    ]);
    let mut s = 0x243f_6a88_85a3_08d3u64;
    for _ in 0..100_000 {
        s ^= s << 13;
        s ^= s >> 7;
        s ^= s << 17;
        v.push(f32::from_bits((s >> 32) as u32));
    }
    v
}

/// `vals` packed into pixels, the odd tail padded with a mid grey.
fn pixels(vals: &[f32]) -> Vec<[f32; 3]> {
    vals.chunks(3)
        .map(|c| [c[0], *c.get(1).unwrap_or(&0.5), *c.get(2).unwrap_or(&0.5)])
        .collect()
}

/// The vector paths give the scalar reference's sample for every float.
#[test]
fn quantization_is_bit_exact() {
    let px = pixels(&boundary_values());
    let mut wide = vec![0u16; px.len() * CHANNELS];
    let mut narrow = vec![0u8; px.len() * CHANNELS];
    quantize_u16_slice(&px, &mut wide);
    quantize_u8_slice(&px, &mut narrow);
    for (i, p) in px.iter().enumerate() {
        for (c, &v) in p.iter().enumerate() {
            let at = i * CHANNELS + c;
            assert_eq!(
                u32::from(wide[at]),
                reference(v, 65535.0),
                "16-bit sample of {v:e} ({:#010x})",
                v.to_bits()
            );
            assert_eq!(
                u32::from(narrow[at]),
                reference(v, 255.0),
                "8-bit sample of {v:e} ({:#010x})",
                v.to_bits()
            );
        }
    }
}

/// Every length of the vector tail (0..=36 samples, all remainders of the
/// 8- and 16-wide loops) matches the reference.
#[test]
fn quantization_tails_match_the_reference() {
    for len in 0..=36usize {
        let px = pixels(
            &(0..len)
                .map(|i| (i as u32 * 1817 + 7) as f32 / 65535.0)
                .collect::<Vec<_>>(),
        );
        let mut wide = vec![0u16; px.len() * CHANNELS];
        let mut narrow = vec![0u8; px.len() * CHANNELS];
        quantize_u16_slice(&px, &mut wide);
        quantize_u8_slice(&px, &mut narrow);
        let flat: Vec<f32> = px.iter().flatten().copied().collect();
        for (&v, (&a, &b)) in flat.iter().zip(wide.iter().zip(&narrow)) {
            assert_eq!(u32::from(a), reference(v, 65535.0), "{len}: {v}");
            assert_eq!(u32::from(b), reference(v, 255.0), "{len}: {v}");
        }
    }
}
