use std::path::{Path, PathBuf};

use crate::engine::settings::{FilmMetadata, Source};
use crate::engine::sidecar::{self, Flag, RollInfo};
use crate::session::Session;
use crate::session::events::SessionEvent;
use crate::session::jobs::{self, JobResult};
use crate::session::types::{RollDialog, RollSummary};

use super::{COVER_FRAMES, folder_name, pick_cover, pick_leads, render_cover_frame, roll_name};

impl Session {
    pub fn show_projects(&mut self) {
        self.roll.summaries.clear();
        self.clear_all_covers();
        self.push_event(SessionEvent::ClearAllRollCovers);
        self.roll.projects_open = true;
    }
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
            use rayon::prelude::*;
            let summaries: Vec<(Flag, bool, Option<u64>)> = scans
                .par_iter()
                .map(|p| {
                    let summary = sidecar::load_summary(p);
                    let edited = std::fs::metadata(sidecar::sidecar_path(p))
                        .ok()
                        .and_then(|t| t.modified().ok())
                        .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
                        .map(|d| d.as_secs());
                    let flag = summary.map_or(Flag::None, |s| s.flag);
                    let usable = summary.is_some_and(|s| {
                        s.converted && sidecar::thumb_path(p).is_some_and(|t| t.exists())
                    });
                    (flag, usable, edited)
                })
                .collect();
            let edited = summaries.iter().filter_map(|(_, _, e)| *e).max();
            let _ = tx.send(JobResult::RollSummary {
                dir: dir.clone(),
                exists,
                info: sidecar::load_roll_info(&dir),
                count: scans.len(),
                edited,
            });
            (wake)();
            let candidates: Vec<(Flag, bool)> = summaries
                .iter()
                .map(|&(flag, usable, _)| (flag, usable))
                .collect();
            let mut picked = pick_cover(&candidates, COVER_FRAMES);
            pick_leads(&mut picked, &candidates);
            let frames = picked
                .into_par_iter()
                .enumerate()
                .filter_map(|(k, i)| {
                    let sc = sidecar::load(&scans[i])?;
                    render_cover_frame(&scans[i], &sc, k == 0)
                })
                .collect();
            JobResult::RollCover { dir, frames }
        });
    }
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
        for i in 0..self.frames.len() {
            let f = &mut self.frames[i];
            if f.sc.metadata == FilmMetadata::default() || f.sc.metadata == old {
                f.sc.metadata = info.metadata.clone();
                if let Some(id) = crosstalk {
                    f.sc.settings.crosstalk = id.to_string();
                }
                self.mark_frame_dirty(i);
                if crosstalk.is_some() {
                    self.set_thumb_dirty(i);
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
    pub fn confirm_roll_dialog(&mut self, dir: PathBuf, info: RollInfo, source: Option<Source>) {
        self.save_roll_info(&dir, info);
        if let Some(source) = source.filter(|&s| Some(s) != self.main_source()) {
            self.set_roll_source(source);
        }
    }
    pub fn dismiss_new_roll_dialog(&mut self, dir: &Path) {
        self.save_roll_info(
            dir,
            RollInfo {
                name: folder_name(dir),
                ..Default::default()
            },
        );
    }
    pub fn remove_project(&mut self, dir: &Path) {
        let info = self.roll.summaries.get(dir).and_then(|c| c.info.as_ref());
        let name = info.map_or_else(|| folder_name(dir), |i| roll_name(dir, Some(i)));
        sidecar::forget_project(&mut self.defaults, dir);
        self.roll.summaries.remove(dir);
        self.clear_covers(dir);
        self.push_event(SessionEvent::ClearRollCover {
            dir: dir.to_path_buf(),
        });
        self.save_defaults();
        self.toast(format!("Removed {name} from the list"), false);
    }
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
