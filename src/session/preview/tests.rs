use std::path::PathBuf;
use std::sync::Arc;
use std::time::{Duration, Instant};

use super::{ClipView, PreviewEngine, PreviewRequest, PreviewUpdate, clip_overlay};
use crate::engine::decode::SourceImage;
use crate::engine::pipeline;
use crate::engine::settings::Settings;
use crate::engine::sidecar::Sidecar;
use crate::session::jobs::Jobs;
use crate::session::types::{AutoConvert, Frame, ProxyState};

/// A deterministic 64x48 source; `seed` picks different pixels.
fn source(seed: usize) -> Arc<SourceImage> {
    let (width, height) = (64, 48);
    let data = (0..width * height)
        .map(|i| {
            let t = ((i * 7 + seed * 13) % 97) as f32 / 97.0;
            [
                0.05 + t * 0.8,
                0.05 + (t * 3.0).fract() * 0.8,
                0.05 + (t * 7.0).fract() * 0.8,
            ]
        })
        .collect();
    Arc::new(SourceImage {
        width,
        height,
        data,
        to_melissa: [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]],
        as_shot_wb: [1.0; 3],
        is_raw: false,
        info: Default::default(),
    })
}

/// The density `ensure_negative` must install for `src` with `s` (the
/// dodge & burn map is ignored).
fn expected(src: &SourceImage, s: &Settings, base: [f32; 3]) -> Vec<[f32; 3]> {
    let mut neg = pipeline::prepare_density(src, s, base);
    pipeline::denoise_chroma(&mut neg, src, s);
    neg.data
}

/// Poll until the in-flight rebuild lands.
fn wait(engine: &mut PreviewEngine) {
    let start = Instant::now();
    let mut out = PreviewUpdate::default();
    while start.elapsed() < Duration::from_secs(5) {
        engine.poll_jobs(&mut out);
        if engine.neg_ready.is_some() || engine.neg_job.is_none() {
            return;
        }
        std::thread::sleep(Duration::from_millis(5));
    }
    panic!("the pool did not finish the negative rebuild in time");
}

fn installed(engine: &PreviewEngine) -> Vec<[f32; 3]> {
    engine
        .neg
        .as_ref()
        .expect("a negative is installed")
        .data
        .clone()
}

/// A frame with default sidecar settings and no analysis.
fn frame() -> Frame {
    Frame {
        path: PathBuf::from("frame.tif"),
        name: "frame.tif".to_string(),
        sc: Sidecar::default(),
        proxy: ProxyState::NotLoaded,
        thumb_src: None,
        thumb_dirty: false,
        thumb_rendering: false,
        dirty_since: None,
        exporting: false,
        source_auto: false,
        auto: AutoConvert::Off,
        thumb_neg_ready: false,
        thumb_neg_rendering: false,
        thumb_id: None,
        thumb_neg_id: None,
        convert_ticket: None,
    }
}

#[test]
fn first_negative_is_built_at_once() {
    let jobs = Jobs::headless();
    let a = source(1);
    let s = Settings::default();
    let base = [0.9, 0.7, 0.5];
    let gpu = false;

    let mut engine = PreviewEngine::default();
    let mut out = PreviewUpdate::default();
    engine.ensure_negative(&a, &s, base, false, gpu, &jobs, &mut out);
    assert_eq!(installed(&engine), expected(&a, &s, base));
    assert!(engine.neg_job.is_none(), "the first negative is built here");
}

#[test]
fn a_new_image_never_shows_the_previous_one() {
    let jobs = Jobs::headless();
    let a = source(1);
    let b = source(2);
    let s = Settings::default();
    let base = [0.9, 0.7, 0.5];
    let gpu = false;

    let mut engine = PreviewEngine::default();
    let mut out = PreviewUpdate::default();
    engine.ensure_negative(&a, &s, base, false, gpu, &jobs, &mut out);
    assert_eq!(installed(&engine), expected(&a, &s, base));

    engine.invalidate();
    engine.ensure_negative(&b, &s, base, false, gpu, &jobs, &mut out);
    assert_eq!(installed(&engine), expected(&b, &s, base));
    assert!(engine.neg_job.is_none(), "a new image is prepared at once");
}

#[test]
fn same_image_rebuilds_on_the_pool() {
    let jobs = Jobs::headless();
    let a = source(1);
    let s = Settings::default();
    let base = [0.9, 0.7, 0.5];
    let gpu = false;

    let mut engine = PreviewEngine::default();
    let mut out = PreviewUpdate::default();
    engine.ensure_negative(&a, &s, base, false, gpu, &jobs, &mut out);

    let mut s2 = s.clone();
    s2.chroma_denoise += 40.0;
    engine.ensure_negative(&a, &s2, base, false, gpu, &jobs, &mut out);
    assert_eq!(
        installed(&engine),
        expected(&a, &s, base),
        "the old negative is shown while the new one renders"
    );
    assert!(engine.neg_job.is_some(), "the rebuild runs on the pool");

    wait(&mut engine);
    engine.ensure_negative(&a, &s2, base, false, gpu, &jobs, &mut out);
    assert_eq!(installed(&engine), expected(&a, &s2, base));
}

#[test]
fn stale_rebuild_is_dropped() {
    let jobs = Jobs::headless();
    let a = source(1);
    let s = Settings::default();
    let base = [0.9, 0.7, 0.5];
    let gpu = false;

    let mut engine = PreviewEngine::default();
    let mut out = PreviewUpdate::default();
    engine.ensure_negative(&a, &s, base, false, gpu, &jobs, &mut out);

    let mut s2 = s.clone();
    s2.chroma_denoise += 40.0;
    let mut s3 = s.clone();
    s3.chroma_denoise += 20.0;
    engine.ensure_negative(&a, &s2, base, false, gpu, &jobs, &mut out);
    assert!(engine.neg_job.is_some());
    engine.ensure_negative(&a, &s3, base, false, gpu, &jobs, &mut out);
    assert!(
        engine.neg_job.is_some(),
        "a rebuild is already in flight: no second job"
    );
    assert!(engine.neg_ready.is_none());

    wait(&mut engine);
    engine.ensure_negative(&a, &s3, base, false, gpu, &jobs, &mut out);
    let want3 = expected(&a, &s3, base);
    let now = installed(&engine);
    if now != want3 {
        assert_eq!(
            now,
            expected(&a, &s, base),
            "the s2 rebuild must not be installed"
        );
        assert!(
            engine.neg_job.is_some(),
            "the latest settings spawn a rebuild"
        );
    }

    wait(&mut engine);
    engine.ensure_negative(&a, &s3, base, false, gpu, &jobs, &mut out);
    assert_eq!(installed(&engine), want3);
}

#[test]
fn invalidate_on_same_settings_rebuilds() {
    let jobs = Jobs::headless();
    let a = source(1);
    let s = Settings::default();
    let base = [0.9, 0.7, 0.5];
    let gpu = false;

    let mut engine = PreviewEngine::default();
    let mut out = PreviewUpdate::default();
    engine.ensure_negative(&a, &s, base, false, gpu, &jobs, &mut out);

    engine.invalidate();
    engine.ensure_negative(&a, &s, base, false, gpu, &jobs, &mut out);
    assert_eq!(installed(&engine), expected(&a, &s, base));

    wait(&mut engine);
    engine.ensure_negative(&a, &s, base, false, gpu, &jobs, &mut out);
    assert_eq!(installed(&engine), expected(&a, &s, base));
}

/// Protects panic recovery in the engine: reset drops every cache, keeps
/// the epoch counting and lets the next update rebuild normally.
#[test]
fn reset_clears_caches_and_epoch_keeps_counting() {
    let jobs = Jobs::headless();
    let mut img = (*source(1)).clone();
    img.info.full_width = img.width;
    img.info.full_height = img.height;
    let src = Arc::new(img);
    let frame = frame();
    let settings = Settings::default();
    let baseline = Settings::default();

    let mut engine = PreviewEngine::default();
    let out = engine.update(
        PreviewRequest {
            src: &src,
            frame: &frame,
            settings: &settings,
            baseline: Some(&baseline),
            dragging: false,
            cropping: false,
            before: false,
            split: true,
            clip_view: ClipView::default(),
            gpu: false,
        },
        &jobs,
    );
    assert!(out.preview.is_some(), "the first update renders");
    let epoch_after_update = engine.epoch;
    assert!(engine.neg.is_some() && !engine.px.is_empty());

    engine.reset();
    assert!(engine.neg.is_none(), "reset drops the negative");
    assert!(engine.neg_job.is_none() && engine.neg_ready.is_none());
    assert!(engine.neg_key.is_none(), "reset drops the cache keys");
    assert!(engine.size.is_none());
    assert!(engine.px.is_empty() && engine.px_size == [0, 0]);
    assert!(engine.gpu_neg.is_none() && engine.gpu_view.is_none());
    assert!(!engine.hist_frozen && engine.curves.is_empty());
    assert!(engine.dirty, "reset marks the engine dirty");
    assert!(
        engine.epoch > epoch_after_update,
        "reset advances the epoch"
    );
    let epoch_after_reset = engine.epoch;
    engine.reset();
    assert!(
        engine.epoch > epoch_after_reset,
        "every reset advances the epoch"
    );

    let out = engine.update(
        PreviewRequest {
            src: &src,
            frame: &frame,
            settings: &settings,
            baseline: Some(&baseline),
            dragging: false,
            cropping: false,
            before: false,
            split: true,
            clip_view: ClipView::default(),
            gpu: false,
        },
        &jobs,
    );
    let preview = out.preview.as_ref().expect("an update after reset renders");
    assert_eq!((preview.width, preview.height), (64, 48));
    assert_eq!(preview.rgb.len(), 64 * 48 * 3);
    assert!(engine.neg.is_some());
    assert!(engine.epoch > epoch_after_reset + 1);
}

#[test]
fn clip_overlay_marks_highlights_and_shadows() {
    let px = vec![
        [1.0, 0.2, 0.2],     // blown: a channel at full white
        [0.0, 0.001, 0.002], // blocked: every channel at the shadow floor
        [0.5, 0.5, 0.5],     // neither
        [0.999, 0.0, 0.0],   // blown at the threshold itself
        [0.002, 0.003, 0.0], // one channel above the shadow floor
        [0.998, 0.5, 0.5],   // just below the highlight threshold
    ];
    let both = ClipView {
        shadows: true,
        highlights: true,
    };
    let img = clip_overlay(&px, 6, 1, both);
    assert_eq!((img.width, img.height), (6, 1));
    assert_eq!(
        img.rgba,
        vec![
            255, 40, 40, 255, // blown: red
            40, 110, 255, 255, // blocked: blue
            0, 0, 0, 0, 255, 40, 40, 255, 0, 0, 0, 0, 0, 0, 0, 0,
        ]
    );

    let highlights_only = clip_overlay(
        &px,
        6,
        1,
        ClipView {
            shadows: false,
            highlights: true,
        },
    );
    assert_eq!(
        highlights_only.rgba,
        vec![
            255, 40, 40, 255, // blown: red
            0, 0, 0, 0, // blocked: hidden
            0, 0, 0, 0, 255, 40, 40, 255, 0, 0, 0, 0, 0, 0, 0, 0,
        ]
    );

    let shadows_only = clip_overlay(
        &px,
        6,
        1,
        ClipView {
            shadows: true,
            highlights: false,
        },
    );
    assert_eq!(
        shadows_only.rgba,
        vec![
            0, 0, 0, 0, // blown: hidden
            40, 110, 255, 255, // blocked: blue
            0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0,
        ]
    );
}

#[test]
fn update_cpu_renders_preview_histogram_and_split_before() {
    let jobs = Jobs::headless();
    let mut img = (*source(1)).clone();
    img.info.full_width = img.width;
    img.info.full_height = img.height;
    let src = Arc::new(img);
    let frame = frame();
    let settings = Settings::default();
    let baseline = Settings::default();

    let mut engine = PreviewEngine::default();
    let out = engine.update(
        PreviewRequest {
            src: &src,
            frame: &frame,
            settings: &settings,
            baseline: Some(&baseline),
            dragging: false,
            cropping: false,
            before: false,
            split: true,
            clip_view: ClipView::default(),
            gpu: false,
        },
        &jobs,
    );

    let preview = out.preview.as_ref().expect("the CPU preview is rendered");
    assert_eq!((preview.width, preview.height), (64, 48));
    assert_eq!(preview.rgb.len(), 64 * 48 * 3);
    assert!(preview.rgb.iter().any(|v| *v > 0));
    assert!(engine.gpu_view.is_none(), "CPU mode sets no GPU view");
    // The first negative invalidates the spot map and the burn overlay.
    assert!(out.clear_spot_map);
    assert!(out.clear_burn_overlay);

    assert_eq!(engine.size, Some([64, 48]));
    assert_eq!(engine.px_size, [64, 48]);
    assert_eq!(engine.px.len(), 64 * 48);
    assert!(!engine.hist_frozen);
    // The CPU histogram samples every third pixel, three channels each.
    let sampled: u32 = engine.hist.iter().flat_map(|ch| ch.iter()).sum();
    assert_eq!(sampled, 3072);

    let before = out.before.as_ref().expect("the split before is rendered");
    assert_eq!((before.width, before.height), (64, 48));
    assert_eq!(before.rgb.len(), 64 * 48 * 3);
    assert!(!out.clear_before);
    assert!(
        matches!(out.clip, Some(None)),
        "clipping off clears the overlay"
    );
    assert!(!engine.dirty);

    // Nothing changed: the next update polls and reports nothing new.
    let out = engine.update(
        PreviewRequest {
            src: &src,
            frame: &frame,
            settings: &settings,
            baseline: Some(&baseline),
            dragging: false,
            cropping: false,
            before: false,
            split: true,
            clip_view: ClipView::default(),
            gpu: false,
        },
        &jobs,
    );
    assert!(out.preview.is_none());
    assert!(out.before.is_none());
    assert!(!out.clear_before);
    assert!(out.clip.is_none(), "the installed overlay is kept");
}
