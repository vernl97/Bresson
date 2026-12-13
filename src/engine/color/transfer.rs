//! Transfer curves (sRGB, Adobe RGB, ProPhoto) and their lookup tables.

// ---- Transfer functions ------------------------------------------------------

#[inline]
pub fn srgb_encode(v: f32) -> f32 {
    if v <= 0.003_130_8 {
        12.92 * v.max(0.0)
    } else {
        1.055 * v.powf(1.0 / 2.4) - 0.055
    }
}

#[inline]
pub fn srgb_decode(v: f32) -> f32 {
    if v <= 0.040_45 {
        v / 12.92
    } else {
        ((v + 0.055) / 1.055).powf(2.4)
    }
}

pub const ADOBE_GAMMA: f32 = 563.0 / 256.0;

#[inline]
pub fn prophoto_encode(v: f32) -> f32 {
    if v < 1.0 / 512.0 {
        16.0 * v.max(0.0)
    } else {
        v.powf(1.0 / 1.8)
    }
}

/// Entries in [`EncodeLut`]'s table.
const ENCODE_N: usize = 16384;
/// Entries in [`LinearZeroLut`]'s table: 16 KB, small enough to stay in L1d.
const LINEAR_N: usize = 4096;

/// Fast encoder via lookup table (input is linear 0..=1, clamped). The
/// first interval is computed exactly: pure power encodings are vertical
/// at 0, where interpolating would lift the deepest shadows. The table is a
/// fixed-size array, so the lookup reloads no slice length and checks no
/// bounds.
#[derive(Clone)]
pub struct EncodeLut {
    /// `f(i / N)` for `i` in `0..=N`.
    table: Box<[f32; ENCODE_N + 1]>,
    f: fn(f32) -> f32,
}

impl EncodeLut {
    const N: usize = ENCODE_N;

    pub fn new(f: fn(f32) -> f32) -> Self {
        let table: Box<[f32; Self::N + 1]> =
            Box::new(std::array::from_fn(|i| f(i as f32 / Self::N as f32)));
        Self { table, f }
    }

    #[inline]
    pub fn get(&self, v: f32) -> f32 {
        let x = v.clamp(0.0, 1.0) * Self::N as f32;
        let i = x as usize;
        if i == 0 {
            return (self.f)(v.max(0.0));
        }
        if i >= Self::N {
            return self.table[Self::N];
        }
        let t = x - i as f32;
        self.table[i] + (self.table[i + 1] - self.table[i]) * t
    }
}

/// Fast encoder for transfer curves that are linear on the first table
/// interval ([`srgb_encode`], [`srgb_decode`], [`prophoto_encode`]): no
/// branch and no function pointer at 0, and a 16 KB table that stays in L1d
/// instead of thrashing it. The interpolation at the top interval ends on
/// the last entry exactly, so 1.0 maps to `f(1.0)`.
#[derive(Clone)]
pub struct LinearZeroLut {
    /// `f(i / N)` for `i` in `0..=N`.
    table: Box<[f32; LINEAR_N + 1]>,
}

impl LinearZeroLut {
    /// Entries of the table, as its top index.
    pub const N: usize = LINEAR_N;

    pub fn new(f: fn(f32) -> f32) -> Self {
        let table: Box<[f32; Self::N + 1]> =
            Box::new(std::array::from_fn(|i| f(i as f32 / Self::N as f32)));
        Self { table }
    }

    /// `f` of `v` (clamped to 0..=1, NaN as 0) by linear interpolation
    /// between the table's entries. Branchless: the index stops at the last
    /// interval, where the weight is 1.
    #[inline(always)]
    pub fn get(&self, v: f32) -> f32 {
        // `max`/`min` rather than `clamp`: a NaN reads as 0 (the first
        // entry), as the exact first interval of `EncodeLut` does, where
        // `clamp` would pass the NaN through.
        let x = f32::max(v, 0.0).min(1.0) * Self::N as f32;
        let i = (x as usize).min(Self::N - 1);
        self.table[i] + (self.table[i + 1] - self.table[i]) * (x - i as f32)
    }
}

pub fn srgb_decode_lut() -> &'static EncodeLut {
    use std::sync::OnceLock;
    static L: OnceLock<EncodeLut> = OnceLock::new();
    L.get_or_init(|| EncodeLut::new(srgb_decode))
}

/// [`srgb_decode`] as a branchless table that stays in L1d, for decoding
/// whole frames.
pub fn srgb_decode_fast_lut() -> &'static LinearZeroLut {
    use std::sync::OnceLock;
    static L: OnceLock<LinearZeroLut> = OnceLock::new();
    L.get_or_init(|| LinearZeroLut::new(srgb_decode))
}

/// [`srgb_encode`] as a branchless table that stays in L1d.
pub fn srgb_encode_fast_lut() -> &'static LinearZeroLut {
    use std::sync::OnceLock;
    static L: OnceLock<LinearZeroLut> = OnceLock::new();
    L.get_or_init(|| LinearZeroLut::new(srgb_encode))
}

/// [`prophoto_encode`] as a branchless table that stays in L1d.
pub fn prophoto_encode_fast_lut() -> &'static LinearZeroLut {
    use std::sync::OnceLock;
    static L: OnceLock<LinearZeroLut> = OnceLock::new();
    L.get_or_init(|| LinearZeroLut::new(prophoto_encode))
}

/// Adobe RGB's encoder (a pure power, vertical at 0, so it keeps the exact
/// first interval): the same table [`super::output_transform`] bakes, resolved
/// once instead of once per renderer.
pub fn adobe_encode_lut() -> &'static EncodeLut {
    use std::sync::OnceLock;
    static L: OnceLock<EncodeLut> = OnceLock::new();
    L.get_or_init(|| EncodeLut::new(|v| v.max(0.0).powf(1.0 / ADOBE_GAMMA)))
}
