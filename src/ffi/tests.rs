//! FFI end-to-end tests: handle lifecycle, dispatch/tick/snapshots, preview
//! (CPU + GPU views), readout, picks, crop detection, heal placement,
//! canvas mapping, overlays and the synth-negative writer.

use std::ffi::{CString, c_char, c_void};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering};
use std::time::{Duration, Instant};

use serde_json::{Value, json};

use super::dispatch::*;
use super::lease::*;
use super::preview::*;
use super::tools::*;
use super::*;
use crate::engine::curve::ChannelLevels;
use crate::engine::decode::{SourceImage, SourceInfo};
use crate::engine::pipeline::{Analysis, AutoWb};
use crate::engine::settings::{BurnStroke, ExportSettings, FilmBase, Settings, WbMode};
use crate::session::{ProxyState, View};

static NEXT_DIR: AtomicU64 = AtomicU64::new(0);
static WAKE_COUNT: AtomicUsize = AtomicUsize::new(0);

extern "C" fn wake_cb(_ctx: *mut c_void) {
    WAKE_COUNT.fetch_add(1, Ordering::SeqCst);
}

fn temp_dir(tag: &str) -> PathBuf {
    let n = NEXT_DIR.fetch_add(1, Ordering::Relaxed);
    let dir = std::env::temp_dir().join(format!("nlp-ffi-{tag}-{}-{n}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

fn cpath(path: &Path) -> CString {
    CString::new(path.to_str().unwrap()).unwrap()
}

/// Owns a handle and its temp dir; frees both on drop.
struct TestHandle {
    h: *mut FfiHandle,
    dir: PathBuf,
}

impl Drop for TestHandle {
    fn drop(&mut self) {
        unsafe { nlp_session_free(self.h) };
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

fn bare(tag: &str) -> TestHandle {
    let dir = temp_dir(tag);
    let config = dir.join("config");
    std::fs::create_dir_all(&config).unwrap();
    let c = cpath(&config);
    let h = unsafe { nlp_session_new(c.as_ptr(), std::ptr::null(), None, std::ptr::null_mut()) };
    assert!(!h.is_null());
    TestHandle { h, dir }
}

fn take(ptr: *mut c_char) -> Option<String> {
    if ptr.is_null() {
        return None;
    }
    let s = unsafe { std::ffi::CStr::from_ptr(ptr) }
        .to_string_lossy()
        .into_owned();
    unsafe { nlp_string_free(ptr) };
    Some(s)
}

fn take_json(ptr: *mut c_char) -> Value {
    let text = take(ptr).expect("expected a JSON string, got NULL");
    serde_json::from_str(&text).unwrap_or_else(|e| panic!("invalid JSON {e}: {text}"))
}

fn dispatch(th: &TestHandle, action: &Value) -> bool {
    let c = CString::new(action.to_string()).unwrap();
    unsafe { nlp_dispatch_json(th.h, c.as_ptr()) }
}

fn tick(th: &TestHandle, visible: &[usize]) {
    unsafe { nlp_tick(th.h, visible.as_ptr(), visible.len(), false) };
}

fn solid(px: [f32; 3], width: usize, height: usize) -> Arc<SourceImage> {
    let info = SourceInfo {
        full_width: width,
        full_height: height,
        ..Default::default()
    };
    Arc::new(SourceImage {
        width,
        height,
        data: vec![px; width * height],
        to_melissa: [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]],
        as_shot_wb: [1.0; 3],
        is_raw: false,
        info,
    })
}

fn analysis(base: [f32; 3]) -> Analysis {
    Analysis {
        levels: [ChannelLevels {
            lo: 0.1,
            hi: 1.2,
            mid: 0.6,
            bow: 0.0,
        }; 3],
        auto_wb: AutoWb::default(),
        base,
        key: Settings::default().analysis_key(),
        ev: None,
        axis: None,
        skin: None,
    }
}

/// A handle with one frame whose editor source is already loaded.
fn setup(tag: &str, src: Arc<SourceImage>, converted: bool, burn: bool) -> TestHandle {
    let th = bare(tag);
    let roll = th.dir.join("roll");
    std::fs::create_dir_all(&roll).unwrap();
    let path = roll.join("a.tif");
    let handle = unsafe { &mut *th.h };
    let mut frame = handle.session.new_frame(path.clone());
    if converted {
        frame.sc.analysis = Some(analysis([0.85, 0.6, 0.4]));
    }
    if burn {
        frame.sc.settings.burn.push(BurnStroke {
            points: vec![[0.5, 0.5]],
            radius: 0.15,
            feather: 50.0,
            flow: 100.0,
            ev: 0.8,
            erase: false,
        });
    }
    let committed = frame.sc.settings.clone();
    frame.proxy = ProxyState::Ready(src.clone());
    handle.session.frames.push(frame);
    handle.session.editor_path = Some(path);
    handle.session.editor_committed = Some(committed);
    handle.session.editor_image = ProxyState::Ready(src);
    handle.session.view = View::Editor;
    handle.session.active = Some(0);
    handle.session.selected.insert(0);
    th
}

fn update(th: &TestHandle, req: Value) -> Value {
    let c = CString::new(req.to_string()).unwrap();
    take_json(unsafe { nlp_update_preview_json(th.h, c.as_ptr()) })
}

/// Poll a preview update until `key` appears: a rebuilt negative lands on
/// the pool first, then a later update installs its GPU data.
fn update_until(th: &TestHandle, req: Value, key: &str) -> Value {
    for _ in 0..200 {
        let out = update(th, req.clone());
        if !out[key].is_null() {
            return out;
        }
        std::thread::sleep(Duration::from_millis(5));
    }
    panic!("{key} never appeared in preview update output");
}

fn settings_of(th: &TestHandle) -> Settings {
    unsafe { &*th.h }.session.frames[0].sc.settings.clone()
}

fn rgb_view() -> NlpRgbImageView {
    NlpRgbImageView {
        id: 0,
        width: 0,
        height: 0,
        ptr: std::ptr::null(),
        len: 0,
    }
}
fn rgba_view() -> NlpRgbaImageView {
    NlpRgbaImageView {
        id: 0,
        width: 0,
        height: 0,
        ptr: std::ptr::null(),
        len: 0,
    }
}
fn neg_view() -> NlpNegDataView {
    NlpNegDataView {
        id: 0,
        width: 0,
        height: 0,
        ptr: std::ptr::null(),
        len: 0,
    }
}
fn local_view() -> NlpLocalDataView {
    NlpLocalDataView {
        id: 0,
        width: 0,
        height: 0,
        ptr: std::ptr::null(),
        len: 0,
    }
}
fn gpu_view_data() -> NlpGpuViewData {
    NlpGpuViewData {
        id: 0,
        tables_ptr: std::ptr::null(),
        tables_len: 0,
        look: [0.0; 4],
        out0: [0.0; 4],
        out1: [0.0; 4],
        out2: [0.0; 4],
        local_k: 0.0,
        local_id: 0,
        lut_dmin: 0.0,
        lut_dmax: 0.0,
        lut_size: 0,
    }
}

#[test]
fn create_dispatch_tick_snapshots_presets_and_null_safety() {
    let th = bare("create");
    unsafe { nlp_set_time(th.h, 12.5) };
    assert!(!dispatch(&th, &json!("not an action")));
    assert!(!dispatch(&th, &json!({})));
    assert!(dispatch(&th, &json!({ "kind": "show_projects" })));
    tick(&th, &[0]);
    let events = take_json(unsafe { nlp_take_events_json(th.h) });
    assert!(events.is_array(), "{events}");
    let roll = take_json(unsafe { nlp_roll_snapshot_json(th.h) });
    assert!(roll["revision"].is_number(), "{roll}");
    assert!(roll["frames"].is_array(), "{roll}");
    assert_eq!(
        unsafe { nlp_session_revision(th.h) },
        roll["revision"].as_u64().expect("revision"),
        "cheap session revision matches snapshot"
    );
    assert_eq!(unsafe { nlp_session_revision(std::ptr::null()) }, 0);
    assert_eq!(unsafe { nlp_preview_epoch(std::ptr::null()) }, 0);
    assert!(
        take(unsafe { nlp_editor_snapshot_json(th.h) }).is_none(),
        "no editor open"
    );

    let presets = take_json(unsafe { nlp_presets_json() });
    for key in [
        "tone_profiles",
        "wb_modes",
        "luts",
        "color_models",
        "sources",
        "image_types",
        "film_bases",
        "roll_modes",
        "crop_aspects",
        "export_formats",
        "output_spaces",
        "placements",
        "sharpenings",
        "crosstalk_profiles",
        "builtin_export_presets",
    ] {
        assert!(presets[key].is_array(), "presets.{key} missing");
    }
    assert!(
        presets["tone_profiles"]
            .as_array()
            .unwrap()
            .iter()
            .any(|v| v == "Standard")
    );
    let xt = presets["crosstalk_profiles"].as_array().unwrap();
    assert!(!xt.is_empty());
    assert!(
        xt.iter()
            .all(|p| p["id"].is_string() && p["name"].is_string())
    );
    assert_eq!(
        presets["builtin_export_presets"].as_array().unwrap().len(),
        3
    );

    unsafe { nlp_flush_on_close(th.h) };
    // Null handles/pointers are safe no-ops everywhere.
    unsafe {
        nlp_session_free(std::ptr::null_mut());
        nlp_string_free(std::ptr::null_mut());
        nlp_set_time(std::ptr::null_mut(), 0.0);
        nlp_tick(std::ptr::null_mut(), std::ptr::null(), 0, false);
        nlp_flush_on_close(std::ptr::null_mut());
        assert!(!nlp_dispatch_json(
            std::ptr::null_mut(),
            cpath(Path::new("x")).as_ptr()
        ));
        assert!(!nlp_get_image_rgb(std::ptr::null(), 1, &mut rgb_view()));
        assert!(!nlp_get_gpu_neg(std::ptr::null(), &mut neg_view()));
        assert!(nlp_readout_json(std::ptr::null(), 0.5, 0.5).is_null());
        assert!(nlp_detect_crop_json(std::ptr::null_mut(), 0).is_null());
        assert!(!nlp_write_synth_negative(std::ptr::null(), 0.0));
    }
}

#[test]
fn wake_callback_is_wired_to_session_jobs() {
    WAKE_COUNT.store(0, Ordering::SeqCst);
    let dir = temp_dir("wake");
    let config = dir.join("config");
    std::fs::create_dir_all(&config).unwrap();
    let c = cpath(&config);
    let h = unsafe {
        nlp_session_new(
            c.as_ptr(),
            std::ptr::null(),
            Some(wake_cb),
            std::ptr::null_mut(),
        )
    };
    assert!(!h.is_null());
    let th = TestHandle { h, dir };
    let wake = unsafe { &*th.h }.session.jobs.wake_handle();
    wake();
    assert!(WAKE_COUNT.load(Ordering::SeqCst) >= 1);
}

#[test]
fn preview_cpu_gpu_views_readout_and_cpu_reference() {
    let th = setup("preview", solid([0.45, 0.30, 0.20], 64, 48), true, false);
    // CPU mode: pixels land in the registry.
    let epoch_before = unsafe { nlp_preview_epoch(th.h) };
    let out = update(&th, json!({ "index": 0 }));
    assert_eq!(out["size"], json!([64, 48]), "{out}");
    assert!(
        unsafe { nlp_preview_epoch(th.h) } > epoch_before,
        "preview epoch advances after rendering"
    );
    let cpu_id = out["cpu_preview_id"].as_u64().expect("cpu preview id");
    assert!(cpu_id > 0);
    assert!(out["gpu_neg_id"].is_null(), "{out}");
    let mut view = rgb_view();
    assert!(unsafe { nlp_get_image_rgb(th.h.cast_const(), cpu_id, &mut view) });
    assert_eq!(
        (view.id, view.width, view.height, view.len),
        (cpu_id, 64, 48, 64 * 48 * 3)
    );
    let bytes = unsafe { std::slice::from_raw_parts(view.ptr, view.len) };
    assert!(bytes.iter().any(|b| *b > 0));
    assert!(!unsafe { nlp_get_image_rgba(th.h.cast_const(), cpu_id, &mut rgba_view()) });
    assert!(unsafe { nlp_release_image(th.h, cpu_id) });
    assert!(!unsafe { nlp_get_image_rgb(th.h.cast_const(), cpu_id, &mut view) });
    assert!(!unsafe { nlp_release_image(th.h, cpu_id) });

    // Editor snapshot names the frame while editing.
    let snap = take_json(unsafe { nlp_editor_snapshot_json(th.h) });
    assert_eq!(snap["index"], 0);
    assert_eq!(snap["frame"]["name"], "a.tif");

    // GPU mode: neg + view tables are borrowable in place.
    unsafe { nlp_invalidate_preview(th.h) };
    let out = update_until(&th, json!({ "index": 0, "gpu": true }), "gpu_neg_id");
    let neg_id = out["gpu_neg_id"].as_u64().expect("gpu neg id");
    let view_id = out["gpu_view_id"].as_u64().expect("gpu view id");
    let mut neg = neg_view();
    assert!(unsafe { nlp_get_gpu_neg(th.h.cast_const(), &mut neg) });
    assert_eq!(
        (neg.id, neg.width, neg.height, neg.len),
        (neg_id, 64, 48, 64 * 48 * 4)
    );
    assert!(!neg.ptr.is_null());
    let mut gv = gpu_view_data();
    assert!(unsafe { nlp_get_gpu_view(th.h.cast_const(), false, &mut gv) });
    assert_eq!(gv.id, view_id);
    assert!(gv.tables_len >= 8192 * 4, "tables_len {}", gv.tables_len);
    assert!(!gv.tables_ptr.is_null());
    assert_eq!(gv.lut_size, 8192);
    assert!((gv.lut_dmin + 0.5).abs() < 1e-6 && (gv.lut_dmax - 4.5).abs() < 1e-6);
    assert!(
        !unsafe { nlp_get_gpu_view(th.h.cast_const(), true, &mut gv) },
        "no split yet"
    );
    assert!(!unsafe { nlp_get_gpu_local(th.h.cast_const(), false, &mut local_view()) });

    // Split installs a before view.
    unsafe { nlp_invalidate_preview(th.h) };
    let out = update_until(
        &th,
        json!({ "index": 0, "gpu": true, "split": true }),
        "gpu_before_id",
    );
    let before_id = out["gpu_before_id"].as_u64().expect("gpu before id");
    assert!(unsafe { nlp_get_gpu_view(th.h.cast_const(), true, &mut gv) });
    assert_eq!(gv.id, before_id);

    // Readout + CPU reference render (parity against the GPU data above).
    let ro = take_json(unsafe { nlp_readout_json(th.h.cast_const(), 0.5, 0.5) });
    assert!(ro["text"].as_str().unwrap().starts_with("RGB "), "{ro}");
    assert_eq!(ro["rgb"].as_array().unwrap().len(), 3);
    assert_eq!(ro["density"].as_array().unwrap().len(), 3);
    let mut compact = NlpReadout::default();
    assert!(unsafe { nlp_readout(th.h.cast_const(), 0.5, 0.5, &mut compact) });
    assert_eq!(compact.valid, 1);
    assert_eq!(compact.r as u64, ro["rgb"][0].as_u64().unwrap());
    assert_eq!(compact.g as u64, ro["rgb"][1].as_u64().unwrap());
    assert_eq!(compact.b as u64, ro["rgb"][2].as_u64().unwrap());
    assert_eq!(compact.has_density, 1);
    assert!((compact.d0 - ro["density"][0].as_f64().unwrap() as f32).abs() < 1e-5);
    assert!(!unsafe { nlp_readout(th.h.cast_const(), 0.5, 0.5, std::ptr::null_mut(),) });

    let mut ref_view = rgb_view();
    assert!(unsafe { nlp_render_cpu_reference_rgb(th.h, 0, &mut ref_view) });
    assert_eq!(
        (ref_view.width, ref_view.height, ref_view.len),
        (64, 48, 64 * 48 * 3)
    );
    assert!(!unsafe { nlp_render_cpu_reference_rgb(th.h, 9, &mut ref_view) });

    // Export preview name / output dir for the frame.
    let ex = CString::new(json!(ExportSettings::default()).to_string()).unwrap();
    let name = take_json(unsafe { nlp_export_preview_name_json(th.h, 0, ex.as_ptr()) });
    assert_eq!(name["file_name"], "a-positive.jpg", "{name}");
    assert!(
        name["output_dir"].as_str().unwrap().ends_with("Positives"),
        "{name}"
    );
    assert!(unsafe { nlp_export_preview_name_json(th.h, 9, ex.as_ptr()) }.is_null());
}

#[test]
fn preview_clipping_overlay_honors_shadow_and_highlight_flags() {
    let th = setup("clip", solid([0.45, 0.30, 0.20], 32, 24), true, false);
    let out = update(&th, json!({ "index": 0 }));
    assert!(out["clip_id"].is_null(), "{out}");

    let out = update(&th, json!({ "index": 0, "clip_shadows": true }));
    let shadow_id = out["clip_id"].as_u64().expect("shadow overlay");
    assert!(unsafe { nlp_get_image_rgba(th.h.cast_const(), shadow_id, &mut rgba_view()) });

    let out = update(&th, json!({ "index": 0, "clip_highlights": true }));
    assert!(
        out["clip_id"].as_u64().is_some(),
        "highlight overlay: {out}"
    );

    let out = update(&th, json!({ "index": 0 }));
    assert!(
        out["clip_id"].is_null(),
        "clipping off clears overlay: {out}"
    );
}

#[test]
fn pick_wb_and_film_base_update_settings() {
    let th = setup("pick", solid([0.45, 0.30, 0.20], 64, 48), true, false);
    let _ = update(&th, json!({ "index": 0 }));
    assert!(unsafe { nlp_pick_wb(th.h, 0, 0.5, 0.5) });
    let s = settings_of(&th);
    assert_eq!(s.wb_mode, WbMode::Custom);
    assert!(s.wb_temp != 0.0 || s.wb_tint != 0.0, "WB pick {s:?}");
    assert!(unsafe { nlp_pick_film_base(th.h, 0, 0.5, 0.5) });
    let s = settings_of(&th);
    assert_eq!(s.film_base, FilmBase::Sampled);
    assert!((s.film_base_sample[0] - 0.45).abs() < 0.02, "{s:?}");
    assert!(!unsafe { nlp_pick_wb(th.h, 9, 0.5, 0.5) });
}

#[test]
fn detect_crop_and_fit_aspect() {
    // Holder (12px) + rebate (10px) around a textured interior, 240x160.
    let base = [0.6f32, 0.35, 0.2];
    let (w, h) = (240usize, 160usize);
    let data = (0..w * h)
        .map(|i| {
            let (x, y) = ((i % w) as f32, (i / w) as f32);
            let border = x < 22.0 || y < 22.0 || x >= w as f32 - 22.0 || y >= h as f32 - 22.0;
            let holder = x < 12.0 || y < 12.0 || x >= w as f32 - 12.0 || y >= h as f32 - 12.0;
            if holder {
                [0.004; 3]
            } else if border {
                base
            } else {
                let t = 0.08 + 0.4 * (((x / 37.0).sin() * (y / 23.0).cos()) * 0.5 + 0.5);
                base.map(|b| b * t)
            }
        })
        .collect();
    let info = SourceInfo {
        full_width: w,
        full_height: h,
        ..Default::default()
    };
    let src = Arc::new(SourceImage {
        width: w,
        height: h,
        data,
        to_melissa: [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]],
        as_shot_wb: [1.0; 3],
        is_raw: false,
        info,
    });
    let th = setup("detect", src, true, false);
    unsafe { (&mut (*th.h).session.frames)[0].sc.analysis = Some(analysis(base)) };
    let d = take_json(unsafe { nlp_detect_crop_json(th.h, 0) });
    let crop = d["crop"].as_array().unwrap();
    assert_eq!(crop.len(), 4, "{d}");
    for v in crop {
        let v = v.as_f64().unwrap();
        assert!((5.0..20.0).contains(&v), "crop {crop:?}");
    }
    assert!(d["straighten"].as_f64().unwrap().abs() < 1.0, "{d}");
    assert!(unsafe { nlp_detect_crop_json(th.h, 9) }.is_null());

    let insets = CString::new("[10, 10, 10, 10]").unwrap();
    let aspect = CString::new("Square").unwrap();
    let fitted = take_json(unsafe {
        nlp_crop_fit_aspect_json(
            th.h.cast_const(),
            insets.as_ptr(),
            0,
            aspect.as_ptr(),
            false,
        )
    });
    let f = fitted.as_array().unwrap();
    assert_eq!(f.len(), 4, "{fitted}");
    assert!((f[0].as_f64().unwrap() - 23.333).abs() < 0.1, "{fitted}");
    assert!((f[1].as_f64().unwrap() - 10.0).abs() < 0.1, "{fitted}");
}

#[test]
fn heal_place_and_canvas_mapping() {
    let th = setup("heal", solid([0.45, 0.30, 0.20], 64, 48), true, false);
    let (mut u, mut v) = (0.0f32, 0.0f32);
    assert!(unsafe {
        nlp_canvas_to_uv(
            th.h.cast_const(),
            0,
            10.0,
            20.0,
            200.0,
            100.0,
            110.0,
            70.0,
            &mut u,
            &mut v,
        )
    });
    assert!(
        (u - 0.5).abs() < 0.02 && (v - 0.5).abs() < 0.02,
        "uv {u} {v}"
    );
    let (mut x, mut y) = (0.0f32, 0.0f32);
    assert!(unsafe {
        nlp_canvas_to_screen(
            th.h.cast_const(),
            0,
            10.0,
            20.0,
            200.0,
            100.0,
            u,
            v,
            &mut x,
            &mut y,
        )
    });
    assert!(
        (x - 110.0).abs() < 0.01 && (y - 70.0).abs() < 0.01,
        "xy {x} {y}"
    );
    assert!(!unsafe {
        nlp_canvas_to_uv(
            th.h.cast_const(),
            9,
            0.0,
            0.0,
            1.0,
            1.0,
            0.0,
            0.0,
            &mut u,
            &mut v,
        )
    });

    let req =
        CString::new(r#"{"points":[[0.5,0.5]],"rect":[0,0,640,480],"radius":0.01,"opacity":100}"#)
            .unwrap();
    let placed = take_json(unsafe { nlp_heal_place_spot_json(th.h, 0, req.as_ptr()) });
    assert_eq!(placed["index"], 0, "{placed}");
    assert_eq!(placed["selected"], 0, "{placed}");
    let s = settings_of(&th);
    assert_eq!(s.heal.len(), 1);
    assert!((s.heal[0].at[0] - 0.5).abs() < 1e-4 && (s.heal[0].at[1] - 0.5).abs() < 1e-4);
    let empty = CString::new("{}").unwrap();
    assert!(unsafe { nlp_heal_place_spot_json(th.h, 0, empty.as_ptr()) }.is_null());
}

#[test]
fn burn_and_visualize_overlays_are_cached() {
    let th = setup("burn", solid([0.45, 0.30, 0.20], 64, 48), true, true);
    let _ = update(&th, json!({ "index": 0 }));
    let mut burn = rgba_view();
    assert!(unsafe { nlp_get_burn_overlay_image(th.h, &mut burn) });
    assert_eq!((burn.width, burn.height, burn.len), (64, 48, 64 * 48 * 4));
    let px = unsafe { std::slice::from_raw_parts(burn.ptr, burn.len) };
    assert!(
        px.chunks_exact(4).any(|p| p[3] > 0),
        "burn stroke has no alpha"
    );
    let first_id = burn.id;
    assert_eq!(
        unsafe { nlp_burn_overlay_id(th.h.cast_const()) },
        first_id,
        "burn overlay id query matches cached image"
    );
    let mut again = rgba_view();
    assert!(unsafe { nlp_get_burn_overlay_image(th.h, &mut again) });
    assert_eq!(again.id, first_id, "burn overlay cached");
    assert!(unsafe { nlp_release_image(th.h, first_id) });
    assert_eq!(unsafe { nlp_burn_overlay_id(th.h.cast_const()) }, 0);
    let mut regen = rgba_view();
    assert!(unsafe { nlp_get_burn_overlay_image(th.h, &mut regen) });
    assert_ne!(regen.id, first_id);

    // In GPU mode the burn map also rides along as local GPU data.
    unsafe { nlp_invalidate_preview(th.h) };
    let out = update_until(&th, json!({ "index": 0, "gpu": true }), "gpu_local_id");
    let mut gv = gpu_view_data();
    assert!(unsafe { nlp_get_gpu_view(th.h.cast_const(), false, &mut gv) });
    assert!(gv.local_id > 0, "local id in {out}");
    let mut local = local_view();
    assert!(unsafe { nlp_get_gpu_local(th.h.cast_const(), false, &mut local) });
    assert_eq!(local.id, gv.local_id);
    assert_eq!((local.width, local.height, local.len), (64, 48, 64 * 48));
    let mut spots = rgba_view();
    assert!(unsafe { nlp_get_visualize_spots_image(th.h, 0.5, &mut spots) });
    assert_eq!(
        (spots.width, spots.height, spots.len),
        (64, 48, 64 * 48 * 4)
    );
    let spot_id = spots.id;
    assert_eq!(
        unsafe { nlp_visualize_spots_id(th.h.cast_const(), 0.5) },
        spot_id
    );
    assert_eq!(unsafe { nlp_visualize_spots_id(th.h.cast_const(), 0.9) }, 0);
    let mut spots2 = rgba_view();
    assert!(unsafe { nlp_get_visualize_spots_image(th.h, 0.5, &mut spots2) });
    assert_eq!(spots2.id, spot_id, "spot map cached at same level");
    let mut spots3 = rgba_view();
    assert!(unsafe { nlp_get_visualize_spots_image(th.h, 0.9, &mut spots3) });
    assert_ne!(spots3.id, spot_id, "new level re-renders the overlay");
}

#[test]
fn leased_views_pin_buffers_until_freed() {
    let th = setup("lease", solid([0.45, 0.30, 0.20], 64, 48), true, true);
    unsafe { nlp_invalidate_preview(th.h) };
    let out = update_until(&th, json!({ "index": 0, "gpu": true }), "gpu_local_id");
    let neg_id = out["gpu_neg_id"].as_u64().unwrap();
    let view_id = out["gpu_view_id"].as_u64().unwrap();
    let local_id = out["gpu_local_id"].as_u64().unwrap();

    let mut neg = neg_view();
    let neg_lease = unsafe { nlp_acquire_gpu_neg(th.h.cast_const(), &mut neg) };
    assert!(!neg_lease.is_null());
    assert_eq!((neg.id, neg.width, neg.height), (neg_id, 64, 48));
    let first = unsafe { *neg.ptr };
    // Drop the preview's own reference; the lease must keep the data alive.
    unsafe { (&mut *th.h).preview.gpu_neg = None };
    assert_eq!(unsafe { *neg.ptr }, first);
    unsafe { nlp_lease_free(neg_lease) };
    assert!(unsafe { nlp_acquire_gpu_neg(th.h.cast_const(), &mut neg) }.is_null());

    let mut gv = gpu_view_data();
    let view_lease = unsafe { nlp_acquire_gpu_view(th.h.cast_const(), false, &mut gv) };
    assert!(!view_lease.is_null());
    assert_eq!(gv.id, view_id);
    assert_eq!(gv.local_id, local_id);
    assert!(!gv.tables_ptr.is_null());
    let table_ptr = gv.tables_ptr;

    let mut local = local_view();
    let local_lease = unsafe { nlp_acquire_gpu_local(th.h.cast_const(), false, &mut local) };
    assert!(!local_lease.is_null());
    assert_eq!(local.id, local_id);
    let local_ptr = local.ptr;

    // Drop the preview's own views; both leases keep the data alive.
    unsafe { (&mut *th.h).preview.gpu_view = None };
    let _ = unsafe { *table_ptr };
    let _ = unsafe { *local_ptr };
    unsafe { nlp_lease_free(view_lease) };
    unsafe { nlp_lease_free(local_lease) };
    assert!(unsafe { nlp_acquire_gpu_local(th.h.cast_const(), false, &mut local) }.is_null());

    let mut burn = rgba_view();
    assert!(unsafe { nlp_get_burn_overlay_image(th.h, &mut burn) });
    let mut rgba = rgba_view();
    let rgba_lease = unsafe { nlp_acquire_image_rgba(th.h.cast_const(), burn.id, &mut rgba) };
    assert!(!rgba_lease.is_null());
    assert_eq!((rgba.id, rgba.width, rgba.height), (burn.id, 64, 48));
    assert!(unsafe { nlp_release_image(th.h, burn.id) });
    let _ = unsafe { *rgba.ptr };
    unsafe { nlp_lease_free(rgba_lease) };

    unsafe {
        nlp_lease_free(std::ptr::null_mut());
        assert!(nlp_acquire_gpu_neg(std::ptr::null(), &mut neg).is_null());
        assert!(nlp_acquire_gpu_local(std::ptr::null(), false, &mut local).is_null());
        assert!(nlp_acquire_image_rgba(std::ptr::null(), 1, &mut rgba).is_null());
        assert_eq!(nlp_burn_overlay_id(std::ptr::null()), 0);
        assert_eq!(nlp_visualize_spots_id(std::ptr::null(), 0.5), 0);
    }
}

#[test]
fn synth_negative_writes_a_file() {
    let th = bare("synth");
    let path = th.dir.join("synth.tif");
    let c = cpath(&path);
    assert!(unsafe { nlp_write_synth_negative(c.as_ptr(), 0.0) });
    assert!(path.is_file());
    assert!(std::fs::metadata(&path).unwrap().len() > 0);
}

#[test]
fn open_folder_editor_flow_over_ffi() {
    let th = bare("flow");
    let roll = th.dir.join("roll");
    std::fs::create_dir_all(&roll).unwrap();
    let scan = roll.join("synth.tif");
    let c = cpath(&scan);
    assert!(unsafe { nlp_write_synth_negative(c.as_ptr(), 0.0) });
    assert!(dispatch(
        &th,
        &json!({ "kind": "open_folder", "dir": roll })
    ));
    let deadline = Instant::now() + Duration::from_secs(20);
    loop {
        tick(&th, &[0]);
        let _ = take(unsafe { nlp_take_events_json(th.h) });
        let snap = take_json(unsafe { nlp_roll_snapshot_json(th.h) });
        let ready = snap["frames"][0]["proxy"]["kind"] == "ready";
        if ready {
            break;
        }
        assert!(Instant::now() < deadline, "proxy load timed out: {snap}");
        std::thread::sleep(Duration::from_millis(10));
    }
    assert!(dispatch(
        &th,
        &json!({ "kind": "open_editor", "index": 0, "retry_if_failed": false })
    ));
    loop {
        tick(&th, &[0]);
        let _ = take(unsafe { nlp_take_events_json(th.h) });
        if let Some(text) = take(unsafe { nlp_editor_snapshot_json(th.h) }) {
            let snap: Value = serde_json::from_str(&text).unwrap();
            if snap["editor_loading"].as_bool() == Some(false) && !snap["source_size"].is_null() {
                assert_eq!(snap["source_size"].as_array().unwrap().len(), 2, "{snap}");
                break;
            }
        }
        assert!(Instant::now() < deadline, "editor load timed out");
        std::thread::sleep(Duration::from_millis(10));
    }
}
