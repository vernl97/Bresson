//! Leased image/GPU views: pin the Arc backing a borrowed pointer so a
//! Metal buffer can copy it safely even after the preview replaces its data.

use std::sync::Arc;

use super::guard::{guard, guard_ref};
use super::preview::{fill_gpu_view, gpu_view};
use super::{
    FfiHandle, NlpGpuViewData, NlpLocalDataView, NlpNegDataView, NlpRgbaImageView, fill_rgba,
    out_ref,
};
use crate::session::gpu_data::{LocalData, NegData, ViewData};
use crate::session::types::RgbaImage;

/// Opaque token returned by the `nlp_acquire_*` functions; frees with
/// `nlp_lease_free`. Its only job is to keep the Arc alive until then.
pub struct NlpLease {
    /// Never read: dropping this field releases the pinned Arc.
    #[allow(dead_code)]
    data: LeaseData,
}

/// Each variant only keeps its Arc alive until the token drops; the payload
/// itself is never read.
enum LeaseData {
    Neg(#[allow(dead_code)] Arc<NegData>),
    View(#[allow(dead_code)] Arc<ViewData>),
    Local(#[allow(dead_code)] Arc<LocalData>),
    Rgba(#[allow(dead_code)] Arc<RgbaImage>),
}

/// # Safety
/// `lease` must be null or from an `nlp_acquire_*` call.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn nlp_lease_free(lease: *mut NlpLease) {
    guard(
        || (),
        || {
            if !lease.is_null() {
                drop(unsafe { Box::from_raw(lease) });
            }
        },
    );
}

/// # Safety
/// `h`/`out` must be null or valid/live.
#[unsafe(no_mangle)]
#[rustfmt::skip]
pub unsafe extern "C" fn nlp_acquire_gpu_neg(h: *const FfiHandle, out: *mut NlpNegDataView) -> *mut NlpLease {
    // SAFETY: forwarded from this function's contract.
    unsafe {
        guard_ref(h, std::ptr::null_mut, |h| {
            let Some(neg) = h.preview.gpu_neg.clone() else {
                return std::ptr::null_mut();
            };
            let Some(out) = out_ref(out) else { return std::ptr::null_mut() };
            out.id = neg.id;
            out.width = neg.width;
            out.height = neg.height;
            out.ptr = neg.texels.as_ptr().cast::<f32>();
            out.len = neg.texels.len() * 4;
            Box::into_raw(Box::new(NlpLease { data: LeaseData::Neg(neg) }))
        })
    }
}

/// # Safety
/// `h`/`out` must be null or valid/live.
#[unsafe(no_mangle)]
#[rustfmt::skip]
pub unsafe extern "C" fn nlp_acquire_gpu_view(h: *const FfiHandle, before_slot: bool, out: *mut NlpGpuViewData) -> *mut NlpLease {
    // SAFETY: forwarded from this function's contract.
    unsafe {
        guard_ref(h, std::ptr::null_mut, |h| {
            let Some(view) = (if before_slot {
                h.preview.gpu_before.clone()
            } else {
                h.preview.gpu_view.clone()
            }) else {
                return std::ptr::null_mut();
            };
            let Some(out) = out_ref(out) else { return std::ptr::null_mut() };
            fill_gpu_view(out, &view);
            Box::into_raw(Box::new(NlpLease { data: LeaseData::View(view) }))
        })
    }
}

/// # Safety
/// `h`/`out` must be null or valid/live.
#[unsafe(no_mangle)]
#[rustfmt::skip]
pub unsafe extern "C" fn nlp_acquire_gpu_local(h: *const FfiHandle, before_slot: bool, out: *mut NlpLocalDataView) -> *mut NlpLease {
    // SAFETY: forwarded from this function's contract.
    unsafe {
        guard_ref(h, std::ptr::null_mut, |h| {
            let Some(local) = gpu_view(h, before_slot).and_then(|v| v.local.clone()) else {
                return std::ptr::null_mut();
            };
            let Some(out) = out_ref(out) else { return std::ptr::null_mut() };
            out.id = local.id;
            out.width = local.width;
            out.height = local.height;
            out.ptr = local.texels.as_ptr();
            out.len = local.texels.len();
            Box::into_raw(Box::new(NlpLease { data: LeaseData::Local(local) }))
        })
    }
}

/// # Safety
/// `h`/`out` must be null or valid/live.
#[unsafe(no_mangle)]
#[rustfmt::skip]
pub unsafe extern "C" fn nlp_acquire_image_rgba(h: *const FfiHandle, id: u64, out: *mut NlpRgbaImageView) -> *mut NlpLease {
    // SAFETY: forwarded from this function's contract.
    unsafe {
        guard_ref(h, std::ptr::null_mut, |h| {
            let Some(img) = h.session.images.get_rgba(id) else {
                return std::ptr::null_mut();
            };
            let Some(out) = out_ref(out) else { return std::ptr::null_mut() };
            fill_rgba(out, &img);
            Box::into_raw(Box::new(NlpLease { data: LeaseData::Rgba(img) }))
        })
    }
}
