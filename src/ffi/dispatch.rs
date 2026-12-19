//! Session driving: time, JSON action dispatch, ticks, events, snapshots,
//! presets and the export-name preview.

use std::ffi::c_char;

use serde::Serialize;
use serde_json::{Value, json};

use super::guard::{guard, guard_mut, guard_ref, guard_session};
use super::{FfiHandle, from_c_str, to_c_string, to_c_string_json_or};
use crate::engine::export::{NameCtx, file_name, output_path};
use crate::engine::presets::{crosstalk_profiles, film_stock_names};
use crate::engine::settings::{
    ColorModel, CropAspect, ExportFormat, ExportPreset, ExportSettings, FilmBase, ImageType, Lut,
    OutputSpace, Placement, RollMode, Sharpening, Source, ToneProfile, WbMode,
};
use crate::session::{Action, SessionEvent};

/// # Safety
/// `h` must be null or a live handle from `nlp_session_new`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn nlp_set_time(h: *mut FfiHandle, time: f64) {
    // SAFETY: forwarded from this function's contract.
    unsafe { guard_mut(h, || (), |handle| handle.session.set_time(time)) };
}

/// Deserialize `json` as a session [`Action`] and dispatch it.
///
/// # Safety
/// `h` must be null or live; `json` null or valid NUL-terminated UTF-8.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn nlp_dispatch_json(h: *mut FfiHandle, json: *const c_char) -> bool {
    // SAFETY: forwarded from this function's contract.
    unsafe {
        guard_mut(
            h,
            || false,
            |handle| {
                let Some(action) =
                    from_c_str(json).and_then(|text| serde_json::from_str::<Action>(text).ok())
                else {
                    return false;
                };
                handle.session.dispatch(action);
                true
            },
        )
    }
}

/// Advance background work; `visible_ptr`/`visible_len` list shown frames.
///
/// # Safety
/// `h` must be null or live; the visible range must be valid for its length.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn nlp_tick(
    h: *mut FfiHandle,
    visible_ptr: *const usize,
    visible_len: usize,
    negatives_shown: bool,
) {
    // SAFETY: forwarded from this function's contract.
    unsafe {
        guard_session(
            h,
            || (),
            |handle| {
                let visible: &[usize] = if visible_ptr.is_null() || visible_len == 0 {
                    &[]
                } else {
                    // SAFETY: forwarded from this function's contract.
                    std::slice::from_raw_parts(visible_ptr, visible_len)
                };
                handle.session.tick(visible, negatives_shown);
            },
        );
    }
}

fn list_value<T: Serialize>(all: &[T]) -> Value {
    serde_json::to_value(all).unwrap_or(Value::Null)
}

/// Cheap revision of the session state, matching snapshot `revision`.
///
/// # Safety
/// `h` must be null or live.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn nlp_session_revision(h: *const FfiHandle) -> u64 {
    // SAFETY: forwarded from this function's contract.
    unsafe { guard_ref(h, || 0, |handle| handle.session.revision()) }
}

/// Cheap revision of the preview fields exposed in `EditorSnapshot`.
///
/// # Safety
/// `h` must be null or live.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn nlp_preview_epoch(h: *const FfiHandle) -> u64 {
    // SAFETY: forwarded from this function's contract.
    unsafe { guard_ref(h, || 0, |handle| handle.preview.epoch) }
}

/// Drain pending session events as a JSON array.
///
/// # Safety
/// `h` must be null or live.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn nlp_take_events_json(h: *mut FfiHandle) -> *mut c_char {
    // SAFETY: forwarded from this function's contract.
    unsafe {
        guard_mut(
            h,
            || to_c_string("[]".into()),
            |handle| {
                let events = handle.session.take_events();
                for event in &events {
                    match event {
                        SessionEvent::EditorOpened { .. }
                        | SessionEvent::EditorImageLoaded { .. } => {
                            handle.preview.invalidate();
                            handle.last_preview_key = None;
                        }
                        SessionEvent::InvalidateEditor | SessionEvent::EditorCommitted { .. } => {
                            handle.preview.dirty = true;
                            handle.last_preview_key = None;
                        }
                        _ => {}
                    }
                }
                to_c_string_json_or(&events, "[]")
            },
        )
    }
}

/// The roll/projects snapshot as JSON.
///
/// # Safety
/// `h` must be null or live.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn nlp_roll_snapshot_json(h: *mut FfiHandle) -> *mut c_char {
    // SAFETY: forwarded from this function's contract.
    unsafe {
        guard_ref(
            h.cast_const(),
            || to_c_string("{}".into()),
            |handle| to_c_string_json_or(&handle.session.roll_snapshot(), "{}"),
        )
    }
}

/// The editor snapshot as JSON, or NULL when no editor frame is open.
///
/// # Safety
/// `h` must be null or live.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn nlp_editor_snapshot_json(h: *mut FfiHandle) -> *mut c_char {
    // SAFETY: forwarded from this function's contract.
    unsafe {
        guard_ref(h.cast_const(), std::ptr::null_mut, |handle| {
            match handle.session.editor_snapshot(&handle.preview) {
                Some(snapshot) => to_c_string_json_or(&snapshot, "{}"),
                None => std::ptr::null_mut(),
            }
        })
    }
}

/// Flush pending saves before shutdown.
///
/// # Safety
/// `h` must be null or live.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn nlp_flush_on_close(h: *mut FfiHandle) {
    if h.is_null() {
        return;
    }
    // SAFETY: forwarded from this function's contract.
    unsafe {
        guard_mut(
            h,
            || guard(|| (), crate::engine::sidecar::flush),
            |handle| handle.session.flush_on_close(),
        );
    }
}

/// Every preset list a UI needs, as one JSON object. Enum lists carry the
/// serde variant names (the values `Settings` deserializes back).
///
/// # Safety
/// No pointer arguments; always returns a caller-owned C string.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn nlp_presets_json() -> *mut c_char {
    guard(
        || to_c_string("{}".into()),
        || {
            let value = json!({
                "tone_profiles": list_value(ToneProfile::ALL),
                "wb_modes": list_value(WbMode::ALL),
                "luts": list_value(Lut::ALL),
                "color_models": list_value(ColorModel::ALL),
                "sources": list_value(Source::ALL),
                "image_types": list_value(ImageType::ALL),
                "film_bases": list_value(FilmBase::ALL),
                "roll_modes": list_value(RollMode::ALL),
                "crop_aspects": list_value(CropAspect::ALL),
                "export_formats": list_value(ExportFormat::ALL),
                "output_spaces": list_value(OutputSpace::ALL),
                "placements": list_value(Placement::ALL),
                "sharpenings": list_value(Sharpening::ALL),
                "film_stocks": film_stock_names(),
                "crosstalk_profiles": crosstalk_profiles()
                    .iter()
                    .map(|p| json!({ "id": p.id, "name": p.name }))
                    .collect::<Vec<_>>(),
                "builtin_export_presets": ExportPreset::builtin(),
            });
            to_c_string(value.to_string())
        },
    )
}

/// Preview the export file name and output directory for frame `index`
/// under `settings_json` (`ExportSettings` JSON): `{"file_name", "output_dir"}`.
///
/// # Safety
/// `h` must be null or live; `settings_json` null or valid UTF-8.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn nlp_export_preview_name_json(
    h: *mut FfiHandle,
    index: usize,
    settings_json: *const c_char,
) -> *mut c_char {
    // SAFETY: forwarded from this function's contract.
    unsafe {
        guard_ref(h.cast_const(), std::ptr::null_mut, |handle| {
            let Some(frame) = handle.session.frames.get(index) else {
                return std::ptr::null_mut();
            };
            let ex: ExportSettings = from_c_str(settings_json)
                .and_then(|text| serde_json::from_str(text).ok())
                .unwrap_or_default();
            let ctx = NameCtx {
                n: index + 1,
                meta: &frame.sc.metadata,
            };
            let name = file_name(&frame.path, &ex, &ctx);
            let out = output_path(&frame.path, &ex, &ctx);
            let dir = out
                .parent()
                .map(|p| p.to_string_lossy().into_owned())
                .unwrap_or_default();
            to_c_string(json!({ "file_name": name, "output_dir": dir }).to_string())
        })
    }
}
