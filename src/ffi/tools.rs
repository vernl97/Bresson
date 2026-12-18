//! Canvas tools: eyedropper picks, crop, heal placement, mapping, overlays.
//! Extern signatures are long and stable; they are kept on one line under
//! `rustfmt::skip` instead of the formatter's vertical parameter lists.

use std::ffi::c_char;
use std::path::Path;

use serde::Deserialize;
use serde_json::json;

use super::guard::{guard, guard_mut, guard_ref};
use super::{
    FfiHandle, NlpRgbaImageView, fill_rgba, from_c_str, out_ref, replace_rgba, sample_pixels,
    source_for, to_c_string,
};
use crate::engine::curve::eyedropper_wb;
use crate::engine::decode::geometry;
use crate::engine::heal;
use crate::engine::pipeline;
use crate::engine::settings::{CropAspect, FilmBase, HealMode, Settings, WbMode};
use crate::session::Action;
use crate::session::tools::burn::burn_overlay_image;
use crate::session::tools::crop::{detect_crop, frame_aspect};
use crate::session::tools::heal::{HealEdit, build_spot};
use crate::session::tools::{CanvasMap, Rect2};
use crate::session::types::RgbaImage;

fn canvas_for(h: &FfiHandle, index: usize, x: f32, y: f32, w: f32, hh: f32) -> Option<CanvasMap> {
    let s: &Settings = &h.session.frames.get(index)?.sc.settings;
    let src = source_for(&h.session, Some(index))?;
    Some(CanvasMap::new(&src, s, Rect2::new([x, y], [x + w, y + hh])))
}

fn commit(handle: &mut FfiHandle, index: usize, before: &Settings, s: Settings) -> bool {
    let ok = handle.session.apply_editor_change(index, before, s);
    if ok {
        handle.preview.dirty = true;
    }
    ok
}

/// # Safety
/// `h` must be null or a live handle.
#[unsafe(no_mangle)]
#[rustfmt::skip]
pub unsafe extern "C" fn nlp_pick_wb(h: *mut FfiHandle, index: usize, u: f32, v: f32) -> bool {
    let run = |handle: &mut FfiHandle| -> Option<bool> {
        let before = handle.session.frames.get(index)?.sc.settings.clone();
        let mut s = before.clone();
        let neg = handle.preview.neg.as_ref()?;
        let avg = sample_pixels(&neg.data, neg.width, neg.height, u, v, 3).map(f64::from);
        let f = &handle.session.frames[index];
        let levels = match pipeline::levels_for(&s, f.sc.analysis.as_ref(), f.sc.roll.as_ref()) {
            Some(levels) => levels,
            None => {
                handle.session.toast("Convert the negative first, then pick a neutral.", true);
                return None;
            }
        };
        let (t, n) = match eyedropper_wb(avg, &levels, &s) {
            Ok(v) => v,
            Err(msg) => {
                handle.session.toast(msg, true);
                return None;
            }
        };
        s.wb_temp = (t * 100.0).round() / 100.0;
        s.wb_tint = (n * 100.0).round() / 100.0;
        s.wb_mode = WbMode::Custom;
        Some(commit(handle, index, &before, s))
    };
    unsafe { guard_mut(h, || false, |handle| run(handle).unwrap_or(false)) }
}

/// # Safety
/// `h` must be null or a live handle.
#[unsafe(no_mangle)]
#[rustfmt::skip]
pub unsafe extern "C" fn nlp_pick_film_base(h: *mut FfiHandle, index: usize, u: f32, v: f32) -> bool {
    let run = |handle: &mut FfiHandle| -> Option<bool> {
        let before = handle.session.frames.get(index)?.sc.settings.clone();
        let src = source_for(&handle.session, Some(index))?;
        let mut s = before.clone();
        let (d, w, hh) = geometry(&src.data, src.width, src.height, s.rotation, s.flip_h, s.straighten, s.crop);
        s.film_base_sample = sample_pixels(&d, w, hh, u, v, 4);
        s.film_base = FilmBase::Sampled;
        Some(commit(handle, index, &before, s))
    };
    unsafe { guard_mut(h, || false, |handle| run(handle).unwrap_or(false)) }
}

/// Detected frame as `{crop, straighten}` JSON, or NULL (plus a toast).
/// # Safety
/// `h` must be null or a live handle.
#[unsafe(no_mangle)]
#[rustfmt::skip]
pub unsafe extern "C" fn nlp_detect_crop_json(h: *mut FfiHandle, index: usize) -> *mut c_char {
    let run = |handle: &mut FfiHandle| -> Option<*mut c_char> {
        handle.session.frames.get(index)?;
        let shapes = handle.session.stored_roll_shapes();
        let src = source_for(&handle.session, Some(index))?;
        match detect_crop(&src, &handle.session.frames[index], None, &shapes) {
            Some(d) => Some(to_c_string(json!({ "crop": d.crop, "straighten": d.straighten }).to_string())),
            None => {
                handle.session.toast("No frame edge found", false);
                None
            }
        }
    };
    unsafe { guard_mut(h, std::ptr::null_mut, |handle| run(handle).unwrap_or_else(std::ptr::null_mut)) }
}

fn aspect_of(text: &str) -> Option<CropAspect> {
    let t = text.trim().trim_matches('"');
    CropAspect::ALL.iter().copied().find(|a| {
        a.label() == t
            || serde_json::to_value(*a)
                .ok()
                .and_then(|v| v.as_str().map(str::to_owned))
                == Some(t.to_string())
    })
}

/// Fit insets (`[l,t,r,b]`) to `aspect` (variant name or label); the reply
/// is the fitted insets array JSON.
/// # Safety
/// Pointers must be null or valid/live.
#[unsafe(no_mangle)]
#[rustfmt::skip]
pub unsafe extern "C" fn nlp_crop_fit_aspect_json(h: *const FfiHandle, insets_json: *const c_char, rotation: u8, aspect: *const c_char, swapped: bool) -> *mut c_char {
    let run = |handle: &FfiHandle| -> Option<*mut c_char> {
        let insets = from_c_str(insets_json).and_then(|t| serde_json::from_str::<[f32; 4]>(t).ok())?;
        let aspect = from_c_str(aspect).and_then(aspect_of)?;
        let src = source_for(&handle.session, None)?;
        let frame = frame_aspect(&src, rotation);
        let ratio = aspect.ratio(frame).filter(|r| r.is_finite() && *r > 0.0)?;
        let ratio = if swapped { 1.0 / ratio } else { ratio };
        Some(to_c_string(json!(crate::engine::frame::fit_aspect(insets, frame, ratio)).to_string()))
    };
    unsafe { guard_ref(h, std::ptr::null_mut, |handle| run(handle).unwrap_or_else(std::ptr::null_mut)) }
}

#[derive(Deserialize, Default)]
#[serde(default)]
struct HealReq {
    points: Option<Vec<[f32; 2]>>,
    rect: Option<[f32; 4]>,
    radius: Option<f32>,
    opacity: Option<f32>,
    mode: Option<String>,
}

fn rect_of(req: &HealReq) -> Rect2 {
    req.rect
        .map(|[x, y, w, h]| Rect2::new([x, y], [x + w, y + h]))
        .unwrap_or(Rect2::new([0.0, 0.0], [1.0, 1.0]))
}

/// Place a heal spot from `{points, rect: [x,y,w,h], radius?, opacity?,
/// mode?}`; commits it and replies `{"index": n, "selected": n}`.
/// # Safety
/// `h` must be null or live; `req_json` null or valid UTF-8.
#[unsafe(no_mangle)]
#[rustfmt::skip]
pub unsafe extern "C" fn nlp_heal_place_spot_json(h: *mut FfiHandle, index: usize, req_json: *const c_char) -> *mut c_char {
    let run = |handle: &mut FfiHandle| -> Option<*mut c_char> {
        let settings = handle.session.frames.get(index)?.sc.settings.clone();
        let req = from_c_str(req_json).and_then(|t| serde_json::from_str::<HealReq>(t).ok())?;
        let points = req.points.clone()?;
        if points.is_empty() {
            return None;
        }
        let src = source_for(&handle.session, Some(index))?;
        let mut edit = HealEdit::default();
        edit.radius = req.radius.unwrap_or(edit.radius);
        edit.opacity = req.opacity.unwrap_or(edit.opacity);
        if req.mode.as_deref().is_some_and(|m| m.eq_ignore_ascii_case("clone")) {
            edit.mode = HealMode::Clone;
        }
        let canvas = CanvasMap::new(&src, &settings, rect_of(&req));
        let spot = build_spot(&src, &settings.heal, &points, &edit, &canvas)?;
        let n = settings.heal.len();
        let mut s = settings;
        s.heal.push(spot);
        handle.session.dispatch(Action::CommitEdit { index, settings: s });
        handle.preview.dirty = true;
        Some(to_c_string(json!({ "index": n, "selected": n }).to_string()))
    };
    unsafe { guard_mut(h, std::ptr::null_mut, |handle| run(handle).unwrap_or_else(std::ptr::null_mut)) }
}

macro_rules! canvas_fn {
    ($name:ident, $method:ident, $px:ident, $py:ident, $o1:ident, $o2:ident) => {
        /// # Safety
        /// `h`/out pointers must be null or valid/live.
        #[unsafe(no_mangle)]
        #[allow(clippy::too_many_arguments)]
        pub unsafe extern "C" fn $name(
            h: *const FfiHandle,
            index: usize,
            rect_x: f32,
            rect_y: f32,
            rect_w: f32,
            rect_h: f32,
            $px: f32,
            $py: f32,
            $o1: *mut f32,
            $o2: *mut f32,
        ) -> bool {
            let run = |handle: &FfiHandle| -> Option<()> {
                let p =
                    canvas_for(handle, index, rect_x, rect_y, rect_w, rect_h)?.$method([$px, $py]);
                *unsafe { out_ref($o1) }? = p[0];
                *unsafe { out_ref($o2) }? = p[1];
                Some(())
            };
            unsafe { guard_ref(h, || false, |handle| run(handle).is_some()) }
        }
    };
}
canvas_fn!(nlp_canvas_to_uv, to_uv, px, py, out_u, out_v);
canvas_fn!(nlp_canvas_to_screen, to_screen, u, v, out_x, out_y);

/// Visualize-spots overlay: cached `heal::spot_map` on the preview negative
/// as grayscale RGBA8 at `level`.
/// # Safety
/// `h`/`out` must be null or valid/live.
#[unsafe(no_mangle)]
#[rustfmt::skip]
pub unsafe extern "C" fn nlp_get_visualize_spots_image(h: *mut FfiHandle, level: f32, out: *mut NlpRgbaImageView) -> bool {
    let run = |handle: &mut FfiHandle| -> Option<()> {
        let neg = handle.preview.neg.as_ref()?;
        let (w, hh) = (neg.width, neg.height);
        let out = unsafe { out_ref(out) }?;
        if let Some((_, cw, ch, lvl, id)) = handle.spot_map.as_ref() && *cw == w && *ch == hh && *lvl == level && *id != 0
            && let Some(img) = handle.session.images.get_rgba(*id) {
            fill_rgba(out, &img);
            return Some(());
        }
        let (map, old) = match handle.spot_map.take() {
            Some((m, cw, ch, _, id)) if cw == w && ch == hh => (m, id),
            Some((_, _, _, _, id)) => {
                if id != 0 {
                    handle.session.release_image(id);
                }
                (heal::spot_map(&neg.data, w, hh), 0)
            }
            None => (heal::spot_map(&neg.data, w, hh), 0),
        };
        let gain = 100f32.powf(level);
        let mut rgba: Vec<u8> = Vec::with_capacity(map.len() * 4);
        for v in &map {
            let g = ((v * gain).min(1.0) * 255.0) as u8;
            rgba.extend_from_slice(&[g, g, g, 255]);
        }
        let id = handle.session.images.insert_rgba(RgbaImage::new(w, hh, rgba));
        if old != 0 && old != id {
            handle.session.release_image(old);
        }
        handle.spot_map = Some((map, w, hh, level, id));
        let img = handle.session.images.get_rgba(id)?;
        fill_rgba(out, &img);
        Some(())
    };
    unsafe { guard_mut(h, || false, |handle| run(handle).is_some()) }
}

/// Cached visualize-spots overlay id for `level`, or 0 when it would be
/// (re)built.
/// # Safety
/// `h` must be null or a live handle.
#[unsafe(no_mangle)]
#[rustfmt::skip]
pub unsafe extern "C" fn nlp_visualize_spots_id(h: *const FfiHandle, level: f32) -> u64 {
    let run = |handle: &FfiHandle| -> Option<u64> {
        let neg = handle.preview.neg.as_ref()?;
        let (w, hh) = (neg.width, neg.height);
        let (_, cw, ch, lvl, id) = handle.spot_map.as_ref()?;
        if *cw != w || *ch != hh || *lvl != level || *id == 0 {
            return None;
        }
        handle.session.images.get_rgba(*id)?;
        Some(*id)
    };
    unsafe { guard_ref(h, || 0, |handle| run(handle).unwrap_or(0)) }
}

/// Dodge & burn overlay from the preview negative's local map, cached until
/// the preview engine invalidates it.
/// # Safety
/// `h`/`out` must be null or valid/live.
#[unsafe(no_mangle)]
#[rustfmt::skip]
pub unsafe extern "C" fn nlp_get_burn_overlay_image(h: *mut FfiHandle, out: *mut NlpRgbaImageView) -> bool {
    let run = |handle: &mut FfiHandle| -> Option<()> {
        let out = unsafe { out_ref(out) }?;
        if let Some(id) = handle.burn_overlay_id && let Some(img) = handle.session.images.get_rgba(id) {
            fill_rgba(out, &img);
            return Some(());
        }
        let neg = handle.preview.neg.as_ref()?;
        let map = neg.local.as_ref()?;
        let img = burn_overlay_image(map, neg.width, neg.height);
        let id = replace_rgba(&mut handle.session, &mut handle.burn_overlay_id, img);
        let img = handle.session.images.get_rgba(id)?;
        fill_rgba(out, &img);
        Some(())
    };
    unsafe { guard_mut(h, || false, |handle| run(handle).is_some()) }
}

/// Cached burn overlay id, or 0 when it would be (re)built.
/// # Safety
/// `h` must be null or a live handle.
#[unsafe(no_mangle)]
#[rustfmt::skip]
pub unsafe extern "C" fn nlp_burn_overlay_id(h: *const FfiHandle) -> u64 {
    let run = |handle: &FfiHandle| -> Option<u64> {
        let id = handle.burn_overlay_id?;
        handle.session.images.get_rgba(id)?;
        Some(id)
    };
    unsafe { guard_ref(h, || 0, |handle| run(handle).unwrap_or(0)) }
}

/// # Safety
/// `path` must be null or valid NUL-terminated UTF-8.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn nlp_write_synth_negative(path: *const c_char, ev: f64) -> bool {
    guard(
        || false,
        || {
            from_c_str(path).is_some_and(|p| {
                crate::engine::testchart::write_synth_negative(Path::new(p), ev).is_ok()
            })
        },
    )
}
