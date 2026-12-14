//! Editor preview updates and the borrowed GPU/CPU image views. Extern
//! signatures are long and stable; they stay on one line under
//! `rustfmt::skip` instead of the formatter's vertical parameter lists.

use std::ffi::c_char;
use std::sync::Arc;

use serde::Deserialize;
use serde_json::json;

use super::{
    FfiHandle, NlpGpuViewData, NlpLocalDataView, NlpNegDataView, NlpRgbImageView, NlpRgbaImageView,
    PreviewRenderKey, clear_slot, fill_rgb, fill_rgba, from_c_str, handle_mut, handle_ref, out_ref,
    replace_rgb, replace_rgba, sample_pixels, source_for, to_c_string_json,
};
use crate::engine::curve::{LUT_DMAX, LUT_DMIN, LUT_SIZE};
use crate::engine::pipeline::{self, Renderer};
use crate::engine::settings::{OutputSpace, Settings};
use crate::session::gpu_data::ViewData;
use crate::session::preview::{ClipView, PreviewRequest, PreviewUpdate};
use crate::session::types::RenderedImage;

#[derive(Deserialize, Default)]
#[serde(default)]
struct UpdateReq {
    index: usize,
    dragging: bool,
    cropping: bool,
    before: bool,
    split: bool,
    clip_shadows: bool,
    clip_highlights: bool,
    gpu: bool,
    override_settings: Option<Settings>,
}

fn gpu_view(h: &FfiHandle, before_slot: bool) -> Option<&ViewData> {
    let p = &h.preview;
    if before_slot {
        p.gpu_before.as_deref()
    } else {
        p.gpu_view.as_deref()
    }
}

/// # Safety
/// `h` must be null or a live handle.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn nlp_invalidate_preview(h: *mut FfiHandle) {
    if let Some(handle) = unsafe { handle_mut(h) } {
        handle.preview.invalidate();
        handle.last_preview_key = None;
    }
}

/// Run one preview update; CPU outputs land in the registry (replaced slots
/// released) and every live output id is named in the JSON reply.
/// # Safety
/// `h` must be null or live; `req_json` null or valid UTF-8.
#[unsafe(no_mangle)]
#[rustfmt::skip]
pub unsafe extern "C" fn nlp_update_preview_json(h: *mut FfiHandle, req_json: *const c_char) -> *mut c_char {
    let run = |handle: &mut FfiHandle| -> Option<*mut c_char> {
        let mut req =
            from_c_str(req_json).and_then(|t| serde_json::from_str::<UpdateReq>(t).ok())?;
        let index = req.index;
        let src = source_for(&handle.session, Some(index))?;
        let s = match req.override_settings.take() {
            Some(o) => o,
            None => handle.session.frames.get(index)?.sc.settings.clone(),
        };
        let clip_view = ClipView {
            shadows: req.clip_shadows,
            highlights: req.clip_highlights,
        };
        let render_key = {
            let frame = &handle.session.frames[index];
            PreviewRenderKey {
                index,
                src_ptr: Arc::as_ptr(&src) as usize,
                settings: s.clone(),
                analysis_base: frame.sc.analysis.as_ref().map(|a| a.base),
                roll_base: frame.sc.roll.as_ref().map(|r| r.base),
                dragging: req.dragging,
                cropping: req.cropping,
                before: req.before,
                split: req.split,
                clip_view,
                gpu: req.gpu,
            }
        };
        if handle.last_preview_key.as_ref() != Some(&render_key) {
            handle.preview.dirty = true;
            handle.last_preview_key = Some(render_key);
        }
        let baseline = (req.before || req.split).then(|| handle.session.baseline_settings(index, &s));
        let upd: PreviewUpdate = {
            let frame = &handle.session.frames[index];
            handle.preview.update(
                PreviewRequest {
                    src: &src,
                    frame,
                    settings: &s,
                    baseline: baseline.as_ref(),
                    dragging: req.dragging,
                    cropping: req.cropping,
                    before: req.before,
                    split: req.split,
                    clip_view,
                    gpu: req.gpu,
                },
                &handle.session.jobs,
            )
        };
        if upd.clear_spot_map && let Some((_, _, _, _, id)) = handle.spot_map.take() {
            handle.session.release_image(id);
        }
        if upd.clear_burn_overlay {
            clear_slot(&mut handle.session, &mut handle.burn_overlay_id);
        }
        if let Some(img) = upd.preview {
            replace_rgb(&mut handle.session, &mut handle.last_cpu_preview_id, img);
        }
        if upd.clear_before {
            clear_slot(&mut handle.session, &mut handle.last_cpu_before_id);
        }
        if let Some(img) = upd.before {
            replace_rgb(&mut handle.session, &mut handle.last_cpu_before_id, img);
        }
        match upd.clip {
            Some(Some(img)) => {
                replace_rgba(&mut handle.session, &mut handle.clip_id, img);
            }
            Some(None) => clear_slot(&mut handle.session, &mut handle.clip_id),
            None => {}
        }
        let p = &handle.preview;
        let value = json!({
            "dirty": p.dirty,
            "gpu_neg_id": p.gpu_neg.as_ref().map(|d| d.id),
            "gpu_view_id": p.gpu_view.as_ref().map(|d| d.id),
            "gpu_before_id": p.gpu_before.as_ref().map(|d| d.id),
            "gpu_local_id": p.gpu_view.as_ref().and_then(|v| v.local.as_ref()).map(|d| d.id),
            "cpu_preview_id": handle.last_cpu_preview_id,
            "cpu_before_id": handle.last_cpu_before_id,
            "clip_id": handle.clip_id,
            "size": p.size,
        });
        Some(to_c_string_json(&value))
    };
    unsafe { handle_mut(h) }.and_then(run).unwrap_or_else(std::ptr::null_mut)
}

/// # Safety
/// `h`/`out` must be null or valid/live; the view borrows the neg.
#[unsafe(no_mangle)]
#[rustfmt::skip]
pub unsafe extern "C" fn nlp_get_gpu_neg(h: *const FfiHandle, out: *mut NlpNegDataView) -> bool {
    let run = |handle: &FfiHandle| -> Option<()> {
        let neg = handle.preview.gpu_neg.as_deref()?;
        let out = unsafe { out_ref(out) }?;
        out.id = neg.id;
        out.width = neg.width;
        out.height = neg.height;
        out.ptr = neg.texels.as_ptr().cast::<f32>();
        out.len = neg.texels.len() * 4;
        Some(())
    };
    unsafe { handle_ref(h) }.and_then(run).is_some()
}

/// # Safety
/// `h`/`out` must be null or valid/live; the view borrows a GPU view.
#[unsafe(no_mangle)]
#[rustfmt::skip]
pub unsafe extern "C" fn nlp_get_gpu_view(h: *const FfiHandle, before_slot: bool, out: *mut NlpGpuViewData) -> bool {
    let run = |handle: &FfiHandle| -> Option<()> {
        let view = gpu_view(handle, before_slot)?;
        let out = unsafe { out_ref(out) }?;
        out.id = view.id;
        out.tables_ptr = view.tables.as_ptr().cast::<f32>();
        out.tables_len = view.tables.len() * 4;
        out.look = view.look;
        out.out0 = view.out[0];
        out.out1 = view.out[1];
        out.out2 = view.out[2];
        out.local_k = view.local_k;
        out.local_id = view.local.as_ref().map(|d| d.id).unwrap_or(0);
        out.lut_dmin = LUT_DMIN as f32;
        out.lut_dmax = LUT_DMAX as f32;
        out.lut_size = LUT_SIZE as u32;
        Some(())
    };
    unsafe { handle_ref(h) }.and_then(run).is_some()
}

/// # Safety
/// `h`/`out` must be null or valid/live; the view borrows a local map.
#[unsafe(no_mangle)]
#[rustfmt::skip]
pub unsafe extern "C" fn nlp_get_gpu_local(h: *const FfiHandle, before_slot: bool, out: *mut NlpLocalDataView) -> bool {
    let run = |handle: &FfiHandle| -> Option<()> {
        let local = gpu_view(handle, before_slot).and_then(|v| v.local.as_deref())?;
        let out = unsafe { out_ref(out) }?;
        out.id = local.id;
        out.width = local.width;
        out.height = local.height;
        out.ptr = local.texels.as_ptr();
        out.len = local.texels.len();
        Some(())
    };
    unsafe { handle_ref(h) }.and_then(run).is_some()
}

/// # Safety
/// `h`/`out` must be null or valid/live; the view borrows a registry image.
#[unsafe(no_mangle)]
#[rustfmt::skip]
pub unsafe extern "C" fn nlp_get_image_rgb(h: *const FfiHandle, id: u64, out: *mut NlpRgbImageView) -> bool {
    let run = |handle: &FfiHandle| -> Option<()> {
        let img = handle.session.images.get_rgb(id)?;
        fill_rgb(unsafe { out_ref(out) }?, &img);
        Some(())
    };
    unsafe { handle_ref(h) }.and_then(run).is_some()
}

/// # Safety
/// `h`/`out` must be null or valid/live; the view borrows a registry image.
#[unsafe(no_mangle)]
#[rustfmt::skip]
pub unsafe extern "C" fn nlp_get_image_rgba(h: *const FfiHandle, id: u64, out: *mut NlpRgbaImageView) -> bool {
    let run = |handle: &FfiHandle| -> Option<()> {
        let img = handle.session.images.get_rgba(id)?;
        fill_rgba(unsafe { out_ref(out) }?, &img);
        Some(())
    };
    unsafe { handle_ref(h) }.and_then(run).is_some()
}

/// # Safety
/// `h` must be null or a live handle.
#[unsafe(no_mangle)]
#[rustfmt::skip]
pub unsafe extern "C" fn nlp_release_image(h: *mut FfiHandle, id: u64) -> bool {
    let run = |handle: &mut FfiHandle| -> Option<bool> {
        if !handle.session.release_image(id) {
            return Some(false);
        }
        for slot in [&mut handle.clip_id, &mut handle.burn_overlay_id, &mut handle.last_cpu_preview_id, &mut handle.last_cpu_before_id] {
            if *slot == Some(id) { *slot = None; }
        }
        if handle.spot_map.as_ref().is_some_and(|(_, _, _, _, image)| *image == id) {
            handle.spot_map = None;
        }
        Some(true)
    };
    unsafe { handle_mut(h) }.and_then(run).unwrap_or(false)
}

/// Readout at (u, v) as `{text, rgb, density}` JSON, or NULL when unrendered.
/// # Safety
/// `h` must be null or a live handle.
#[unsafe(no_mangle)]
#[rustfmt::skip]
pub unsafe extern "C" fn nlp_readout_json(h: *const FfiHandle, u: f32, v: f32) -> *mut c_char {
    let run = |handle: &FfiHandle| -> Option<*mut c_char> {
        let e = &handle.preview;
        let [w, h] = e.px_size;
        if e.px.len() != w * h || w == 0 {
            return None;
        }
        let rgb = sample_pixels(&e.px, w, h, u, v, 1).map(|c| (c.clamp(0.0, 1.0) * 255.0).round());
        let density = e.neg.as_ref().map(|n| sample_pixels(&n.data, n.width, n.height, u, v, 1));
        let mut text = format!("RGB {} {} {}", rgb[0], rgb[1], rgb[2]);
        if let Some(d) = density {
            text += &format!("  ·  D {:.2} {:.2} {:.2}", d[0], d[1], d[2]);
        }
        let value = json!({ "text": text, "rgb": [rgb[0] as u32, rgb[1] as u32, rgb[2] as u32], "density": density });
        Some(to_c_string_json(&value))
    };
    unsafe { handle_ref(h) }.and_then(run).unwrap_or_else(std::ptr::null_mut)
}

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
    unsafe { handle_mut(h) }.and_then(run).is_some()
}
