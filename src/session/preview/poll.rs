use std::sync::mpsc::TryRecvError;

use super::{PreviewEngine, PreviewUpdate};

impl PreviewEngine {
    pub fn invalidate(&mut self) {
        self.neg_key = None;
        self.dirty = true;
        self.epoch = self.epoch.wrapping_add(1);
    }

    /// Drop every cache and start over, for when an update was cut short by a
    /// panic. [`Self::invalidate`] is not enough then: the negative, its keys
    /// and its origin may belong to different builds. `epoch` keeps counting,
    /// so snapshot consumers still see the change.
    pub fn reset(&mut self) {
        *self = Self {
            epoch: self.epoch.wrapping_add(1),
            ..Self::default()
        };
    }

    /// Take the pool's finished work: a rebuilt negative, and the GPU mode's
    /// CPU copy for the histogram, readout and clipping overlay. Both keep
    /// showing the previously installed state until they land. A landed
    /// copy's clipping overlay is reported through `out.clip`.
    pub fn poll_jobs(&mut self, out: &mut PreviewUpdate) {
        if let Some(rx) = &self.neg_job {
            match rx.try_recv() {
                Ok(b) => {
                    self.neg_ready = Some(b);
                    self.neg_job = None;
                    self.dirty = true;
                    self.epoch = self.epoch.wrapping_add(1);
                }
                Err(TryRecvError::Disconnected) => {
                    self.neg_job = None;
                    self.neg_job_failed = true;
                    self.dirty = true;
                    self.epoch = self.epoch.wrapping_add(1);
                }
                Err(TryRecvError::Empty) => {}
            }
        }
        if let Some(rx) = &self.hist_job {
            match rx.try_recv() {
                Ok(c) => {
                    self.px = c.px;
                    self.px_size = [c.w, c.h];
                    self.hist = c.hist;
                    out.clip = Some(c.clip);
                    self.hist_job = None;
                    if self.hist_again {
                        self.hist_again = false;
                        self.dirty = true;
                    }
                    self.epoch = self.epoch.wrapping_add(1);
                }
                Err(TryRecvError::Disconnected) => {
                    self.hist_job = None;
                    self.dirty = true;
                    self.epoch = self.epoch.wrapping_add(1);
                }
                Err(TryRecvError::Empty) => {}
            }
        }
    }
}
