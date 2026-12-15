//! Grain-aware sharpening: the fine and wide detail bands whose local RGB
//! correlation separates edges from uncorrelated film grain.

mod banded;
mod combine;
mod split;

pub(super) use banded::sharpen_banded;
use combine::Combine;
use split::split_row;

use super::kernel::Kernel;
use crate::engine::presets::SharpenDef;

/// Rows of sharpening scratch the banded passes aim for, in bytes (the six
/// blurred covariances). Small enough that a band's working set stays near a
/// laptop's L2 cache; measured fastest of 2, 4 and 8 MB on an M3.
pub(super) const BAND_BYTES: usize = 8 << 20;
/// Fewest rows in a sharpening band.
pub(super) const BAND_MIN: usize = 16;
/// Most rows in a sharpening band.
pub(super) const BAND_MAX: usize = 256;

/// Grain-aware sharpening on encoded output pixels, after the Frontier's
/// Hyper Sharpness (Fuji, US 6,445,831 / US 5,739,922). Detail is split
/// into a fine band (edges, at the radius) and a middle band (two to three
/// times coarser, where film grain sits). An edge shows in all three
/// channels at once; grain does not, because each dye layer has its own
/// grain. So the local red-green-blue correlation of the bands says how
/// much of a pixel's detail is edge: edges are sharpened (luminance, like
/// an unsharp mask), grain-only areas get their middle band softened a
/// little instead. `scale` < 1 shrinks the radius for downscaled previews.
pub fn sharpen(data: &mut [[f32; 3]], w: usize, h: usize, def: SharpenDef, scale: f32) {
    let radius = def.radius * scale;
    if radius < 0.35 || w == 0 || h == 0 {
        return;
    }
    let fine_k = Kernel::new(radius).unwrap_or_else(Kernel::identity);
    let wide_k = Kernel::new(radius * GRAIN_SCALE).unwrap_or_else(Kernel::identity);
    // The wide band's blur and the covariance window share a sigma, so its
    // reach is also the halo every stage needs.
    let reach = wide_k.r.max(0) as usize;
    let band = (BAND_BYTES / (24 * w))
        .min(BAND_MAX)
        .max(BAND_MIN.max(4 * reach + 16))
        .min(h);
    sharpen_banded(data, w, h, def, &fine_k, &wide_k, band);
}

/// The grain band's blur, in multiples of the sharpening radius.
pub(super) const GRAIN_SCALE: f32 = 2.5;
/// Share of the grain band taken out where there is no edge.
pub(super) const GRAIN_DAMP: f32 = 0.25;
