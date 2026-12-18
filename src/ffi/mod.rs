//! C ABI for the macOS SwiftUI + Metal app: a handle owning a [`Session`]
//! and a [`PreviewEngine`], plus `dispatch`/`preview`/`tools` entry points.
//! `*_json` results are caller-owned C strings (free with `nlp_string_free`);
//! image views borrow handle memory until freed/replaced/released.

pub mod dispatch;
mod guard;
pub mod lease;
pub mod preview;
pub mod tools;

#[cfg(test)]
mod tests;

use std::ffi::{CStr, CString, c_char, c_void};
use std::sync::{Arc, Mutex};

use crate::engine::decode::SourceImage;
use crate::engine::settings::Settings;
use crate::session::preview::{ClipView, PreviewEngine};
use crate::session::{RenderedImage, RgbaImage, Session, Wake};
use guard::guard;

/// Inputs that produced the last preview render; any change marks the preview dirty.
#[derive(PartialEq)]
pub struct PreviewRenderKey {
    pub index: usize,
    pub src_ptr: usize,
    pub settings: Settings,
    pub analysis_base: Option<[f32; 3]>,
    pub roll_base: Option<[f32; 3]>,
    pub dragging: bool,
    pub cropping: bool,
    pub before: bool,
    pub split: bool,
    pub clip_view: ClipView,
    pub gpu: bool,
}

/// Owns all state behind one C handle.
pub struct FfiHandle {
    pub session: Session,
    pub preview: PreviewEngine,
    pub last_preview_key: Option<PreviewRenderKey>,
    pub wake_cb: Arc<Mutex<Option<(extern "C" fn(*mut c_void), usize)>>>,
    pub clip_id: Option<u64>,
    pub burn_overlay_id: Option<u64>,
    /// Cached heal spot map: (values, width, height, level, image id).
    pub spot_map: Option<(Vec<f32>, usize, usize, f32, u64)>,
    pub last_cpu_preview_id: Option<u64>,
    pub last_cpu_before_id: Option<u64>,
}

macro_rules! image_view {
    ($name:ident, $t:ty, $doc:literal) => {
        #[doc = $doc]
        #[repr(C)]
        #[derive(Debug, Clone, Copy)]
        pub struct $name {
            pub id: u64,
            pub width: u32,
            pub height: u32,
            pub ptr: *const $t,
            pub len: usize,
        }
    };
}
image_view!(
    NlpRgbImageView,
    u8,
    "Bytes of a borrowed RGB8 image (len counts u8)."
);
image_view!(
    NlpRgbaImageView,
    u8,
    "Bytes of a borrowed RGBA8 image (len counts u8)."
);
image_view!(
    NlpNegDataView,
    f32,
    "RGBA32F negative densities (len counts f32)."
);
image_view!(
    NlpLocalDataView,
    f32,
    "R32F dodge & burn map (len counts f32)."
);

/// Borrowed shader tables and output transform (see `preview.wgsl`).
#[repr(C)]
#[derive(Debug, Clone, Copy)]
pub struct NlpGpuViewData {
    pub id: u64,
    pub tables_ptr: *const f32,
    pub tables_len: usize,
    pub look: [f32; 4],
    pub out0: [f32; 4],
    pub out1: [f32; 4],
    pub out2: [f32; 4],
    pub local_k: f32,
    pub local_id: u64,
    pub lut_dmin: f32,
    pub lut_dmax: f32,
    pub lut_size: u32,
}

/// Compact cursor readout; `valid == 0` when nothing is rendered.
#[repr(C)]
#[derive(Debug, Clone, Copy, Default)]
pub struct NlpReadout {
    pub valid: u8,
    pub r: u8,
    pub g: u8,
    pub b: u8,
    pub has_density: u8,
    pub d0: f32,
    pub d1: f32,
    pub d2: f32,
}

/// Owned Rust string → heap C string for the caller (free once with
/// `nlp_string_free`); interior NULs → empty.
pub fn to_c_string(s: String) -> *mut c_char {
    CString::new(s)
        .unwrap_or_else(|_| CString::new("").unwrap())
        .into_raw()
}

/// Serialize `value` straight into the caller-owned C string, avoiding the
/// intermediate `String` allocation and copy of `to_c_string(value.to_string())`.
/// JSON output escapes NUL/control bytes, so appending a single NUL terminator
/// is safe.
pub fn to_c_string_json<T: serde::Serialize>(value: &T) -> *mut c_char {
    to_c_string_json_or(value, "")
}

/// [`to_c_string_json`] with a fallback JSON literal on serialization error.
pub fn to_c_string_json_or<T: serde::Serialize>(value: &T, fallback: &str) -> *mut c_char {
    match serde_json::to_vec(value) {
        Ok(mut bytes) => {
            bytes.push(0);
            // SAFETY: serde_json never emits a raw NUL byte in its output, and
            // the explicit terminator above is the only NUL in `bytes`.
            unsafe { CString::from_vec_unchecked(bytes) }.into_raw()
        }
        Err(_) => to_c_string(fallback.to_string()),
    }
}

/// Borrow a C string as UTF-8, or `None` for null / invalid UTF-8. Callers
/// must guarantee `p` stays valid for the returned borrow's lifetime.
#[allow(clippy::not_unsafe_ptr_arg_deref)]
pub fn from_c_str<'a>(p: *const c_char) -> Option<&'a str> {
    if p.is_null() {
        None
    } else {
        unsafe { CStr::from_ptr(p) }.to_str().ok()
    }
}

/// # Safety: `h` must be null or a live handle not aliased elsewhere.
pub(crate) unsafe fn handle_mut<'a>(h: *mut FfiHandle) -> Option<&'a mut FfiHandle> {
    if h.is_null() {
        None
    } else {
        Some(unsafe { &mut *h })
    }
}

/// # Safety: `h` must be null or a live handle not aliased elsewhere.
pub(crate) unsafe fn handle_ref<'a>(h: *const FfiHandle) -> Option<&'a FfiHandle> {
    if h.is_null() {
        None
    } else {
        Some(unsafe { &*h })
    }
}

/// # Safety: `out` must be null or writable live storage.
pub(crate) unsafe fn out_ref<'a, T>(out: *mut T) -> Option<&'a mut T> {
    if out.is_null() {
        None
    } else {
        Some(unsafe { &mut *out })
    }
}

pub(crate) fn fill_rgb(out: &mut NlpRgbImageView, img: &RenderedImage) {
    let expected = img
        .width
        .checked_mul(img.height)
        .and_then(|n| n.checked_mul(3))
        .expect("ffi image view: RGB width * height * 3 overflows usize");
    assert_eq!(
        img.rgb.len(),
        expected,
        "ffi image view: {width}x{height} RGB image needs {expected} bytes, got {}",
        img.rgb.len(),
        width = img.width,
        height = img.height,
    );
    out.id = img.id;
    out.width = img.width as u32;
    out.height = img.height as u32;
    out.ptr = img.rgb.as_ptr();
    out.len = img.rgb.len();
}

pub(crate) fn fill_rgba(out: &mut NlpRgbaImageView, img: &RgbaImage) {
    let expected = img
        .width
        .checked_mul(img.height)
        .and_then(|n| n.checked_mul(4))
        .expect("ffi image view: RGBA width * height * 4 overflows usize");
    assert_eq!(
        img.rgba.len(),
        expected,
        "ffi image view: {width}x{height} RGBA image needs {expected} bytes, got {}",
        img.rgba.len(),
        width = img.width,
        height = img.height,
    );
    out.id = img.id;
    out.width = img.width as u32;
    out.height = img.height as u32;
    out.ptr = img.rgba.as_ptr();
    out.len = img.rgba.len();
}

/// Store `img` in `slot`, releasing the image it replaces.
pub(crate) fn replace_rgb(
    session: &mut Session,
    slot: &mut Option<u64>,
    img: RenderedImage,
) -> u64 {
    let id = session.images.insert_rgb(img);
    if let Some(old) = slot.replace(id) {
        session.release_image(old);
    }
    id
}

/// Store `img` in `slot`, releasing the image it replaces.
pub(crate) fn replace_rgba(session: &mut Session, slot: &mut Option<u64>, img: RgbaImage) -> u64 {
    let id = session.images.insert_rgba(img);
    if let Some(old) = slot.replace(id) {
        session.release_image(old);
    }
    id
}

/// Clear `slot`, releasing the image it held.
pub(crate) fn clear_slot(session: &mut Session, slot: &mut Option<u64>) {
    if let Some(old) = slot.take() {
        session.release_image(old);
    }
}

/// Editor source for `index` (or the open editor), else the frame's proxy.
pub(crate) fn source_for(session: &Session, index: Option<usize>) -> Option<Arc<SourceImage>> {
    if let Some(i) = index {
        if session.editor_index() == Some(i)
            && let Some(src) = session.editor_source()
        {
            return Some(src.clone());
        }
        return session.frames.get(i).and_then(|f| f.proxy());
    }
    if let Some(src) = session.editor_source() {
        return Some(src.clone());
    }
    session.frames.first().and_then(|f| f.proxy())
}

/// Average a `(2r+1)^2` neighbourhood at normalised (u, v) (eyedropper sample).
pub(crate) fn sample_pixels(
    d: &[[f32; 3]],
    w: usize,
    h: usize,
    u: f32,
    v: f32,
    r: isize,
) -> [f32; 3] {
    if w == 0 || h == 0 {
        return [0.0; 3];
    }
    let cx = (u.clamp(0.0, 1.0) * (w as f32 - 1.0)).round() as isize;
    let cy = (v.clamp(0.0, 1.0) * (h as f32 - 1.0)).round() as isize;
    let (mut acc, mut n) = ([0.0f32; 3], 0.0f32);
    for y in (cy - r).max(0)..=(cy + r).min(h as isize - 1) {
        for x in (cx - r).max(0)..=(cx + r).min(w as isize - 1) {
            for c in 0..3 {
                acc[c] += d[y as usize * w + x as usize][c];
            }
            n += 1.0;
        }
    }
    acc.map(|v| v / n.max(1.0))
}

/// Create a handle. Null `config_dir` → platform config dir; null
/// `open_path` opens no folder; null `wake_cb` is a no-op wake.
/// # Safety
/// Strings must be null or valid NUL-terminated UTF-8.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn nlp_session_new(
    config_dir: *const c_char,
    open_path: *const c_char,
    wake_cb: Option<extern "C" fn(*mut c_void)>,
    wake_ctx: *mut c_void,
) -> *mut FfiHandle {
    let stored: Arc<Mutex<Option<(extern "C" fn(*mut c_void), usize)>>> =
        Arc::new(Mutex::new(wake_cb.map(|cb| (cb, wake_ctx as usize))));
    let failed = || {
        // Jobs the session already started must not wake a caller that got
        // no handle and may free `wake_ctx`.
        *stored.lock().unwrap_or_else(|e| e.into_inner()) = None;
        std::ptr::null_mut()
    };
    guard(failed, || {
        let wake: Wake = {
            let stored = stored.clone();
            Arc::new(move || {
                if let Ok(slot) = stored.lock()
                    && let Some((cb, ctx)) = *slot
                {
                    cb(ctx as *mut c_void);
                }
            })
        };
        let open = from_c_str(open_path).map(std::path::PathBuf::from);
        let session = match from_c_str(config_dir).map(std::path::PathBuf::from) {
            Some(config) => Session::open_with(wake, config, open),
            None => Session::new(wake, open),
        };
        Box::into_raw(Box::new(FfiHandle {
            session,
            preview: PreviewEngine::default(),
            last_preview_key: None,
            wake_cb: stored.clone(),
            clip_id: None,
            burn_overlay_id: None,
            spot_map: None,
            last_cpu_preview_id: None,
            last_cpu_before_id: None,
        }))
    })
}

/// Free a handle from `nlp_session_new`; null is a no-op.
/// # Safety
/// `h` must be null or a pointer from `nlp_session_new`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn nlp_session_free(h: *mut FfiHandle) {
    guard(
        || (),
        || {
            if !h.is_null() {
                let handle = unsafe { Box::from_raw(h) };
                if let Ok(mut slot) = handle.wake_cb.lock() {
                    *slot = None;
                }
                drop(handle);
            }
        },
    );
}

/// Free a string from a `*_json` function; null is a no-op.
/// # Safety
/// `s` must be null or a pointer from `to_c_string`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn nlp_string_free(s: *mut c_char) {
    guard(
        || (),
        || {
            if !s.is_null() {
                drop(unsafe { CString::from_raw(s) });
            }
        },
    );
}
