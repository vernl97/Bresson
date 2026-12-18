//! Preview invalidation and the JSON preview-update entry point.

use std::ffi::c_char;
use std::sync::Arc;

use serde::{Deserialize, Serialize};

use super::super::guard::{guard_mut, guard_preview};
use super::super::{
    FfiHandle, PreviewRenderKey, clear_slot, from_c_str, replace_rgb, replace_rgba, source_for,
    to_c_string_json,
};
use crate::engine::settings::Settings;
use crate::session::preview::{ClipView, PreviewRequest, PreviewUpdate};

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

#[derive(Serialize)]
struct PreviewReply {
    dirty: bool,
    gpu_neg_id: Option<u64>,
    gpu_view_id: Option<u64>,
    gpu_before_id: Option<u64>,
    gpu_local_id: Option<u64>,
    cpu_preview_id: Option<u64>,
    cpu_before_id: Option<u64>,
    clip_id: Option<u64>,
    size: Option<[usize; 2]>,
}

/// # Safety
/// `h` must be null or a live handle.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn nlp_invalidate_preview(h: *mut FfiHandle) {
    unsafe {
        guard_mut(
            h,
            || (),
            |handle| {
                handle.preview.invalidate();
                handle.last_preview_key = None;
            },
        )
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
        let reply = PreviewReply {
            dirty: p.dirty,
            gpu_neg_id: p.gpu_neg.as_ref().map(|d| d.id),
            gpu_view_id: p.gpu_view.as_ref().map(|d| d.id),
            gpu_before_id: p.gpu_before.as_ref().map(|d| d.id),
            gpu_local_id: p.gpu_view.as_ref().and_then(|v| v.local.as_ref()).map(|d| d.id),
            cpu_preview_id: handle.last_cpu_preview_id,
            cpu_before_id: handle.last_cpu_before_id,
            clip_id: handle.clip_id,
            size: p.size,
        };
        Some(to_c_string_json(&reply))
    };
    unsafe { guard_preview(h, std::ptr::null_mut, |handle| run(handle).unwrap_or_else(std::ptr::null_mut)) }
}
