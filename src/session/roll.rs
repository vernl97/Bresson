//! Roll metadata (`NLP/roll.json`), the Projects screen's per-roll summaries,
//! and the pure helpers behind a roll's cover and metadata line.
//!
//! This module is UI-independent: covers come back as [`RenderedImage`]s and
//! the app layer uploads them as textures.

use std::path::{Path, PathBuf};

use super::Session;
use super::events::SessionEvent;
use super::jobs::{self, JobResult};
use super::types::{RenderedImage, RollDialog, RollState, RollSummary};
use crate::engine::pipeline::{self, Renderer};
use crate::engine::settings::{FilmMetadata, OutputSpace, Source};
use crate::engine::sidecar::{self, Flag, RollInfo, Sidecar};

/// Frames on a roll's card: one large, two small.
pub const COVER_FRAMES: usize = 3;

impl RollState {
    /// Fill in a row once its summary has loaded.
    pub fn set_summary(
        &mut self,
        dir: &Path,
        exists: bool,
        info: Option<RollInfo>,
        count: usize,
        edited: Option<u64>,
    ) {
        if let Some(c) = self.summaries.get_mut(dir) {
            c.exists = exists;
            c.info = info;
            c.count = count;
            c.edited = edited;
            c.loaded = true;
        }
    }
}

/// A folder's basename, or its whole path when it has no file name.
fn folder_name(dir: &Path) -> String {
    dir.file_name()
        .map(|n| n.to_string_lossy().to_string())
        .unwrap_or_else(|| dir.display().to_string())
}

/// A roll's display name: `roll.json`'s name, or its folder's basename.
pub fn roll_name(dir: &Path, info: Option<&RollInfo>) -> String {
    info.map(|i| i.name.clone())
        .filter(|n| !n.trim().is_empty())
        .unwrap_or_else(|| folder_name(dir))
}

/// Which frames stand for a roll: `(flag, usable)` per frame, in roll order.
/// Picks come first, and the rest of the strip is filled evenly from the
/// unflagged frames. Rejected and unusable frames never show.
pub fn pick_cover(frames: &[(Flag, bool)], n: usize) -> Vec<usize> {
    let of = |flag: Flag| -> Vec<usize> {
        frames
            .iter()
            .enumerate()
            .filter(|(_, (f, usable))| *usable && *f == flag)
            .map(|(i, _)| i)
            .collect()
    };
    let spaced = |v: &[usize], n: usize| -> Vec<usize> {
        if v.len() <= n {
            return v.to_vec();
        }
        (0..n).map(|k| v[k * v.len() / n]).collect()
    };
    let mut out = spaced(&of(Flag::Pick), n);
    out.extend(spaced(&of(Flag::None), n - out.len()));
    out.sort_unstable();
    out
}

/// Put the roll's first pick in the card's large spot.
pub fn pick_leads(picked: &mut [usize], frames: &[(Flag, bool)]) {
    if let Some(p) = picked.iter().position(|&i| frames[i].0 == Flag::Pick) {
        picked[..=p].rotate_right(1);
    }
}

/// A frame as the grid renders it, from its cached thumbnail source, or for
/// the `large` spot from its cached proxy when there is one. A card is never
/// worth decoding a RAW for, so a frame with neither is left out.
fn render_cover_frame(image: &Path, sc: &Sidecar, large: bool) -> Option<RenderedImage> {
    let src = large
        .then(|| jobs::read_cached_proxy(image))
        .flatten()
        .or_else(|| jobs::read_thumb(image))?;
    let analysis = sc.analysis.as_ref()?;
    let neg = pipeline::prepare_negative(&src, &sc.settings, analysis.base);
    let levels = pipeline::levels_for(&sc.settings, Some(analysis), sc.roll.as_ref());
    let r = Renderer::new(&sc.settings, levels.as_ref(), OutputSpace::Srgb);
    Some(RenderedImage::from_linear_rgb(
        &r.render(&neg, 0.0),
        neg.width,
        neg.height,
    ))
}

/// "Today", "3 days ago", … for a time `secs` ago.
pub fn time_ago(secs: u64) -> String {
    const DAY: u64 = 86_400;
    let plural = |n: u64, unit: &str| format!("{n} {unit}{} ago", if n == 1 { "" } else { "s" });
    match secs / DAY {
        0 => "Today".into(),
        1 => "Yesterday".into(),
        d @ 2..=13 => plural(d, "day"),
        d @ 14..=59 => plural(d / 7, "week"),
        d @ 60..=729 => plural(d / 30, "month"),
        d => plural(d / 365, "year"),
    }
}

/// The metadata line of a Projects row.
pub fn row_meta(c: &RollSummary, now: u64) -> String {
    let mut parts: Vec<String> = Vec::new();
    if let Some(m) = c.info.as_ref().map(|i| &i.metadata) {
        if !m.film_stock.is_empty() {
            parts.push(m.film_stock.clone());
        }
        let cam = format!("{} {}", m.camera_make, m.camera_model);
        if !cam.trim().is_empty() {
            parts.push(cam.trim().to_string());
        }
    }
    if let Some(date) = c.info.as_ref().map(|i| &i.date).filter(|d| !d.is_empty()) {
        parts.push(date.clone());
    }
    parts.push(format!(
        "{} frame{}",
        c.count,
        if c.count == 1 { "" } else { "s" }
    ));
    if let Some(t) = c.edited {
        parts.push(time_ago(now.saturating_sub(t)));
    }
    parts.join(" · ")
}

impl Session {
    /// Back to the Projects list, dropping every cached row.
    pub fn show_projects(&mut self) {
        self.roll.summaries.clear();
        self.clear_all_covers();
        self.push_event(SessionEvent::ClearAllRollCovers);
        self.roll.projects_open = true;
    }

    /// Load a row's details and strip off the UI thread: the folder may be on
    /// a slow or unplugged drive.
    pub fn request_cover(&mut self, dir: &Path) {
        self.roll
            .summaries
            .insert(dir.to_path_buf(), RollSummary::default());
        let dir = dir.to_path_buf();
        let tx = self.jobs.sender();
        let wake = self.jobs.wake_handle();
        self.jobs.spawn(move || {
            let exists = dir.is_dir();
            let scans = if exists {
                jobs::folder_scans(&dir)
            } else {
                Vec::new()
            };
            let sidecars: Vec<_> = scans.iter().map(|p| sidecar::load(p)).collect();
            let edited = scans
                .iter()
                .filter_map(|p| {
                    std::fs::metadata(sidecar::sidecar_path(p))
                        .ok()?
                        .modified()
                        .ok()
                })
                .max()
                .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
                .map(|d| d.as_secs());
            let _ = tx.send(JobResult::RollSummary {
                dir: dir.clone(),
                exists,
                info: sidecar::load_roll_info(&dir),
                count: scans.len(),
                edited,
            });
            (wake)();
            let candidates: Vec<(Flag, bool)> = scans
                .iter()
                .zip(&sidecars)
                .map(|(p, sc)| match sc {
                    Some(sc) => (
                        sc.flag,
                        sc.is_converted() && sidecar::thumb_path(p).is_some_and(|t| t.exists()),
                    ),
                    None => (Flag::None, false),
                })
                .collect();
            let mut picked = pick_cover(&candidates, COVER_FRAMES);
            pick_leads(&mut picked, &candidates);
            let frames = picked
                .into_iter()
                .enumerate()
                .filter_map(|(k, i)| render_cover_frame(&scans[i], sidecars[i].as_ref()?, k == 0))
                .collect();
            JobResult::RollCover { dir, frames }
        });
    }

    /// Open the roll info dialog for `dir`, pre-filled from its `roll.json`.
    pub fn open_roll_dialog(&mut self, dir: &Path, new: bool) {
        let info = self.roll.info.clone().unwrap_or_else(|| RollInfo {
            name: folder_name(dir),
            ..Default::default()
        });
        let source = self
            .main_source()
            .filter(|_| self.folder.as_deref() == Some(dir));
        self.roll.dialog = Some(RollDialog {
            dir: dir.to_path_buf(),
            info,
            new,
            source,
        });
    }

    /// Show the "New roll" banner for a folder opened for the first time.
    pub fn offer_new_roll(&mut self, dir: &Path) {
        self.roll.banner = Some(RollDialog {
            dir: dir.to_path_buf(),
            info: RollInfo {
                name: folder_name(dir),
                ..Default::default()
            },
            new: true,
            source: None,
        });
    }

    /// The open roll's custom export folder.
    pub fn roll_export_dir(&self) -> Option<PathBuf> {
        self.roll.info.as_ref().and_then(|r| r.export_dir.clone())
    }

    /// Remember a custom export folder (`None`: next to the scans), with the
    /// roll when a folder is open, else as the app default.
    pub fn set_export_dir(&mut self, dir: Option<PathBuf>) {
        match self.folder.clone().filter(|_| !self.single_mode) {
            Some(f) => {
                let mut info = self.roll.info.clone().unwrap_or_else(|| RollInfo {
                    name: folder_name(&f),
                    ..Default::default()
                });
                info.export_dir = dir;
                self.save_roll_info(&f, info);
                self.defaults.export.output_dir = None;
            }
            None => self.defaults.export.output_dir = dir,
        }
        self.save_defaults();
    }

    /// Write the roll info and give it to frames without film details of their own.
    pub fn save_roll_info(&mut self, dir: &Path, mut info: RollInfo) {
        if info.created == 0 {
            info.created = std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map_or(0, |d| d.as_secs());
        }
        if let Err(e) = sidecar::save_roll_info(dir, &info) {
            self.toast(format!("Could not save roll info: {e}"), true);
            return;
        }
        let old = self
            .roll
            .info
            .as_ref()
            .map(|r| r.metadata.clone())
            .unwrap_or_default();
        // A stock from the list also selects that film's crosstalk matrix.
        let crosstalk = (info.metadata.film_stock != old.film_stock)
            .then(|| crate::engine::presets::crosstalk_id_for_stock(&info.metadata.film_stock))
            .flatten();
        for f in &mut self.frames {
            if f.sc.metadata == FilmMetadata::default() || f.sc.metadata == old {
                f.sc.metadata = info.metadata.clone();
                f.dirty_since = Some(self.time);
                if let Some(id) = crosstalk {
                    f.sc.settings.crosstalk = id.to_string();
                    f.thumb_dirty = true;
                }
            }
        }
        if crosstalk.is_some() {
            // The frame open in the editor re-prepares with the new matrix.
            self.push_event(SessionEvent::InvalidateEditor);
        }
        self.roll.summaries.remove(dir);
        self.clear_covers(dir);
        self.push_event(SessionEvent::ClearRollCover {
            dir: dir.to_path_buf(),
        });
        self.roll.info = Some(info);
    }

    /// Save the roll dialog; a changed scan source converts the whole roll again.
    pub fn confirm_roll_dialog(&mut self, dir: PathBuf, info: RollInfo, source: Option<Source>) {
        self.save_roll_info(&dir, info);
        if let Some(source) = source.filter(|&s| Some(s) != self.main_source()) {
            self.set_roll_source(source);
        }
    }

    /// Skipping the first-open dialog still writes the roll, so it doesn't come back.
    pub fn dismiss_new_roll_dialog(&mut self, dir: &Path) {
        let info = RollInfo {
            name: folder_name(dir),
            ..Default::default()
        };
        self.save_roll_info(dir, info);
    }

    /// Take a roll off the Projects list and forget its folder.
    pub fn remove_project(&mut self, dir: &Path) {
        let name = self
            .roll
            .summaries
            .get(dir)
            .and_then(|c| c.info.as_ref())
            .map_or_else(|| folder_name(dir), |i| roll_name(dir, Some(i)));
        sidecar::forget_project(&mut self.defaults, dir);
        self.roll.summaries.remove(dir);
        self.clear_covers(dir);
        self.push_event(SessionEvent::ClearRollCover {
            dir: dir.to_path_buf(),
        });
        self.save_defaults();
        self.toast(format!("Removed {name} from the list"), false);
    }

    /// A roll's folder moved: `new` takes the place of `old` in Projects.
    pub fn relocate_project(&mut self, old: &Path, new: &Path) {
        sidecar::relocate_project(&mut self.defaults, old, new);
        self.roll.summaries.remove(old);
        self.roll.summaries.remove(new);
        self.clear_covers(old);
        self.clear_covers(new);
        self.push_event(SessionEvent::ClearRollCover {
            dir: old.to_path_buf(),
        });
        self.push_event(SessionEvent::ClearRollCover {
            dir: new.to_path_buf(),
        });
        self.save_defaults();
    }
}
