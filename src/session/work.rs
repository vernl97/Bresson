//! Cached frame-work tallies so idle ticks can skip full frame scans, plus
//! small state-transition helpers that keep the tallies in step.

use super::Session;
use super::types::{Frame, ProxyState};

#[derive(Default, Clone, Copy, Debug)]
pub(crate) struct WorkCounts {
    pub frames_len: usize,
    /// Frames with `dirty_since.is_some()`.
    pub dirty: usize,
    /// Frames whose print thumbnail is dirty and has a source to render from.
    pub thumb_dirty: usize,
    /// Print thumbnails currently rendering on the pool.
    pub thumb_rendering: usize,
    /// Negative thumbnails waiting for a pool slot.
    pub neg_pending: usize,
    /// Negative thumbnails currently rendering on the pool.
    pub neg_rendering: usize,
    /// Proxies currently decoding.
    pub proxy_loading: usize,
    /// Proxies not requested yet.
    pub proxy_unloaded: usize,
}

impl WorkCounts {
    pub(crate) fn scan(frames: &[Frame]) -> Self {
        let mut w = Self {
            frames_len: frames.len(),
            ..Default::default()
        };
        for f in frames {
            if f.dirty_since.is_some() {
                w.dirty += 1;
            }
            let has_src = f.thumb_src.is_some();
            if has_src && f.thumb_dirty {
                w.thumb_dirty += 1;
            }
            if f.thumb_rendering {
                w.thumb_rendering += 1;
            }
            if has_src && !f.thumb_neg_ready && !f.thumb_neg_rendering {
                w.neg_pending += 1;
            }
            if f.thumb_neg_rendering {
                w.neg_rendering += 1;
            }
            match f.proxy {
                ProxyState::Loading => w.proxy_loading += 1,
                ProxyState::NotLoaded => w.proxy_unloaded += 1,
                _ => {}
            }
        }
        w
    }
}

impl Session {
    pub(crate) fn recompute_work(&mut self) {
        self.work = WorkCounts::scan(&self.frames);
    }

    /// Re-scan when the frame list was replaced or mutated directly (tests
    /// inject frames without going through `load_frames`).
    pub(crate) fn ensure_work(&mut self) {
        if self.work.frames_len != self.frames.len() {
            self.recompute_work();
        }
    }

    /// Mark frame `i` dirty, resetting its autosave timer.
    pub(crate) fn mark_frame_dirty(&mut self, i: usize) {
        let time = self.time;
        let mut added = false;
        if let Some(f) = self.frames.get_mut(i) {
            added = f.dirty_since.is_none();
            f.dirty_since = Some(time);
        }
        if added {
            self.work.dirty += 1;
        }
    }

    pub(crate) fn set_thumb_dirty(&mut self, i: usize) {
        let mut added = false;
        if let Some(f) = self.frames.get_mut(i)
            && !f.thumb_dirty
        {
            f.thumb_dirty = true;
            added = f.thumb_src.is_some();
        }
        if added {
            self.work.thumb_dirty += 1;
        }
    }

    pub(crate) fn transition_proxy(&mut self, i: usize, new: ProxyState) {
        let Some(f) = self.frames.get(i) else {
            return;
        };
        let old_loading = matches!(f.proxy, ProxyState::Loading);
        let old_unloaded = matches!(f.proxy, ProxyState::NotLoaded);
        let new_loading = matches!(&new, ProxyState::Loading);
        let new_unloaded = matches!(&new, ProxyState::NotLoaded);
        if old_loading {
            self.work.proxy_loading = self.work.proxy_loading.saturating_sub(1);
        }
        if old_unloaded {
            self.work.proxy_unloaded = self.work.proxy_unloaded.saturating_sub(1);
        }
        if new_loading {
            self.work.proxy_loading += 1;
        }
        if new_unloaded {
            self.work.proxy_unloaded += 1;
        }
        self.frames[i].proxy = new;
    }
}
