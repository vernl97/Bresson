//! Borrowed GPU view/image accessors and registry image release.

use super::super::guard::{guard_mut, guard_ref};
use super::super::{
    FfiHandle, NlpGpuViewData, NlpLocalDataView, NlpNegDataView, NlpRgbImageView, NlpRgbaImageView,
    fill_rgb, fill_rgba, out_ref,
};
use crate::engine::curve::{LUT_DMAX, LUT_DMIN, LUT_SIZE};
use crate::session::gpu_data::ViewData;

pub(crate) fn gpu_view(h: &FfiHandle, before_slot: bool) -> Option<&ViewData> {
    let p = &h.preview;
    if before_slot {
        p.gpu_before.as_deref()
    } else {
        p.gpu_view.as_deref()
    }
}

pub(crate) fn fill_gpu_view(out: &mut NlpGpuViewData, view: &ViewData) {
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
    unsafe { guard_ref(h, || false, |handle| run(handle).is_some()) }
}

/// # Safety
/// `h`/`out` must be null or valid/live; the view borrows a GPU view.
#[unsafe(no_mangle)]
#[rustfmt::skip]
pub unsafe extern "C" fn nlp_get_gpu_view(h: *const FfiHandle, before_slot: bool, out: *mut NlpGpuViewData) -> bool {
    let run = |handle: &FfiHandle| -> Option<()> {
        let view = gpu_view(handle, before_slot)?;
        let out = unsafe { out_ref(out) }?;
        fill_gpu_view(out, view);
        Some(())
    };
    unsafe { guard_ref(h, || false, |handle| run(handle).is_some()) }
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
    unsafe { guard_ref(h, || false, |handle| run(handle).is_some()) }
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
    unsafe { guard_ref(h, || false, |handle| run(handle).is_some()) }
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
    unsafe { guard_ref(h, || false, |handle| run(handle).is_some()) }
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
    unsafe { guard_mut(h, || false, |handle| run(handle).unwrap_or(false)) }
}
