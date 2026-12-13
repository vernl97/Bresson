use std::sync::Arc;
use std::time::{Duration, Instant};

use eframe::egui;

use super::PreviewCache;
use crate::engine::decode::SourceImage;
use crate::engine::pipeline;
use crate::engine::settings::Settings;
use crate::session::jobs::Jobs;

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

/// Poll like the app does until the in-flight rebuild lands.
fn wait(cache: &mut PreviewCache, ctx: &egui::Context) {
    let start = Instant::now();
    while start.elapsed() < Duration::from_secs(5) {
        cache.poll_jobs(ctx);
        if cache.neg_ready.is_some() || cache.neg_job.is_none() {
            return;
        }
        std::thread::sleep(Duration::from_millis(5));
    }
    panic!("the pool did not finish the negative rebuild in time");
}

fn installed(cache: &PreviewCache) -> Vec<[f32; 3]> {
    cache
        .neg
        .as_ref()
        .expect("a negative is installed")
        .data
        .clone()
}

#[test]
fn first_negative_is_built_at_once() {
    let jobs = Jobs::headless();
    let a = source(1);
    let s = Settings::default();
    let base = [0.9, 0.7, 0.5];
    let gpu = false;

    let mut cache = PreviewCache::default();
    cache.ensure_negative(&a, &s, base, false, gpu, &jobs);
    assert_eq!(installed(&cache), expected(&a, &s, base));
    assert!(cache.neg_job.is_none(), "the first negative is built here");
}

#[test]
fn a_new_image_never_shows_the_previous_one() {
    let jobs = Jobs::headless();
    let a = source(1);
    let b = source(2);
    let s = Settings::default();
    let base = [0.9, 0.7, 0.5];
    let gpu = false;

    let mut cache = PreviewCache::default();
    cache.ensure_negative(&a, &s, base, false, gpu, &jobs);
    assert_eq!(installed(&cache), expected(&a, &s, base));

    cache.invalidate();
    cache.ensure_negative(&b, &s, base, false, gpu, &jobs);
    assert_eq!(installed(&cache), expected(&b, &s, base));
    assert!(cache.neg_job.is_none(), "a new image is prepared at once");
}

#[test]
fn same_image_rebuilds_on_the_pool() {
    let ctx = egui::Context::default();
    let jobs = Jobs::headless();
    let a = source(1);
    let s = Settings::default();
    let base = [0.9, 0.7, 0.5];
    let gpu = false;

    let mut cache = PreviewCache::default();
    cache.ensure_negative(&a, &s, base, false, gpu, &jobs);

    let mut s2 = s.clone();
    s2.chroma_denoise += 40.0;
    cache.ensure_negative(&a, &s2, base, false, gpu, &jobs);
    assert_eq!(
        installed(&cache),
        expected(&a, &s, base),
        "the old negative is shown while the new one renders"
    );
    assert!(cache.neg_job.is_some(), "the rebuild runs on the pool");

    wait(&mut cache, &ctx);
    cache.ensure_negative(&a, &s2, base, false, gpu, &jobs);
    assert_eq!(installed(&cache), expected(&a, &s2, base));
}

#[test]
fn stale_rebuild_is_dropped() {
    let ctx = egui::Context::default();
    let jobs = Jobs::headless();
    let a = source(1);
    let s = Settings::default();
    let base = [0.9, 0.7, 0.5];
    let gpu = false;

    let mut cache = PreviewCache::default();
    cache.ensure_negative(&a, &s, base, false, gpu, &jobs);

    let mut s2 = s.clone();
    s2.chroma_denoise += 40.0;
    let mut s3 = s.clone();
    s3.chroma_denoise += 20.0;
    cache.ensure_negative(&a, &s2, base, false, gpu, &jobs);
    assert!(cache.neg_job.is_some());
    cache.ensure_negative(&a, &s3, base, false, gpu, &jobs);
    assert!(
        cache.neg_job.is_some(),
        "a rebuild is already in flight: no second job"
    );
    assert!(cache.neg_ready.is_none());

    wait(&mut cache, &ctx);
    cache.ensure_negative(&a, &s3, base, false, gpu, &jobs);
    let want3 = expected(&a, &s3, base);
    let now = installed(&cache);
    if now != want3 {
        assert_eq!(
            now,
            expected(&a, &s, base),
            "the s2 rebuild must not be installed"
        );
        assert!(
            cache.neg_job.is_some(),
            "the latest settings spawn a rebuild"
        );
    }

    wait(&mut cache, &ctx);
    cache.ensure_negative(&a, &s3, base, false, gpu, &jobs);
    assert_eq!(installed(&cache), want3);
}

#[test]
fn invalidate_on_same_settings_rebuilds() {
    let ctx = egui::Context::default();
    let jobs = Jobs::headless();
    let a = source(1);
    let s = Settings::default();
    let base = [0.9, 0.7, 0.5];
    let gpu = false;

    let mut cache = PreviewCache::default();
    cache.ensure_negative(&a, &s, base, false, gpu, &jobs);

    cache.invalidate();
    cache.ensure_negative(&a, &s, base, false, gpu, &jobs);
    assert_eq!(installed(&cache), expected(&a, &s, base));

    wait(&mut cache, &ctx);
    cache.ensure_negative(&a, &s, base, false, gpu, &jobs);
    assert_eq!(installed(&cache), expected(&a, &s, base));
}
