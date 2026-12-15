//! Shared batch / roll analysis pipeline used by the GUI worker, CLI, and
//! `scan_check`.

use std::path::PathBuf;
use std::sync::Arc;

use rayon::prelude::*;

use super::decode::SourceImage;
use super::frame::{self, Detected};
use super::pipeline::{self, Analysis};
use super::settings::{CropAspect, FilmBase, Settings};
use super::sidecar::RollData;

/// One frame entering [`run`].
pub struct FrameInput {
    pub path: PathBuf,
    pub src: Arc<SourceImage>,
    pub settings: Settings,
}

/// One frame produced by [`run`].
pub struct AnalyzedFrame {
    pub path: PathBuf,
    pub src: Arc<SourceImage>,
    pub settings: Settings,
    pub analysis: Analysis,
    /// The frame geometry, when auto-crop is enabled.
    pub detected: Option<Detected>,
    /// True when auto-crop ran on this frame and found no edge.
    pub edge_missing: bool,
}

/// How [`run`] reacts when frames in a roll differ by more than 1 EV.
#[derive(Clone, Copy, Debug)]
pub enum ExposurePolicy {
    /// Pause and return [`BatchOutcome::ExposureVariance`] above `limit` EV.
    PromptIfSpreadExceeds(f64),
    /// Warn on stderr above 1.0 EV and aggregate without exposure data.
    WarnAndDrop,
    /// Aggregate without exposure data.
    Ignore,
}

pub struct BatchOptions {
    pub as_roll: bool,
    pub exposure: ExposurePolicy,
    /// Detect crops free-form rather than forcing `Settings::crop_aspect`.
    pub free_aspect_crop: bool,
    /// Skip detection on frames that already carry a crop or straighten angle.
    pub only_uncropped: bool,
    pub roll_id: String,
    /// Store full display paths in `RollData::excluded` instead of file names.
    pub full_excluded_paths: bool,
}

pub enum BatchOutcome {
    Done {
        frames: Vec<AnalyzedFrame>,
        roll: Option<Box<RollData>>,
    },
    ExposureVariance {
        frames: Vec<FrameInput>,
        spread: f64,
    },
}

fn wants_crop(s: &Settings, only_uncropped: bool) -> bool {
    s.auto_crop && (!only_uncropped || (s.crop == [0.0; 4] && s.straighten == 0.0))
}

fn detect_frame(
    src: &SourceImage,
    s: &Settings,
    base: [f32; 3],
    free_aspect: bool,
) -> Option<Detected> {
    if free_aspect {
        let free = Settings {
            crop_aspect: CropAspect::Free,
            ..s.clone()
        };
        frame::detect(src, &free, base)
    } else {
        frame::detect(src, s, base)
    }
}

/// Auto-crop (if enabled), analyse every frame in parallel, and optionally
/// aggregate roll balance.
pub fn run(mut inputs: Vec<FrameInput>, opts: &BatchOptions) -> BatchOutcome {
    if inputs.is_empty() {
        return BatchOutcome::Done {
            frames: Vec::new(),
            roll: None,
        };
    }

    // Exposure metadata is known before any pixel work: a roll that will
    // pause on exposure variance can return without preparing or analysing
    // a single frame.
    let as_roll = opts.as_roll && inputs.len() > 1;
    let evs: Vec<Option<f64>> = inputs
        .iter()
        .map(|it| pipeline::frame_ev(&it.src.info))
        .collect();
    let common_ev = if !as_roll || matches!(opts.exposure, ExposurePolicy::Ignore) {
        None
    } else {
        match pipeline::common_ev_values(&evs) {
            None => None,
            Some(c) => {
                let spread = pipeline::ev_spread_values(&evs, c);
                match opts.exposure {
                    ExposurePolicy::PromptIfSpreadExceeds(limit) if spread > limit => {
                        return BatchOutcome::ExposureVariance {
                            frames: inputs,
                            spread,
                        };
                    }
                    ExposurePolicy::WarnAndDrop if spread > 1.0 => {
                        eprintln!(
                            "warning: frames differ by {spread:.1} EV in their exposure metadata; \
                             converting the roll without exposure data"
                        );
                        None
                    }
                    _ => Some(c),
                }
            }
        }
    };

    // The film base is the same before and after cropping (`auto_base` reads
    // the entire image), so estimate it once for detection, the roll and the
    // analyses alike.
    let bases: Vec<[f32; 3]> = inputs
        .par_iter()
        .map(|it| pipeline::resolve_base(&it.src, &it.settings, None))
        .collect();

    // Crop before analysing, so the analysis sees only the image. Frames whose
    // edge isn't found, or sits far from the rest, take the shared geometry.
    let found: Vec<Option<Option<Detected>>> = inputs
        .par_iter()
        .zip(bases.par_iter())
        .map(|(it, base)| {
            wants_crop(&it.settings, opts.only_uncropped)
                .then(|| detect_frame(&it.src, &it.settings, *base, opts.free_aspect_crop))
        })
        .collect();

    let shapes = frame::roll_shapes(inputs.iter().zip(&found).filter_map(|(it, f)| {
        let d = match f {
            Some(d) => *d,
            None => it.settings.auto_crop.then_some(Detected {
                crop: it.settings.crop,
                straighten: it.settings.straighten,
            }),
        };
        d.map(|d| (frame::is_landscape(&it.src, &it.settings), d))
    }));

    let mut detected = Vec::with_capacity(inputs.len());
    let mut edge_missing = Vec::with_capacity(inputs.len());
    for (it, f) in inputs.iter_mut().zip(found) {
        let shared = shapes.of(frame::is_landscape(&it.src, &it.settings));
        let settled = f.and_then(|d| frame::settle(d, shared));
        if let Some(d) = settled {
            (it.settings.crop, it.settings.straighten) = (d.crop, d.straighten);
        }
        edge_missing.push(f.is_some() && settled.is_none());
        detected.push(it.settings.auto_crop.then_some(Detected {
            crop: it.settings.crop,
            straighten: it.settings.straighten,
        }));
    }

    // Roll balance only runs for more than one frame.
    let roll_base = as_roll.then(|| pipeline::roll_base(&bases));
    let analyses: Vec<Analysis> = inputs
        .par_iter()
        .zip(bases.par_iter())
        .map(|(it, base)| {
            let base = if as_roll && it.settings.film_base == FilmBase::Auto {
                pipeline::base_at_exposure(roll_base.unwrap(), *base)
            } else {
                *base
            };
            let neg = pipeline::prepare_negative(&it.src, &it.settings, base);
            pipeline::analyze(&neg, &it.settings, base, pipeline::frame_ev(&it.src.info))
        })
        .collect();

    let roll = as_roll.then(|| {
        let (agg, excluded) = pipeline::aggregate_roll(&analyses, common_ev);
        Box::new(RollData {
            auto_wb: Some(agg.auto_wb),
            common_ev: agg.common_ev,
            id: opts.roll_id.clone(),
            levels: agg.levels,
            balance: agg.balance,
            base: roll_base.unwrap(),
            frames: inputs.len(),
            excluded: excluded
                .iter()
                .map(|&i| {
                    let p = &inputs[i].path;
                    if opts.full_excluded_paths {
                        p.display().to_string()
                    } else {
                        p.file_name()
                            .map(|n| n.to_string_lossy().to_string())
                            .unwrap_or_default()
                    }
                })
                .collect(),
        })
    });

    let frames = inputs
        .into_iter()
        .zip(analyses)
        .zip(detected)
        .zip(edge_missing)
        .map(|(((it, analysis), detected), edge_missing)| AnalyzedFrame {
            path: it.path,
            src: it.src,
            settings: it.settings,
            analysis,
            detected,
            edge_missing,
        })
        .collect();

    BatchOutcome::Done { frames, roll }
}

/// Apply the auto WB matching `s.wb_mode` for `analysis` and optional `roll`.
pub fn apply_auto_wb(s: &mut Settings, analysis: &Analysis, roll: Option<&RollData>) {
    let wb = pipeline::auto_wb_for(s, Some(analysis), roll).unwrap_or(analysis.auto_wb);
    if let Some((t, n)) = pipeline::wb_for_mode(s.wb_mode, &wb) {
        s.wb_temp = t;
        s.wb_tint = n;
    }
}
