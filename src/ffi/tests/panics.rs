//! Panic guard tests: every entry point answers a panic with its failure
//! value, repairs the handle and still reports the problem.

use std::ffi::c_void;
use std::sync::atomic::{AtomicUsize, Ordering};

use super::super::guard;
use super::*;

macro_rules! panic_check {
    ($call:expr, $want:expr) => {{
        guard::inject::arm();
        let got = $call;
        assert!(
            !guard::inject::armed(),
            "guard did not run: {}",
            stringify!($call)
        );
        assert_eq!(got, $want, "failure value: {}", stringify!($call));
    }};
}

/// Protects every handle-taking entry point: a panic is caught and returns
/// its null-handle failure value.
#[test]
fn every_handle_entry_point_is_guarded() {
    let th = bare("panic-table");
    let (mut u, mut v) = (0.0f32, 0.0f32);
    let mut rgb = rgb_view();
    let mut rgba = rgba_view();
    let mut neg = neg_view();
    let mut local = local_view();
    let mut gpu = gpu_view_data();
    let mut readout = NlpReadout::default();

    panic_check!(unsafe { nlp_set_time(th.h, 1.0) }, ());
    panic_check!(unsafe { nlp_dispatch_json(th.h, std::ptr::null()) }, false);
    panic_check!(unsafe { nlp_tick(th.h, std::ptr::null(), 0, false) }, ());
    panic_check!(unsafe { nlp_session_revision(th.h) }, 0);
    panic_check!(unsafe { nlp_preview_epoch(th.h) }, 0);
    panic_check!(
        take(unsafe { nlp_take_events_json(th.h) }).unwrap_or_default(),
        "[]".to_string()
    );
    panic_check!(
        take(unsafe { nlp_roll_snapshot_json(th.h) }).unwrap_or_default(),
        "{}".to_string()
    );
    panic_check!(unsafe { nlp_editor_snapshot_json(th.h) }.is_null(), true);
    panic_check!(
        unsafe { nlp_export_preview_name_json(th.h, 0, std::ptr::null()) }.is_null(),
        true
    );

    panic_check!(unsafe { nlp_pick_wb(th.h, 0, 0.5, 0.5) }, false);
    panic_check!(unsafe { nlp_pick_film_base(th.h, 0, 0.5, 0.5) }, false);
    panic_check!(unsafe { nlp_detect_crop_json(th.h, 0) }.is_null(), true);
    panic_check!(
        unsafe { nlp_crop_fit_aspect_json(th.h, std::ptr::null(), 0, std::ptr::null(), false) }
            .is_null(),
        true
    );
    panic_check!(
        unsafe { nlp_heal_place_spot_json(th.h, 0, std::ptr::null()) }.is_null(),
        true
    );
    panic_check!(
        unsafe { nlp_canvas_to_uv(th.h, 0, 0.0, 0.0, 1.0, 1.0, 0.0, 0.0, &mut u, &mut v) },
        false
    );
    panic_check!(
        unsafe { nlp_canvas_to_screen(th.h, 0, 0.0, 0.0, 1.0, 1.0, 0.0, 0.0, &mut u, &mut v) },
        false
    );
    panic_check!(
        unsafe { nlp_get_visualize_spots_image(th.h, 0.5, &mut rgba) },
        false
    );
    panic_check!(unsafe { nlp_visualize_spots_id(th.h, 0.5) }, 0);
    panic_check!(
        unsafe { nlp_get_burn_overlay_image(th.h, &mut rgba) },
        false
    );
    panic_check!(unsafe { nlp_burn_overlay_id(th.h) }, 0);

    panic_check!(
        unsafe { nlp_acquire_gpu_neg(th.h, &mut neg) }.is_null(),
        true
    );
    panic_check!(
        unsafe { nlp_acquire_gpu_view(th.h, false, &mut gpu) }.is_null(),
        true
    );
    panic_check!(
        unsafe { nlp_acquire_gpu_local(th.h, false, &mut local) }.is_null(),
        true
    );
    panic_check!(
        unsafe { nlp_acquire_image_rgba(th.h, 0, &mut rgba) }.is_null(),
        true
    );

    panic_check!(
        unsafe { nlp_render_cpu_reference_rgb(th.h, 0, &mut rgb) },
        false
    );
    panic_check!(unsafe { nlp_invalidate_preview(th.h) }, ());
    panic_check!(
        unsafe { nlp_update_preview_json(th.h, std::ptr::null()) }.is_null(),
        true
    );
    panic_check!(unsafe { nlp_get_gpu_neg(th.h, &mut neg) }, false);
    panic_check!(unsafe { nlp_get_gpu_view(th.h, false, &mut gpu) }, false);
    panic_check!(unsafe { nlp_get_gpu_local(th.h, false, &mut local) }, false);
    panic_check!(unsafe { nlp_get_image_rgb(th.h, 0, &mut rgb) }, false);
    panic_check!(unsafe { nlp_get_image_rgba(th.h, 0, &mut rgba) }, false);
    panic_check!(unsafe { nlp_release_image(th.h, 0) }, false);
    panic_check!(unsafe { nlp_readout(th.h, 0.5, 0.5, &mut readout) }, false);
    panic_check!(unsafe { nlp_readout_json(th.h, 0.5, 0.5) }.is_null(), true);
}

/// Protects the handleless entry points: each reports its empty result.
#[test]
fn handleless_entry_points_are_guarded() {
    guard::inject::arm();
    let h = unsafe {
        nlp_session_new(
            std::ptr::null(),
            std::ptr::null(),
            None,
            std::ptr::null_mut(),
        )
    };
    assert!(!guard::inject::armed(), "nlp_session_new has no guard");
    assert!(h.is_null(), "a panicking create must return NULL");

    guard::inject::arm();
    let presets = unsafe { nlp_presets_json() };
    assert!(!guard::inject::armed(), "nlp_presets_json has no guard");
    assert_eq!(take(presets).as_deref(), Some("{}"));

    let dir = TempDir::new("panic-synth");
    let path = dir.join("never.tif");
    let c = cpath(&path);
    guard::inject::arm();
    let wrote = unsafe { nlp_write_synth_negative(c.as_ptr(), 0.0) };
    assert!(
        !guard::inject::armed(),
        "nlp_write_synth_negative has no guard"
    );
    assert!(!wrote, "a panicking synth write must return false");
    assert!(
        !path.exists(),
        "a panicking synth write must not create a file"
    );
}

/// Protects panic reporting: one shared error toast, a revision bump and a
/// snapshot that carries the toast, while later calls keep working.
#[test]
fn panics_raise_one_toast_and_bump_revision() {
    let th = bare("panic-toast");
    let before = unsafe { nlp_session_revision(th.h) };
    for _ in 0..3 {
        guard::inject::arm();
        assert!(!dispatch(&th, &json!({ "kind": "show_projects" })));
        assert!(!guard::inject::armed());
    }
    let handle = unsafe { &*th.h };
    assert_eq!(handle.session.toasts.len(), 1, "one toast per burst");
    assert!(handle.session.toasts[0].error);
    assert_eq!(handle.session.toasts[0].text, guard::PANIC_TOAST);
    assert!(
        unsafe { nlp_session_revision(th.h) } > before,
        "panic must bump the session revision"
    );
    let snap = take_json(unsafe { nlp_roll_snapshot_json(th.h) });
    let toasts = snap["toasts"].as_array().expect("toasts array");
    assert_eq!(toasts.len(), 1, "{snap}");
    assert_eq!(toasts[0]["text"], guard::PANIC_TOAST, "{snap}");
    assert!(toasts[0]["error"].as_bool().unwrap_or(false), "{snap}");
    assert!(dispatch(&th, &json!({ "kind": "show_projects" })));
}

/// Protects preview recovery: a real panic rebuilds no corrupt state and the
/// next good update renders again.
#[test]
fn preview_panic_resets_caches_and_recovers() {
    let th = setup(
        "panic-preview",
        solid([0.45, 0.30, 0.20], 64, 48),
        true,
        false,
    );
    let first = update(&th, json!({ "index": 0 }));
    assert!(first["cpu_preview_id"].as_u64().is_some(), "{first}");

    let bad = Arc::new(SourceImage {
        width: 64,
        height: 48,
        data: vec![[0.2; 3]; 4],
        to_melissa: [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]],
        as_shot_wb: [1.0; 3],
        is_raw: false,
        info: SourceInfo {
            full_width: 64,
            full_height: 48,
            ..Default::default()
        },
    });
    unsafe {
        let handle = &mut *th.h;
        handle.session.frames[0].proxy = ProxyState::Ready(bad.clone());
        handle.session.editor_image = ProxyState::Ready(bad);
    }
    // A reloaded source comes with an invalidation; that drops the cached
    // negative key so the next update rebuilds from the short image.
    unsafe { nlp_invalidate_preview(th.h) };
    let epoch_before = unsafe { nlp_preview_epoch(th.h) };
    let req = CString::new(json!({ "index": 0 }).to_string()).unwrap();
    let ptr = unsafe { nlp_update_preview_json(th.h, req.as_ptr()) };
    assert!(take(ptr).is_none(), "panicking update must return NULL");
    let handle = unsafe { &*th.h };
    assert!(handle.preview.neg.is_none(), "negative cache was not reset");
    assert!(
        unsafe { nlp_preview_epoch(th.h) } > epoch_before,
        "preview epoch must advance after reset"
    );

    let good = solid([0.45, 0.30, 0.20], 64, 48);
    unsafe {
        let handle = &mut *th.h;
        handle.session.frames[0].proxy = ProxyState::Ready(good.clone());
        handle.session.editor_image = ProxyState::Ready(good);
    }
    let out = update(&th, json!({ "index": 0 }));
    assert!(out["cpu_preview_id"].as_u64().is_some(), "{out}");
}

/// A panicking tick still autosaves and leaves the preview and its key alone.
#[test]
fn panicking_tick_autosaves_without_touching_preview() {
    let th = setup("panic-tick", solid([0.45, 0.30, 0.20], 64, 48), true, false);
    let out = update(&th, json!({ "index": 0 }));
    assert!(out["cpu_preview_id"].as_u64().is_some(), "{out}");
    unsafe {
        let handle = &mut *th.h;
        handle.session.set_time(0.0);
        handle.session.mark_frame_dirty(0);
        handle.session.set_time(10.0);
    }
    let epoch = unsafe { nlp_preview_epoch(th.h) };
    let _hook = crate::session::tick::PanicStep::arm("poll_jobs");
    for _ in 0..3 {
        unsafe { nlp_tick(th.h, std::ptr::null(), 0, false) };
        let handle = unsafe { &*th.h };
        assert_eq!(
            handle.session.frames[0].dirty_since, None,
            "autosave skipped"
        );
        assert_eq!(handle.session.toasts.len(), 1, "one toast per burst");
        assert_eq!(handle.session.toasts[0].text, guard::PANIC_TOAST);
        assert!(handle.session.toasts[0].error);
        assert_eq!(unsafe { nlp_preview_epoch(th.h) }, epoch);
        assert!(handle.last_preview_key.is_some(), "preview key cleared");
    }
    drop(_hook);
    unsafe {
        let handle = &mut *th.h;
        handle.session.set_time(12.0);
        handle.session.mark_frame_dirty(0);
        handle.session.set_time(20.0);
    }
    unsafe { nlp_tick(th.h, std::ptr::null(), 0, false) };
    assert_eq!(unsafe { &*th.h }.session.frames[0].dirty_since, None);
    // A panicking read guard also leaves the preview key and epoch alone.
    guard::inject::arm();
    assert_eq!(unsafe { nlp_session_revision(th.h) }, 0);
    assert!(!guard::inject::armed());
    assert_eq!(unsafe { nlp_preview_epoch(th.h) }, epoch);
    assert!(unsafe { &*th.h }.last_preview_key.is_some());
}

extern "C" fn wake_counting(ctx: *mut c_void) {
    // SAFETY: ctx points to the test's AtomicUsize for the handle's lifetime.
    unsafe { &*(ctx as *const AtomicUsize) }.fetch_add(1, Ordering::SeqCst);
}

/// Protects wake throttling: repeated panics share one toast and one wake.
#[test]
fn repeated_panics_wake_the_app_once() {
    let dir = TempDir::new("panic-wake");
    let config = dir.join("config");
    std::fs::create_dir_all(&config).unwrap();
    let c = cpath(&config);
    let calls = AtomicUsize::new(0);
    let ctx = &calls as *const AtomicUsize as *mut c_void;
    let h = unsafe { nlp_session_new(c.as_ptr(), std::ptr::null(), Some(wake_counting), ctx) };
    assert!(!h.is_null());
    let th = TestHandle { h, dir };
    for _ in 0..2 {
        guard::inject::arm();
        assert!(!dispatch(&th, &json!({ "kind": "show_projects" })));
        assert!(!guard::inject::armed());
    }
    assert_eq!(calls.load(Ordering::SeqCst), 1, "two panics wake once");
}

/// Protects lease and string release: an injected panic skips the free
/// without corrupting the resource, and a normal free afterwards succeeds.
#[test]
fn lease_and_string_free_survive_injected_panics() {
    let th = setup("panic-lease", solid([0.45, 0.30, 0.20], 64, 48), true, true);
    unsafe { nlp_invalidate_preview(th.h) };
    let _ = update_until(&th, json!({ "index": 0, "gpu": true }), "gpu_neg_id");
    let mut neg = neg_view();
    let lease = unsafe { nlp_acquire_gpu_neg(th.h.cast_const(), &mut neg) };
    assert!(!lease.is_null());
    let first = unsafe { *neg.ptr };

    guard::inject::arm();
    unsafe { nlp_lease_free(lease) };
    assert!(!guard::inject::armed(), "nlp_lease_free has no guard");
    assert_eq!(unsafe { *neg.ptr }, first, "armed free dropped the lease");
    // The armed call skipped the free, so this normal call releases it once.
    unsafe { nlp_lease_free(lease) };

    let s = unsafe { nlp_presets_json() };
    assert!(!s.is_null());
    guard::inject::arm();
    unsafe { nlp_string_free(s) };
    assert!(!guard::inject::armed(), "nlp_string_free has no guard");
    assert!(
        unsafe { std::ffi::CStr::from_ptr(s) }
            .to_str()
            .unwrap()
            .starts_with('{'),
        "armed free invalidated the string"
    );
    // The armed call skipped the free, so this normal call releases it once.
    unsafe { nlp_string_free(s) };
}

/// Protects shutdown entry points: an injected panic neither aborts nor
/// double-frees the handle.
#[test]
fn flush_and_free_survive_injected_panics() {
    let th = bare("panic-flush");
    guard::inject::arm();
    unsafe { nlp_flush_on_close(th.h) };
    assert!(!guard::inject::armed(), "nlp_flush_on_close has no guard");

    let dir = TempDir::new("panic-free");
    let config = dir.join("config");
    std::fs::create_dir_all(&config).unwrap();
    let c = cpath(&config);
    let h = unsafe { nlp_session_new(c.as_ptr(), std::ptr::null(), None, std::ptr::null_mut()) };
    assert!(!h.is_null());
    guard::inject::arm();
    unsafe { nlp_session_free(h) };
    assert!(!guard::inject::armed(), "nlp_session_free has no guard");
    // The armed free returned before dropping the handle; it is still ours.
    let _ = unsafe { nlp_session_revision(h) };
    unsafe { nlp_session_free(h) };
}
