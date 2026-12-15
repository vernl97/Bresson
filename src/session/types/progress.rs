use serde::{Deserialize, Serialize};

/// A progress bar's count over batches that may overlap.
#[derive(Default, Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Progress {
    pub total: usize,
    pub done: usize,
}

impl Progress {
    pub fn start(&mut self, n: usize) {
        if n > 0 {
            if !self.running() {
                *self = Self::default();
            }
            self.total += n;
        }
    }

    pub fn finish(&mut self, n: usize) {
        self.done += n;
        debug_assert!(
            self.done <= self.total,
            "Progress::finish: done ({}) exceeds total ({})",
            self.done,
            self.total
        );
    }

    pub fn running(&self) -> bool {
        self.done < self.total
    }

    pub fn fraction(&self) -> f32 {
        self.done.min(self.total) as f32 / self.total.max(1) as f32
    }
}
