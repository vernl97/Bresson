//! CPU reference render used by Metal-vs-CPU parity checks.

use super::super::guard::guard_mut;
use super::super::{FfiHandle, NlpRgbImageView, fill_rgb, out_ref, source_for};
use crate::engine::pipeline::{self, Renderer};
use crate::engine::settings::OutputSpace;
use crate::session::types::RenderedImage;

/// Render frame `index` with the CPU [`Renderer`] (no sharpening) into an
/// RGB8 registry image named by `out`, for Metal-vs-CPU parity checks.
/// # Safety
/// `h`/`out` must be null or valid/live.
#[unsafe(no_mangle)]
#[rustfmt::skip]
pub unsafe extern "C" fn nlp_render_cpu_reference_rgb(h: *mut FfiHandle, index: usize, out: *mut NlpRgbImageView) -> bool {
    let run = |handle: &mut FfiHandle| -> Option<()> {
        let frame = handle.session.frames.get(index)?;
        let settings = frame.sc.settings.clone();
        let (an, roll) = (frame.sc.analysis.as_ref(), frame.sc.roll.as_ref());
        let levels = pipeline::levels_for(&settings, an, roll);
        let neg = match handle.preview.neg.as_ref() {
            Some(neg) => neg.clone(),
            None => {
                let src = source_for(&handle.session, Some(index))?;
                pipeline::prepare_negative(&src, &settings, handle.session.frames[index].base_for(&src))
            }
        };
        let (w, h) = (neg.width, neg.height);
        let r = Renderer::new(&settings, levels.as_ref(), OutputSpace::Srgb).with_megapixels((w * h) as f32 / 1e6);
        let px = r.render(&neg, 0.0);
        let img = RenderedImage::from_linear_rgb(&px, w, h);
        let id = handle.session.images.insert_rgb(img);
        let img = handle.session.images.get_rgb(id)?;
        fill_rgb(unsafe { out_ref(out) }?, &img);
        Some(())
    };
    unsafe { guard_mut(h, || false, |handle| run(handle).is_some()) }
}
