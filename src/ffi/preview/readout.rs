//! Cursor readout sampling and JSON/compact readout endpoints.

use std::ffi::c_char;

use serde::Serialize;

use super::super::guard::guard_ref;
use super::super::{FfiHandle, NlpReadout, out_ref, sample_pixels, to_c_string_json};

#[derive(Serialize)]
struct ReadoutReply {
    text: String,
    rgb: [u32; 3],
    density: Option<[f32; 3]>,
}

fn readout_at(handle: &FfiHandle, u: f32, v: f32) -> Option<([u8; 3], Option<[f32; 3]>)> {
    let e = &handle.preview;
    let [w, h] = e.px_size;
    if e.px.len() != w * h || w == 0 {
        return None;
    }
    let rgb =
        sample_pixels(&e.px, w, h, u, v, 1).map(|c| (c.clamp(0.0, 1.0) * 255.0).round() as u8);
    let density = e
        .neg
        .as_ref()
        .map(|n| sample_pixels(&n.data, n.width, n.height, u, v, 1));
    Some((rgb, density))
}

fn readout_text(rgb: [u8; 3], density: Option<[f32; 3]>) -> String {
    let mut text = format!("RGB {} {} {}", rgb[0], rgb[1], rgb[2]);
    if let Some(d) = density {
        text += &format!("  ·  D {:.2} {:.2} {:.2}", d[0], d[1], d[2]);
    }
    text
}

/// Compact readout at (u, v) without JSON.
/// # Safety
/// `h`/`out` must be null or valid/live.
#[unsafe(no_mangle)]
#[rustfmt::skip]
pub unsafe extern "C" fn nlp_readout(h: *const FfiHandle, u: f32, v: f32, out: *mut NlpReadout) -> bool {
    let Some(out) = (unsafe { out_ref(out) }) else { return false };
    out.valid = 0;
    unsafe {
        guard_ref(h, || false, |handle| {
            let Some((rgb, density)) = readout_at(handle, u, v) else {
                return false;
            };
            out.valid = 1;
            out.r = rgb[0];
            out.g = rgb[1];
            out.b = rgb[2];
            match density {
                Some(d) => {
                    out.has_density = 1;
                    out.d0 = d[0];
                    out.d1 = d[1];
                    out.d2 = d[2];
                }
                None => {
                    out.has_density = 0;
                    out.d0 = 0.0;
                    out.d1 = 0.0;
                    out.d2 = 0.0;
                }
            }
            true
        })
    }
}

/// Readout at (u, v) as `{text, rgb, density}` JSON, or NULL when unrendered.
/// # Safety
/// `h` must be null or a live handle.
#[unsafe(no_mangle)]
#[rustfmt::skip]
pub unsafe extern "C" fn nlp_readout_json(h: *const FfiHandle, u: f32, v: f32) -> *mut c_char {
    let run = |handle: &FfiHandle| -> Option<*mut c_char> {
        let (rgb, density) = readout_at(handle, u, v)?;
        let text = readout_text(rgb, density);
        let reply = ReadoutReply {
            text,
            rgb: [rgb[0] as u32, rgb[1] as u32, rgb[2] as u32],
            density,
        };
        Some(to_c_string_json(&reply))
    };
    unsafe { guard_ref(h, std::ptr::null_mut, |handle| run(handle).unwrap_or_else(std::ptr::null_mut)) }
}
