//! Background work (decoding, analysis, export) on the rayon pool.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::mpsc::{Receiver, Sender, channel};

use crate::engine::batch::{self, BatchOptions, BatchOutcome, ExposurePolicy, FrameInput};
use crate::engine::decode::{self, SourceImage};
use crate::engine::frame::Detected;
use crate::engine::pipeline::Analysis;
use crate::engine::settings::Settings;
use crate::engine::sidecar::{self, RollData};

use super::types::{RenderedImage, THUMB_SIZE};

/// Long edge of the per-frame proxy used for thumbnails and analysis.
pub const PROXY_SIZE: usize = 1024;
/// Long edge of the editor preview.
pub const EDITOR_SIZE: usize = 2048;

/// Called when a job finishes, to wake the UI.
pub type Wake = Arc<dyn Fn() + Send + Sync>;

mod cache;
mod proxy;
#[cfg(test)]
mod tests;

pub use cache::{read_cached_proxy, read_thumb};
pub(crate) use proxy::load_proxy_and_thumb;
pub use proxy::{load_editor, load_proxy, proxy_concurrency, set_network_folder};

pub enum JobResult {
    Proxy {
        path: PathBuf,
        /// The proxy and its grid thumbnail source.
        result: Result<(Arc<SourceImage>, SourceImage), String>,
    },
    /// The cached grid thumbnail source, ahead of the proxy; `None` on a miss.
    Thumb {
        path: PathBuf,
        thumb: Option<SourceImage>,
    },
    /// A grid thumbnail rendered on the pool: the print (`negative: false`)
    /// or the scanned negative (`negative: true`).
    ThumbRendered {
        path: PathBuf,
        negative: bool,
        image: RenderedImage,
    },
    Editor {
        path: PathBuf,
        result: Result<Arc<SourceImage>, String>,
    },
    Converted {
        /// The frame geometry, for frames converted with auto-crop.
        frames: Vec<ConvertedFrame>,
        roll: Option<RollData>,
        errors: Vec<ConvertError>,
        /// The app asked for it by itself (see `auto.rs`).
        auto: bool,
    },
    Exported {
        path: PathBuf,
        result: Result<PathBuf, String>,
    },
    ContactSheet(Result<PathBuf, String>),
    /// The roll's frames differ by more than 1 EV in their exposure
    /// metadata; ask before converting without it (`L22_1`).
    ExposureVariance {
        items: Vec<ConvertItem>,
        spread: f64,
    },
    /// A roll's details for the Projects screen, ahead of its frames.
    RollSummary {
        dir: PathBuf,
        exists: bool,
        info: Option<sidecar::RollInfo>,
        count: usize,
        /// Unix seconds of the newest sidecar.
        edited: Option<u64>,
    },
    /// A few rendered frames of a roll for the Projects screen.
    RollCover {
        dir: PathBuf,
        frames: Vec<RenderedImage>,
    },
    Message(String),
}

pub struct Jobs {
    tx: Sender<JobResult>,
    pub rx: Receiver<JobResult>,
    wake: Wake,
    pub active: Arc<AtomicUsize>,
}

impl Jobs {
    pub fn new(wake: Wake) -> Self {
        let (tx, rx) = channel();
        Self {
            tx,
            rx,
            wake,
            active: Arc::new(AtomicUsize::new(0)),
        }
    }

    /// Without a UI to wake, for the headless CLI.
    #[cfg(test)]
    pub fn headless() -> Self {
        Self::new(Arc::new(|| {}))
    }

    /// For long-lived workers that report through the job channel.
    pub fn sender(&self) -> Sender<JobResult> {
        self.tx.clone()
    }

    /// A wake handle for work that runs outside [`Self::spawn`].
    pub fn wake_handle(&self) -> Wake {
        self.wake.clone()
    }

    pub fn busy(&self) -> usize {
        self.active.load(Ordering::Relaxed)
    }

    pub fn spawn(&self, f: impl FnOnce() -> JobResult + Send + 'static) {
        let tx = self.tx.clone();
        let wake = self.wake.clone();
        let active = self.active.clone();
        active.fetch_add(1, Ordering::Relaxed);
        rayon::spawn(move || {
            let r = std::panic::catch_unwind(std::panic::AssertUnwindSafe(f))
                .unwrap_or_else(|_| JobResult::Message("A background task crashed".into()));
            let _ = tx.send(r);
            active.fetch_sub(1, Ordering::Relaxed);
            (wake)();
        });
    }

    /// Run `f` on the pool for work that reports through its own channel:
    /// counted in [`Self::busy`], a panic is swallowed (the work's sender is
    /// dropped, so its receiver sees it as disconnected), then a repaint.
    pub fn spawn_detached(&self, f: impl FnOnce() + Send + 'static) {
        let wake = self.wake.clone();
        let active = self.active.clone();
        active.fetch_add(1, Ordering::Relaxed);
        rayon::spawn(move || {
            let _ = std::panic::catch_unwind(std::panic::AssertUnwindSafe(f));
            active.fetch_sub(1, Ordering::Relaxed);
            (wake)();
        });
    }
}

/// The scans a roll folder holds, in frame order.
pub fn folder_scans(dir: &Path) -> Vec<PathBuf> {
    let mut files: Vec<PathBuf> = std::fs::read_dir(dir)
        .map(|rd| {
            // `file_type` comes with the listing; `Path::is_file` is a
            // stat per entry, slow on a network drive.
            rd.filter_map(|e| e.ok())
                .filter(|e| e.file_type().is_ok_and(|t| t.is_file() || t.is_symlink()))
                .map(|e| e.path())
                .filter(|p| {
                    decode::is_folder_scan(p) && !p.to_string_lossy().ends_with("-prepped.tif")
                })
                .collect()
        })
        .unwrap_or_default();
    files.sort_by_cached_key(|p| p.file_name().map(|n| n.to_string_lossy().to_lowercase()));
    files
}

pub struct ConvertItem {
    pub path: PathBuf,
    pub proxy: Option<Arc<SourceImage>>,
    pub settings: Settings,
    /// The frame's `Frame::convert_ticket` when this conversion was asked
    /// for; the result applies only while it is still the frame's ticket.
    pub ticket: u64,
    /// An automatic conversion (see `auto.rs`), not one the user asked for.
    pub auto: bool,
}

/// A frame of a conversion that couldn't be read.
pub struct ConvertError {
    pub path: PathBuf,
    pub ticket: u64,
    pub message: String,
}

/// One frame of a finished conversion.
pub struct ConvertedFrame {
    pub path: PathBuf,
    pub ticket: u64,
    pub src: Arc<SourceImage>,
    /// `src` downscaled to the grid thumbnail size.
    pub thumb: SourceImage,
    pub analysis: Analysis,
    /// The frame geometry, for frames converted with auto-crop.
    pub detected: Option<Detected>,
}

/// Analyse frames individually or as a roll. `use_exposure` matches the
/// roll's frames by their EXIF exposure (`commonEV`).
pub fn convert(items: Vec<ConvertItem>, as_roll: bool, use_exposure: bool) -> JobResult {
    use rayon::prelude::*;
    let tickets: HashMap<PathBuf, u64> = items
        .iter()
        .map(|it| (it.path.clone(), it.ticket))
        .collect();
    let ticket = |p: &PathBuf| tickets.get(p).copied().unwrap_or_default();
    let auto = !items.is_empty() && items.iter().all(|it| it.auto);
    let loaded: Vec<Result<FrameInput, ConvertError>> = items
        .into_par_iter()
        .map(|it| {
            let src = match it.proxy {
                Some(p) => p,
                None => Arc::new(load_proxy(&it.path).map_err(|e| ConvertError {
                    message: format!("{}: {e:#}", it.path.display()),
                    path: it.path.clone(),
                    ticket: it.ticket,
                })?),
            };
            Ok(FrameInput {
                path: it.path,
                src,
                settings: it.settings,
            })
        })
        .collect();
    let mut errors = Vec::new();
    let ok: Vec<FrameInput> = loaded
        .into_iter()
        .filter_map(|r| r.map_err(|e| errors.push(e)).ok())
        .collect();
    if ok.is_empty() {
        return JobResult::Converted {
            frames: vec![],
            roll: None,
            errors,
            auto,
        };
    }
    let stamp = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    let opts = BatchOptions {
        as_roll,
        exposure: if use_exposure {
            ExposurePolicy::PromptIfSpreadExceeds(1.0)
        } else {
            ExposurePolicy::Ignore
        },
        free_aspect_crop: true,
        only_uncropped: true,
        roll_id: format!("roll-{stamp}"),
        full_excluded_paths: false,
    };
    match batch::run(ok, &opts) {
        BatchOutcome::ExposureVariance { frames, spread } => {
            let items = frames
                .into_iter()
                .map(|f| ConvertItem {
                    ticket: ticket(&f.path),
                    path: f.path,
                    proxy: Some(f.src),
                    settings: f.settings,
                    auto,
                })
                .collect();
            JobResult::ExposureVariance { items, spread }
        }
        BatchOutcome::Done { frames, roll } => {
            let frames = frames
                .into_par_iter()
                .map(|f| {
                    let (data, width, height) =
                        decode::downscale(&f.src.data, f.src.width, f.src.height, THUMB_SIZE);
                    ConvertedFrame {
                        ticket: ticket(&f.path),
                        path: f.path,
                        thumb: SourceImage {
                            data,
                            width,
                            height,
                            ..(*f.src).clone()
                        },
                        src: f.src,
                        analysis: f.analysis,
                        detected: f.detected,
                    }
                })
                .collect();
            JobResult::Converted {
                frames,
                roll: roll.map(|r| *r),
                errors,
                auto,
            }
        }
    }
}
