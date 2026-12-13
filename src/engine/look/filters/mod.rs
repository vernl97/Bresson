//! Spatial passes on encoded pixels: the separable Gaussian blur the rest of
//! the engine shares, and the grain-aware sharpening.
//!
//! Both walk the picture in bands of rows. A Gaussian is two passes, so a
//! band computes the horizontal results for just the rows its vertical pass
//! reaches into (the halo is recomputed), and sharpening's blurs read the
//! previous stage's bands directly instead of materialising a full-frame
//! product or channel copy per pass. Both passes walk the picture in strips
//! small enough to stay in L1, four taps at a time, so a strip's running sums
//! are loaded and stored a quarter as often while their sources stream past.
//! The arithmetic, and the order of the sums within each output, is unchanged.

mod gaussian;
mod kernel;
mod sharpen;

#[cfg(test)]
mod tests;

#[cfg(test)]
pub use gaussian::gaussian_blur_1;
pub use gaussian::gaussian_blur_3;
pub use sharpen::sharpen;
