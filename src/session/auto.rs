//! Work the session does by itself: new frames are cropped and converted as
//! their proxies load, then balanced together as a roll, and exports wait
//! for their frame's conversion.

use std::path::PathBuf;

use crate::engine::settings::Source;

use super::Session;
use super::events::SessionEvent;
use super::jobs::{self, ConvertItem};
use super::types::{AutoConvert, ProxyState, RollPass};

/// Frames queued for longer than this are converted even if the batch
/// isn't full.
const BATCH_WAIT: f64 = 0.25;
const BATCH_SIZE: usize = 8;

impl Session {
    /// Frames waiting for the next automatic batch.
    fn auto_queued(&self) -> Vec<usize> {
        (0..self.frames.len())
            .filter(|&i| self.frames[i].auto == AutoConvert::Queued)
            .collect()
    }

    /// Frames are queued for, or in, an automatic conversion, or the roll
    /// pass runs.
    pub fn auto_busy(&self) -> bool {
        self.auto.roll_pass == RollPass::Running
            || self
                .frames
                .iter()
                .any(|f| f.auto == AutoConvert::Queued || f.convert_ticket.is_some_and(|t| t.auto))
    }

    /// The session has work of its own lined up that Stop would cancel.
    pub fn auto_pending(&self) -> bool {
        self.auto.roll_pass == RollPass::Running
            || self.frames.iter().any(|f| f.auto == AutoConvert::Queued)
    }

    /// A proxy arrived (or a conversion came back stale): queue the frame if
    /// it converts automatically and nothing is converting it already.
    pub fn auto_queue(&mut self, i: usize) {
        if self.auto.awaiting_film_dialog {
            return;
        }
        let f = &mut self.frames[i];
        if self.defaults.manual_convert
            || f.auto != AutoConvert::On
            || f.sc.is_converted()
            || f.convert_ticket.is_some()
            || matches!(f.proxy, ProxyState::Failed(_))
        {
            return;
        }
        f.auto = AutoConvert::Queued;
        self.auto.queued_since.get_or_insert(self.time);
    }

    /// The first-open Film & Roll dialog closed: let automatic conversion
    /// start for every frame whose proxy is already loaded (later proxies
    /// queue themselves when they arrive).
    pub fn dismiss_film_dialog(&mut self) {
        if !self.auto.awaiting_film_dialog {
            return;
        }
        self.auto.awaiting_film_dialog = false;
        for i in 0..self.frames.len() {
            if matches!(self.frames[i].proxy, ProxyState::Ready(_)) {
                self.auto_queue(i);
            }
        }
        if self.frames.iter().any(|f| f.auto == AutoConvert::Queued) {
            // Closing the dialog is an explicit go-ahead: skip the batch wait.
            self.auto.queued_since = Some(self.time - BATCH_WAIT - 1.0);
        }
    }

    /// Whether every frame the grid shows has its proxy (or failed to load).
    fn visible_loaded(&self, visible: &[usize]) -> bool {
        visible.iter().all(|&i| {
            self.frames
                .get(i)
                .is_none_or(|f| !matches!(f.proxy, ProxyState::NotLoaded | ProxyState::Loading))
        })
    }

    /// Run queued conversions in batches, then the roll pass once the
    /// whole folder has loaded.
    pub fn auto_tick(&mut self, visible: &[usize]) {
        if self.auto.awaiting_film_dialog {
            return;
        }
        if let Some(t) = self.auto.queued_since {
            let queued = self.auto_queued();
            let due = self.time - t > BATCH_WAIT || queued.len() >= BATCH_SIZE;
            // Conversion shares the pool with decoding: let the frames on
            // screen load first.
            if queued.is_empty() {
                self.auto.queued_since = None;
            } else if due && self.visible_loaded(visible) {
                self.auto.queued_since = None;
                self.spawn_auto_convert(queued, false);
            }
        }
        if self.auto.roll_pass != RollPass::Waiting || self.defaults.manual_convert {
            return;
        }
        self.ensure_work();
        if self.work.proxy_unloaded > 0 || self.work.proxy_loading > 0 {
            return;
        }
        if self.auto_busy() {
            return;
        }
        let roll: Vec<usize> = (0..self.frames.len())
            .filter(|&i| {
                self.frames[i].auto != AutoConvert::Off && self.frames[i].sc.is_converted()
            })
            .collect();
        if roll.len() < 2 || self.single_mode {
            self.auto.roll_pass = RollPass::Done;
            return;
        }
        self.auto.roll_pass = RollPass::Running;
        self.spawn_auto_convert(roll, true);
    }

    fn spawn_auto_convert(&mut self, idx: Vec<usize>, as_roll: bool) {
        if idx.is_empty() {
            return;
        }
        let items: Vec<ConvertItem> = idx
            .iter()
            .map(|&i| {
                let f = &mut self.frames[i];
                f.sc.settings.auto_crop = true;
                f.auto = AutoConvert::On;
                self.convert_item(i, true)
            })
            .collect();
        self.convert_started(idx.len());
        self.jobs.spawn(move || jobs::convert(items, as_roll, true));
    }

    /// Count frames into the conversion progress.
    pub fn convert_started(&mut self, n: usize) {
        self.auto.progress.start(n);
    }

    /// Stop converting by itself: queued frames stay as they are. (They
    /// were never counted into the progress, so it stays as it is.)
    pub fn stop_auto(&mut self) {
        self.auto.queued_since = None;
        self.auto.roll_pass = RollPass::Done;
        for f in &mut self.frames {
            if !f.sc.is_converted() {
                f.auto = AutoConvert::Off;
            }
        }
    }

    /// A roll pass found exposures more than 1 EV apart: balance by the
    /// images instead of asking, and say so in the folder banner.
    pub fn auto_exposure_variance(
        &mut self,
        items: Vec<ConvertItem>,
        spread: f64,
    ) -> Option<Vec<ConvertItem>> {
        if self.auto.roll_pass != RollPass::Running || !items.iter().all(|it| it.auto) {
            return Some(items);
        }
        self.auto.exposure_note = Some(spread);
        self.convert_started(items.len());
        self.jobs.spawn(move || jobs::convert(items, true, false));
        None
    }

    /// The user converted or unconverted these frames: they no longer
    /// convert by themselves (a queued one leaves the queue).
    pub fn auto_release(&mut self, idx: &[usize]) {
        for &i in idx {
            self.frames[i].auto = AutoConvert::Off;
        }
    }

    /// Set the scan source of every frame and convert them again.
    pub fn set_roll_source(&mut self, source: Source) {
        for i in 0..self.frames.len() {
            let f = &mut self.frames[i];
            f.source_auto = false;
            f.sc.settings.source = source;
            f.sc.settings.film_base = source.default_film_base();
            f.sc.analysis = None;
            f.sc.roll = None;
            f.sc.settings.use_roll = false;
            if f.auto == AutoConvert::Off {
                f.auto = AutoConvert::On;
            }
            // A conversion still running used the old source: its result
            // will be stale, and the frame queues again now.
            f.convert_ticket = None;
            self.mark_changed(i);
            if self.frames[i].proxy().is_some() {
                self.auto_queue(i);
            }
        }
        self.auto.roll_pass = RollPass::Waiting;
        self.auto.exposure_note = None;
        self.push_event(SessionEvent::InvalidateEditor);
    }

    /// A conversion of frame `i` came back after something made it stale. If
    /// no newer one is running, an automatic frame queues again; otherwise
    /// its waiting exports have nothing left to wait for and are cancelled.
    pub fn stale_conversion(&mut self, i: usize) {
        let f = &self.frames[i];
        if f.convert_ticket.is_some() || f.sc.is_converted() {
            return;
        }
        self.auto_queue(i);
        if self.frames[i].auto == AutoConvert::Queued {
            return;
        }
        let path = self.frames[i].path.clone();
        let dropped: Vec<PathBuf> = self
            .auto
            .export_waiting
            .iter()
            .filter(|(p, _, _)| *p == path)
            .map(|(p, _, _)| p.clone())
            .collect();
        if !dropped.is_empty() {
            self.auto.export_waiting.retain(|(p, _, _)| *p != path);
            self.frames[i].exporting = false;
            self.export_progress.finish(dropped.len());
            self.fail_share_sources(&dropped, "Export cancelled");
            let name = self.frames[i].name.clone();
            self.toast(
                format!("Cancelled the export of {name}: it is no longer converted"),
                true,
            );
        }
    }

    /// Start the exports whose frames are now converted.
    pub fn flush_waiting_exports(&mut self) {
        let waiting = std::mem::take(&mut self.auto.export_waiting);
        for (path, target, ex) in waiting {
            match self.index_of(&path) {
                Some(i) if self.frames[i].sc.is_converted() => self.spawn_export(i, target, ex),
                // The frame can't be read: the conversion reported it already.
                Some(i) if matches!(self.frames[i].proxy, ProxyState::Failed(_)) => {
                    self.frames[i].exporting = false;
                    self.export_progress.finish(1);
                    self.fail_share_sources(&[path], "The frame could not be read");
                }
                Some(_) => self.auto.export_waiting.push((path, target, ex)),
                // The frame left with its roll: count the export out.
                None => {
                    self.export_progress.finish(1);
                    self.fail_share_sources(&[path], "Frame left the roll");
                }
            }
        }
    }
}
