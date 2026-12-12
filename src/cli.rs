//! Headless batch mode: `nlp_studio convert [options] <files…>`.

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};

use anyhow::{Context, Result, bail};
use rayon::prelude::*;

use crate::engine::batch::{self, BatchOptions, BatchOutcome, ExposurePolicy, FrameInput};
use crate::engine::settings::{
    CropAspect, ExportFormat, ExportSettings, Lut, RollMode, ToneProfile, WbMode,
};
use crate::engine::sidecar::{self, Sidecar};
use crate::engine::{decode, export};

const HELP: &str = "NLP Studio — negative conversion

USAGE:
  nlp_studio                          Launch the GUI
  nlp_studio convert [options] FILES  Convert negatives and write positive copies
  nlp_studio scan-prep FILES          Level + gamma 2.2 encode linear TIF scans

CONVERT OPTIONS:
  --roll               Analyse all files as one roll
  --roll-process NAME  Lab (default: density per frame) | Darkroom (one exposure)
  --tone NAME          Tone profile, e.g. \"Print - Standard\" (or Standard), \"Cinematic - Rich\"
  --wb NAME            White balance (Auto-Neutral, Kodak, Fuji, ...)
  --lut NAME           None | Natural | Frontier | Crystal | Pakon
  --crosstalk NAME     Dye crosstalk matrix: a film from crosstalk/ (e.g. kodak_gold_200,
                       \"Kodak Gold 200\"), default the generic C-41 matrix
  --crosstalk-strength PCT  Share of the crosstalk correction (default 100)
  --auto-crop          Crop and straighten each frame to its detected frame
  --aspect NAME        Crop shape for --auto-crop: Original (default), Free, 1:1, 2:3, 4:5, ...
  --flat FILE          Flat-field frame (bare light or clear film leader, shot like the negatives)
  --jpg                Write JPEG instead of 16-bit TIFF
  --hdr                Write JPEG with an HDR gain map (Ultra HDR): up to two stops
                       of extra highlight on HDR screens
  --long-edge PX       Resize so the long edge is at most PX (default: full size)
  --name TEMPLATE      File name: {name} {suffix} {n} {n:03} {stock} {iso} {date}
                       (default \"{name}{suffix}\")
  --out DIR            Output folder (default: <source>/Positives)
";

/// The bundled crosstalk matrix named `name`: its id, or its name with or
/// without the "(approx)" suffix.
fn crosstalk_id(name: &str) -> Result<String> {
    let n = name.to_ascii_lowercase();
    crate::engine::presets::crosstalk_profiles()
        .iter()
        .find(|p| {
            let l = p.name.to_ascii_lowercase();
            p.id == n || l == n || l.trim_end_matches(" (approx)") == n
        })
        .map(|p| p.id.to_string())
        .with_context(|| format!("unknown crosstalk matrix '{name}'"))
}

/// The first choice whose label is `name`, starts with `name` and a space
/// ("Lab" for "Lab (per frame)") or ends with a space and `name` ("Rich"
/// for "Cinematic - Rich").
fn find<T: Copy>(all: &[T], label: impl Fn(T) -> &'static str, name: &str) -> Result<T> {
    let n = name.to_ascii_lowercase();
    all.iter()
        .copied()
        .find(|v| {
            let l = label(*v).to_ascii_lowercase();
            l == n || l.starts_with(&format!("{n} ")) || l.ends_with(&format!(" {n}"))
        })
        .with_context(|| format!("unknown value '{name}'"))
}

pub fn run(args: Vec<String>) -> Result<()> {
    let mut it = args.into_iter();
    let cmd = it.next().unwrap_or_default();
    match cmd.as_str() {
        "convert" => convert(it.collect()),
        "scan-prep" => {
            for f in it {
                println!("{}", export::tif_scan_prep(Path::new(&f))?.display());
            }
            Ok(())
        }
        "synth" => {
            let out = it.next().unwrap_or_else(|| "synthetic-negative.tif".into());
            synth_negative(
                Path::new(&out),
                it.next().map(|v| v.parse().unwrap_or(0.0)).unwrap_or(0.0),
            )
        }
        _ => {
            print!("{HELP}");
            Ok(())
        }
    }
}

fn convert(args: Vec<String>) -> Result<()> {
    let mut s = sidecar::load_defaults().settings;
    let mut ex = ExportSettings {
        format: ExportFormat::Tiff,
        ..Default::default()
    };
    let mut roll = false;
    let mut out: Option<PathBuf> = None;
    let mut files = Vec::new();
    let mut i = 0;
    while i < args.len() {
        let a = &args[i];
        let mut val = || {
            i += 1;
            args.get(i).cloned().context("missing option value")
        };
        match a.as_str() {
            "--roll" => roll = true,
            "--roll-process" => s.roll_mode = find(RollMode::ALL, RollMode::label, &val()?)?,
            "--tone" => {
                // "LAB - …" is what the Print profiles used to be called.
                let name = val()?.to_ascii_lowercase().replace("lab - ", "print - ");
                s.tone_profile = find(ToneProfile::ALL, ToneProfile::label, &name)?
            }
            "--wb" => s.wb_mode = find(WbMode::ALL, WbMode::label, &val()?)?,
            "--lut" => s.lut = find(Lut::ALL, Lut::label, &val()?)?,
            "--crosstalk" => s.crosstalk = crosstalk_id(&val()?)?,
            "--crosstalk-strength" => s.crosstalk_strength = val()?.parse()?,
            "--auto-crop" => s.auto_crop = true,
            "--aspect" => s.crop_aspect = find(CropAspect::ALL, CropAspect::label, &val()?)?,
            "--flat" => s.flat_field = Some(PathBuf::from(val()?)),
            "--jpg" => ex.format = ExportFormat::Jpeg,
            "--hdr" => {
                ex.format = ExportFormat::Jpeg;
                ex.hdr = true;
            }
            "--long-edge" => ex.long_edge = val()?.parse()?,
            "--name" => ex.name_template = val()?,
            "--out" => out = Some(PathBuf::from(val()?)),
            f if f.starts_with("--") => bail!("unknown option {f}\n{HELP}"),
            f => files.push(PathBuf::from(f)),
        }
        i += 1;
    }
    if files.is_empty() {
        bail!("no input files\n{HELP}");
    }
    // Analyse every frame on its proxy.
    let inputs: Vec<FrameInput> = files
        .par_iter()
        .map(|f| {
            let src =
                decode::load(f, Some(1024)).with_context(|| format!("load {}", f.display()))?;
            Ok(FrameInput {
                path: f.clone(),
                src: Arc::new(src),
                settings: s.clone(),
            })
        })
        .collect::<Result<_>>()?;

    let BatchOutcome::Done {
        frames: analyzed,
        roll: roll_data,
    } = batch::run(
        inputs,
        &BatchOptions {
            as_roll: roll,
            exposure: ExposurePolicy::WarnAndDrop,
            free_aspect_crop: false,
            only_uncropped: false,
            roll_id: format!("roll-{}", std::process::id()),
            full_excluded_paths: true,
        },
    )
    else {
        unreachable!("WarnAndDrop never pauses for exposure variance");
    };
    for af in &analyzed {
        if af.edge_missing {
            eprintln!("warning: no frame edge found in {}", af.path.display());
        }
    }
    let roll_data = roll_data.map(|r| *r);
    if let Some(r) = &roll_data {
        s.use_roll = true;
        if !r.excluded.is_empty() {
            println!("roll outliers excluded from aggregate: {:?}", r.excluded);
        }
    }
    if let Some(o) = &out {
        std::fs::create_dir_all(o)?;
        ex.output_dir = Some(o.clone());
    }
    // Keep film metadata already entered for each scan.
    let metas: Vec<_> = files
        .iter()
        .map(|f| sidecar::load(f).map(|sc| sc.metadata).unwrap_or_default())
        .collect();
    let items: Vec<_> = files.iter().map(PathBuf::as_path).zip(&metas).collect();
    let targets = export::batch_paths(&items, &ex);
    // Each full-resolution frame needs ~2-3 GB at peak, so export only a few
    // at a time: more in flight risks swapping, and each frame's own work
    // already uses the rayon pool.
    const EXPORT_JOBS: usize = 3;
    let n = analyzed.len();
    let slots: Vec<Mutex<Option<batch::AnalyzedFrame>>> = analyzed
        .into_iter()
        .map(|af| Mutex::new(Some(af)))
        .collect();
    // Per frame: its scan and where it was written (or why not).
    type Exported = Mutex<Option<(PathBuf, Result<PathBuf>)>>;
    let results: Vec<Exported> = (0..n).map(|_| Mutex::new(None)).collect();
    let next = AtomicUsize::new(0);
    std::thread::scope(|scope| {
        for _ in 0..EXPORT_JOBS.min(n) {
            scope.spawn(|| {
                loop {
                    let i = next.fetch_add(1, Ordering::Relaxed);
                    if i >= n {
                        break;
                    }
                    let af = slots[i]
                        .lock()
                        .expect("frame slot poisoned")
                        .take()
                        .expect("frame exported once");
                    let mut fs = af.settings;
                    fs.use_roll = s.use_roll;
                    batch::apply_auto_wb(&mut fs, &af.analysis, roll_data.as_ref());
                    let src = af.path.clone();
                    let result = export::export_frame(
                        &af.path,
                        &fs,
                        Some(&af.analysis),
                        roll_data.as_ref(),
                        &metas[i],
                        &ex,
                        &targets[i],
                    )
                    .and_then(|target| {
                        let sc = Sidecar {
                            settings: fs,
                            analysis: Some(af.analysis),
                            roll: roll_data.clone(),
                            metadata: metas[i].clone(),
                            ..Default::default()
                        };
                        sidecar::save(&af.path, &sc)?;
                        Ok(target)
                    });
                    *results[i].lock().expect("result slot poisoned") = Some((src, result));
                }
            });
        }
    });
    // Report in input order, stopping at the first error as the serial loop
    // would have. Frames after it may already have been written.
    for slot in results {
        let (path, result) = slot
            .into_inner()
            .expect("result slot poisoned")
            .expect("frame exported once");
        let target = result?;
        println!("{} -> {}", path.display(), target.display());
    }
    Ok(())
}

/// Write the physically modelled ColorChecker negative (`testchart`),
/// exposed `ev` stops over normal, as a linear-light 16-bit TIFF.
pub(crate) fn synth_negative(path: &Path, ev: f64) -> Result<()> {
    let chart = crate::engine::testchart::negative(ev);
    let src = &chart.src;
    let px: Vec<[f32; 3]> = src
        .data
        .iter()
        .map(|p| {
            crate::engine::color::mul3(&src.to_melissa, *p).map(crate::engine::color::srgb_encode)
        })
        .collect();
    let icc = crate::engine::color::icc_for(crate::engine::settings::OutputSpace::Srgb);
    export::write_tiff(
        path,
        src.width,
        src.height,
        &px,
        true,
        true,
        &icc,
        &Default::default(),
        &Default::default(),
    )?;
    println!("wrote {}", path.display());
    Ok(())
}
