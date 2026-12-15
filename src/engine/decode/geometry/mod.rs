//! Pixel geometry on decoded frames: orientation, quarter turns, fine
//! straightening, cropping, downscaling, and the source↔view coordinate map
//! that mirrors the geometry chain.

mod chain;
mod map;
mod orient;
mod transform;

#[cfg(test)]
mod tests;

pub use chain::geometry;
pub(crate) use chain::geometry_cow;
pub use map::GeometryMap;
pub use orient::{orient_in_place, rotate_flip};
#[cfg(test)]
pub use transform::crop;
pub use transform::{downscale, straighten};
pub(crate) use transform::{downscale_bounds, downscale_size};

/// Side of the cache-tiled transpose blocks (see `remap` in `orient`).
pub(super) const TILE: usize = 32;
