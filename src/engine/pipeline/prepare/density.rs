use std::borrow::Cow;

use rayon::prelude::*;

use super::super::{BASE_LEVEL, DENSITY_WEIGHTS, Negative};
#[cfg(target_arch = "aarch64")]
use super::neon::density4;
use super::{base_multipliers, density_matrix};
use crate::engine::color;
use crate::engine::decode::{self, SourceImage};
use crate::engine::settings::{ImageType, Settings};

// ---- density ---------------------------------------------------------------------

/// Pixels per task in the density passes: a chunk of a few hundred KB stays in
/// cache while it is transformed.
const DENSITY_CHUNK: usize = 4096;

/// [`prepare_density`]'s per-pixel constants, combined once so a pixel needs no
/// matrix lookups and only `log10`s.
pub(super) struct Density {
    /// Camera matrix with the base multipliers folded into its columns.
    pub(super) to_lin: [[f32; 3]; 3],
    /// `log10` of the level the film base is mapped to.
    pub(super) log_level: f32,
    /// Crosstalk correction and calibration, in density.
    pub(super) m: [[f32; 3]; 3],
    /// [`DENSITY_WEIGHTS`] folded through `m`: the monochrome luma row.
    pub(super) mono: [f32; 3],
}

/// One pixel of the density transform. `EDIT` stops at the `log10` (already
/// positive scans keep their own levels) and `MONO` prints it as the weighted
/// luma; both are compile-time, so the common path has no per-pixel branches.
///
/// `log10(level / v)` is `log10(level) - log10(v)`, which trades a division and
/// a `log10` for a subtraction.
#[inline(always)]
fn density1<const EDIT: bool, const MONO: bool>(k: &Density, p: [f32; 3]) -> [f32; 3] {
    let t = color::mul3(&k.to_lin, p);
    let d = [
        k.log_level - t[0].max(1e-5).log10(),
        k.log_level - t[1].max(1e-5).log10(),
        k.log_level - t[2].max(1e-5).log10(),
    ];
    if EDIT {
        d
    } else if MONO {
        let y = k.mono[0] * d[0] + k.mono[1] * d[1] + k.mono[2] * d[2];
        [y, y, y]
    } else {
        color::mul3(&k.m, d)
    }
}

/// [`density1`] over `src` into `dst`, four pixels at a time where NEON is
/// available.
#[inline]
fn density_chunk<const EDIT: bool, const MONO: bool>(
    k: &Density,
    src: &[[f32; 3]],
    dst: &mut [[f32; 3]],
) {
    #[cfg(target_arch = "aarch64")]
    {
        let n = dst.len();
        let (sp, dp) = (src.as_ptr().cast::<f32>(), dst.as_mut_ptr().cast::<f32>());
        let mut i = 0;
        while i + 4 <= n {
            // SAFETY: `i + 4 <= n` pixels are in both slices, so each pointer
            // addresses twelve floats inside its own buffer.
            unsafe { density4::<EDIT, MONO>(k, sp.add(i * 3), dp.add(i * 3)) };
            i += 4;
        }
        for (d, s) in dst[i..].iter_mut().zip(&src[i..]) {
            *d = density1::<EDIT, MONO>(k, *s);
        }
    }
    #[cfg(not(target_arch = "aarch64"))]
    for (d, s) in dst.iter_mut().zip(src) {
        *d = density1::<EDIT, MONO>(k, *s);
    }
}

/// [`density_chunk`] over a buffer that is transformed in place.
#[inline]
fn density_chunk_in_place<const EDIT: bool, const MONO: bool>(k: &Density, data: &mut [[f32; 3]]) {
    #[cfg(target_arch = "aarch64")]
    {
        let n = data.len();
        let p = data.as_mut_ptr().cast::<f32>();
        let mut i = 0;
        while i + 4 <= n {
            // SAFETY: `i + 4 <= n` pixels, so twelve floats are readable and
            // writable; source and destination are the same twelve, and each
            // pixel is loaded before it is stored.
            unsafe { density4::<EDIT, MONO>(k, p.add(i * 3), p.add(i * 3)) };
            i += 4;
        }
        for p in &mut data[i..] {
            *p = density1::<EDIT, MONO>(k, *p);
        }
    }
    #[cfg(not(target_arch = "aarch64"))]
    for p in data {
        *p = density1::<EDIT, MONO>(k, *p);
    }
}

/// The transformed frame: in place when geometry already owns the buffer, and
/// straight out of the borrowed source when it does not.
fn density_transform<const EDIT: bool, const MONO: bool>(
    k: &Density,
    d: Cow<'_, [[f32; 3]]>,
) -> Vec<[f32; 3]> {
    density_transform_impl::<EDIT, MONO, false>(k, d)
}

/// [`density_transform`], optionally undoing the sRGB encode of a linear
/// scan first in the same per-pixel pass (no clone and no extra pass).
fn density_transform_impl<const EDIT: bool, const MONO: bool, const LINEAR: bool>(
    k: &Density,
    d: Cow<'_, [[f32; 3]]>,
) -> Vec<[f32; 3]> {
    match d {
        Cow::Owned(mut data) => {
            data.par_chunks_mut(DENSITY_CHUNK).for_each(|chunk| {
                if LINEAR {
                    for p in chunk.iter_mut() {
                        *p = p.map(color::srgb_encode);
                    }
                }
                density_chunk_in_place::<EDIT, MONO>(k, chunk);
            });
            data
        }
        Cow::Borrowed(src) => {
            let mut data = vec![[0.0f32; 3]; src.len()];
            data.par_chunks_mut(DENSITY_CHUNK)
                .zip(src.par_chunks(DENSITY_CHUNK))
                .for_each(|(dst, src)| {
                    if LINEAR {
                        for (d, s) in dst.iter_mut().zip(src) {
                            *d = s.map(color::srgb_encode);
                        }
                        density_chunk_in_place::<EDIT, MONO>(k, dst);
                    } else {
                        density_chunk::<EDIT, MONO>(k, src, dst);
                    }
                });
            data
        }
    }
}

/// [`prepare_negative`] without the chroma noise reduction.
///
/// The frame is borrowed until something has to write, transformed in place
/// when geometry already copied it, and four pixels are `log10`ed at a time on
/// NEON; the arithmetic matches the scalar form up to float rounding.
pub fn prepare_density(src: &SourceImage, s: &Settings, base: [f32; 3]) -> Negative {
    for (c, &v) in base.iter().enumerate() {
        assert!(
            v.is_finite() && v > 0.0,
            "prepare_density: film base channel {c} must be finite and > 0, got {v:?}"
        );
    }
    let mut buf: Cow<'_, [[f32; 3]]> = Cow::Borrowed(&src.data[..]);
    if let Some(f) = s.flat_field.as_deref().and_then(crate::engine::flat::get) {
        buf = Cow::Owned(f.apply(&buf, src.width, src.height));
    }
    if !s.heal.is_empty() {
        let mut owned = buf.into_owned();
        crate::engine::heal::apply_in_place(&mut owned, src.width, src.height, &s.heal);
        buf = Cow::Owned(owned);
    }
    let (d, w, h) = decode::geometry_cow(
        buf,
        src.width,
        src.height,
        s.rotation,
        s.flip_h,
        s.straighten,
        s.crop,
    );
    // Bitmaps are decoded as sRGB-encoded unless their profile says
    // otherwise; linear (gamma 1.0) scans hold linear values, so undo that
    // decode. Done once, over the frame, so no pixel loop branches on it.
    let linear_scan =
        !src.is_raw && !src.info.icc_trc && s.source == crate::engine::settings::Source::LinearScan;
    let base = if linear_scan {
        base.map(color::srgb_encode)
    } else {
        base
    };
    let edit_only = s.image_type == ImageType::EditOnly;
    // Already positive scans keep their own levels: density is −log10 of
    // the linear value.
    let (mul, level) = if edit_only {
        ([1.0; 3], 1.0)
    } else {
        (base_multipliers(src, s, base), BASE_LEVEL)
    };
    let to_lin = src.to_melissa;
    let to_lin: [[f32; 3]; 3] = std::array::from_fn(|r| {
        [
            to_lin[r][0] * mul[0],
            to_lin[r][1] * mul[1],
            to_lin[r][2] * mul[2],
        ]
    });
    let m = density_matrix(s);
    let yw = DENSITY_WEIGHTS;
    let k = Density {
        to_lin,
        log_level: level.log10(),
        m,
        mono: std::array::from_fn(|c| yw[0] * m[0][c] + yw[1] * m[1][c] + yw[2] * m[2][c]),
    };
    assert!(
        k.log_level.is_finite()
            && k.to_lin
                .iter()
                .flatten()
                .chain(k.m.iter().flatten())
                .chain(k.mono.iter())
                .all(|v| v.is_finite()),
        "prepare_density: folded density transform must be finite, \
         got to_lin {:?}, m {:?}, mono {:?}, log_level {:?}",
        k.to_lin,
        k.m,
        k.mono,
        k.log_level
    );
    let data = match (edit_only, s.is_monochrome(), linear_scan) {
        (true, _, false) => density_transform::<true, false>(&k, d),
        (false, true, false) => density_transform::<false, true>(&k, d),
        (false, false, false) => density_transform::<false, false>(&k, d),
        (true, _, true) => density_transform_impl::<true, false, true>(&k, d),
        (false, true, true) => density_transform_impl::<false, true, true>(&k, d),
        (false, false, true) => density_transform_impl::<false, false, true>(&k, d),
    };
    Negative::new(w, h, data)
}
