//! Editor preview updates and the borrowed GPU/CPU image views. Extern
//! signatures are long and stable; they stay on one line under
//! `rustfmt::skip` instead of the formatter's vertical parameter lists.

mod readout;
mod render;
mod update;
mod views;

pub(crate) use views::{fill_gpu_view, gpu_view};

pub use readout::{nlp_readout, nlp_readout_json};
pub use render::nlp_render_cpu_reference_rgb;
pub use update::{nlp_invalidate_preview, nlp_update_preview_json};
pub use views::{
    nlp_get_gpu_local, nlp_get_gpu_neg, nlp_get_gpu_view, nlp_get_image_rgb, nlp_get_image_rgba,
    nlp_release_image,
};
