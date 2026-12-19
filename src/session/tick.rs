//! Tick orchestration: one pass of background work, with every step isolated
//! so a failing step cannot skip the rest (especially autosave).

use std::any::Any;
use std::panic::{AssertUnwindSafe, catch_unwind};

use super::Session;

#[cfg(test)]
thread_local! {
    static PANIC_STEP: std::cell::Cell<Option<&'static str>> =
        const { std::cell::Cell::new(None) };
}

/// Test hook: make the named tick step panic on every tick until cleared.
#[cfg(test)]
pub(crate) fn set_panic_step(name: Option<&'static str>) {
    PANIC_STEP.with(|cell| cell.set(name));
}

/// Test hook guard that clears the injected tick-step panic when dropped.
#[cfg(test)]
pub(crate) struct PanicStep;

#[cfg(test)]
impl PanicStep {
    pub(crate) fn arm(name: &'static str) -> Self {
        set_panic_step(Some(name));
        Self
    }
}

#[cfg(test)]
impl Drop for PanicStep {
    fn drop(&mut self) {
        set_panic_step(None);
    }
}

type Payload = Box<dyn Any + Send + 'static>;

impl Session {
    /// Advance background orchestration: drain finished jobs, pump proxy/export
    /// queues, run auto-conversion, schedule dirty thumbnails, and autosave.
    ///
    /// Each step runs under its own `catch_unwind` so a panicked step cannot
    /// skip the steps after it, in particular autosave. The first panic is
    /// re-raised after the revision bump so the caller's guard reports it.
    pub fn tick(&mut self, visible_frames: &[usize], negatives_shown: bool) {
        let events_before = self.events.len();
        let toasts_changed = self.prune_toasts();
        self.ensure_work();
        let mut first_panic: Option<Payload> = None;
        self.run_step("poll_jobs", |s| s.poll_jobs(), &mut first_panic);
        self.run_step(
            "pump_thumbs",
            |s| s.pump_thumbs(visible_frames),
            &mut first_panic,
        );
        self.run_step(
            "pump_proxies",
            |s| s.pump_proxies(visible_frames),
            &mut first_panic,
        );
        self.run_step("pump_exports", |s| s.pump_exports(), &mut first_panic);
        self.run_step(
            "auto_tick",
            |s| s.auto_tick(visible_frames),
            &mut first_panic,
        );
        self.run_step("render_thumbs", |s| s.render_thumbs(), &mut first_panic);
        self.run_step(
            "render_negative_thumbs",
            |s| s.render_negative_thumbs(negatives_shown),
            &mut first_panic,
        );
        self.run_step("autosave", |s| s.autosave(), &mut first_panic);
        if self.events.len() > events_before || self.needs_repaint() || toasts_changed {
            self.bump_revision();
        }
        if let Some(payload) = first_panic {
            std::panic::resume_unwind(payload);
        }
    }

    fn run_step(
        &mut self,
        name: &str,
        step: impl FnOnce(&mut Self),
        first_panic: &mut Option<Payload>,
    ) {
        #[cfg(not(test))]
        let _ = name;
        let result = catch_unwind(AssertUnwindSafe(|| {
            #[cfg(test)]
            if PANIC_STEP.with(|cell| cell.get()) == Some(name) {
                panic!("injected tick step panic: {name}");
            }
            step(self);
        }));
        if let Err(payload) = result {
            if first_panic.is_none() {
                *first_panic = Some(payload);
            }
            // A panicked step may have left the cached tallies half updated.
            self.recompute_work();
        }
    }
}
