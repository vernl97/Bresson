//! Converting frames: the plain and roll conversions, and contact sheets.

use super::Session;
use super::events::SessionEvent;
use super::jobs::{self, JobResult};
use super::types::ConvertDialog;
use crate::engine::pipeline::{self, Renderer};
use crate::engine::settings::{ImageType, OutputSpace, Settings};
use crate::engine::sidecar;

impl Session {
    pub fn convert(&mut self, idx: Vec<usize>, as_roll: bool) {
        if idx.is_empty() {
            return;
        }
        self.auto_release(&idx);
        let items: Vec<_> = idx.iter().map(|&i| self.convert_item(i, false)).collect();
        self.convert_started(idx.len());
        self.jobs.spawn(move || jobs::convert(items, as_roll, true));
    }

    pub fn unconvert(&mut self, idx: &[usize]) {
        self.auto_release(idx);
        for &i in idx {
            let f = &mut self.frames[i];
            // A conversion still running would convert it again.
            f.convert_ticket = None;
            f.sc.analysis = None;
            f.sc.roll = None;
            f.sc.settings.use_roll = false;
            self.mark_changed(i);
        }
        self.push_event(SessionEvent::InvalidateEditor);
    }

    /// Render the given frames (or all, if empty) onto one JPEG in the
    /// project folder.
    pub fn make_contact_sheet(&mut self, idx: Vec<usize>) {
        let idx: Vec<usize> = if idx.is_empty() {
            (0..self.frames.len()).collect()
        } else {
            idx
        };
        let jobs: Vec<_> = idx
            .iter()
            .filter_map(|&i| {
                let f = &self.frames[i];
                let src = f.thumb_src.clone()?;
                Some((
                    f.name.clone(),
                    src,
                    f.sc.settings.clone(),
                    f.sc.analysis.clone(),
                    f.sc.roll.clone(),
                ))
            })
            .collect();
        let Some(first) = idx.first().map(|&i| self.frames[i].path.clone()) else {
            return;
        };
        if jobs.is_empty() {
            self.toast("Frames are still loading", true);
            return;
        }
        let dir = sidecar::project_dir(&first);
        let stem = self
            .folder
            .as_ref()
            .and_then(|f| f.file_name())
            .map(|n| n.to_string_lossy().to_string())
            .unwrap_or_else(|| "roll".into());
        let out = dir.join(format!("{stem}_contact_sheet.jpg"));
        self.jobs.spawn(move || {
            use rayon::prelude::*;
            let tiles: Vec<_> = jobs
                .into_par_iter()
                .map(|(name, src, s, a, roll)| {
                    let base = match &a {
                        Some(a) => a.base,
                        None => pipeline::resolve_base(&src, &s, None),
                    };
                    let neg = pipeline::prepare_negative(&src, &s, base);
                    let levels = pipeline::levels_for(&s, a.as_ref(), roll.as_ref());
                    let r = Renderer::new(&s, levels.as_ref(), OutputSpace::Srgb);
                    crate::engine::contact::Tile {
                        name,
                        w: neg.width,
                        h: neg.height,
                        px: r.render(&neg, 0.0),
                    }
                })
                .collect();
            let res = std::fs::create_dir_all(&dir)
                .map_err(anyhow::Error::from)
                .and_then(|_| crate::engine::contact::write_sheet(&out, &tiles))
                .map(|_| out)
                .map_err(|e| format!("{e:#}"));
            JobResult::ContactSheet(res)
        });
    }

    pub fn open_convert_dialog(&mut self, targets: Vec<usize>, as_roll: bool) {
        let Some(&first) = targets.first() else {
            return;
        };
        let settings = self
            .frames
            .get(first)
            .map_or_else(|| self.defaults.settings.clone(), |f| f.sc.settings.clone());
        self.convert_dialog = Some(ConvertDialog {
            as_roll: as_roll && targets.len() > 1,
            targets,
            settings,
        });
    }

    /// The Convert dialog for `targets`, balancing them as a roll by default
    /// only when they are the whole roll: a few frames make a poor roll.
    pub fn open_convert_for(&mut self, targets: Vec<usize>) {
        let whole = targets.len() == self.frames.len();
        self.open_convert_dialog(targets, whole);
    }

    /// Apply the dialog's options to its frames, then convert them.
    pub fn confirm_convert_dialog(&mut self, dialog: ConvertDialog) {
        for &i in &dialog.targets {
            self.apply_conversion_options(i, &dialog.settings);
        }
        self.convert(dialog.targets, dialog.as_roll);
    }

    /// Copies the Convert-dialog options into frame `i`'s settings.
    fn apply_conversion_options(&mut self, i: usize, o: &Settings) {
        let s = &mut self.frames[i].sc.settings;
        let (was_type, was_model) = (s.image_type, s.color_model);
        (s.image_type, s.source, s.color_model, s.film_base) =
            (o.image_type, o.source, o.color_model, o.film_base);
        s.flat_field = o.flat_field.clone();
        (s.crosstalk, s.crosstalk_strength) = (o.crosstalk.clone(), o.crosstalk_strength);
        (s.wb_mode, s.roll_mode, s.auto_crop) = (o.wb_mode, o.roll_mode, o.auto_crop);
        if s.image_type != was_type && s.image_type != ImageType::Negative {
            s.apply_positive_defaults();
            s.wb_mode = o.wb_mode;
        }
        if s.color_model != was_model && s.is_monochrome() {
            s.apply_mono_defaults();
            s.wb_mode = o.wb_mode;
        }
        self.mark_changed(i);
    }

    /// Continue a roll conversion that paused for an exposure-variance prompt.
    pub fn continue_exposure_variance(&mut self) {
        if let Some((items, _)) = self.exposure_prompt.take() {
            // The paused pass was counted done when it stopped: count this one in.
            self.convert_started(items.len());
            self.jobs.spawn(move || jobs::convert(items, true, false));
        }
    }

    pub fn dismiss_exposure_prompt(&mut self) {
        self.exposure_prompt = None;
    }
}
