//! Panic guards for the C entry points. Unwinding out of an `extern "C"`
//! function aborts the whole app, so every `nlp_*` function runs its body
//! through one of these and answers a panic with the failure value it
//! already had. Relies on `panic = "unwind"` (the default) in every profile.

use std::ffi::c_void;
use std::panic::{AssertUnwindSafe, catch_unwind};

use super::{FfiHandle, handle_mut, handle_ref};

/// Shown when a guarded call panicked; one live toast covers a burst.
pub(crate) const PANIC_TOAST: &str =
    "Something went wrong. If it keeps happening, restart the app.";

/// Run `f`, or return `fallback()` if it panics. For entry points without a
/// session handle.
pub(crate) fn guard<T>(fallback: impl FnOnce() -> T, f: impl FnOnce() -> T) -> T {
    caught(f).unwrap_or_else(fallback)
}

/// Run `f` on a handle it only reads. A null handle or a panic returns
/// `fallback()`; a panic also raises the toast.
/// # Safety
/// `h` must be null or a live handle not aliased elsewhere.
pub(crate) unsafe fn guard_ref<T>(
    h: *const FfiHandle,
    fallback: impl FnOnce() -> T,
    f: impl FnOnce(&FfiHandle) -> T,
) -> T {
    // SAFETY: forwarded from this function's contract.
    let Some(handle) = (unsafe { handle_ref(h) }) else {
        return fallback();
    };
    caught(|| f(handle)).unwrap_or_else(|| {
        // SAFETY: `handle` is no longer used, and live handles come from
        // `Box::into_raw`, so writing through the pointer is allowed.
        unsafe { recover(h.cast_mut(), |_| {}) };
        fallback()
    })
}

/// Run `f` on a handle it may change. A panic can leave the session between
/// two steps, so besides the toast the preview is marked stale and rebuilt
/// from the frame's settings by the next update.
/// # Safety
/// `h` must be null or a live handle not aliased elsewhere.
pub(crate) unsafe fn guard_mut<T>(
    h: *mut FfiHandle,
    fallback: impl FnOnce() -> T,
    f: impl FnOnce(&mut FfiHandle) -> T,
) -> T {
    // SAFETY: forwarded from this function's contract.
    unsafe {
        guard_with(
            h,
            fallback,
            |handle| {
                handle.preview.invalidate();
                handle.last_preview_key = None;
            },
            f,
        )
    }
}

/// [`guard_mut`] for a call that only touches the session. A panic still
/// raises the toast, but the preview is left alone: `nlp_tick` never touches
/// the preview, and invalidating it here would make the rebuilt preview wake
/// the app into another panicking tick, forever.
/// # Safety
/// `h` must be null or a live handle not aliased elsewhere.
pub(crate) unsafe fn guard_session<T>(
    h: *mut FfiHandle,
    fallback: impl FnOnce() -> T,
    f: impl FnOnce(&mut FfiHandle) -> T,
) -> T {
    // SAFETY: forwarded from this function's contract.
    unsafe { guard_with(h, fallback, |_| {}, f) }
}

/// [`guard_mut`] for a call that rebuilds the preview itself: a panic there
/// can leave its caches contradicting each other, so they are all dropped.
/// # Safety
/// `h` must be null or a live handle not aliased elsewhere.
pub(crate) unsafe fn guard_preview<T>(
    h: *mut FfiHandle,
    fallback: impl FnOnce() -> T,
    f: impl FnOnce(&mut FfiHandle) -> T,
) -> T {
    // SAFETY: forwarded from this function's contract.
    unsafe {
        guard_with(
            h,
            fallback,
            |handle| {
                handle.preview.reset();
                handle.last_preview_key = None;
            },
            f,
        )
    }
}

unsafe fn guard_with<T>(
    h: *mut FfiHandle,
    fallback: impl FnOnce() -> T,
    repair: impl FnOnce(&mut FfiHandle),
    f: impl FnOnce(&mut FfiHandle) -> T,
) -> T {
    // SAFETY: forwarded from this function's contract.
    let Some(handle) = (unsafe { handle_mut(h) }) else {
        return fallback();
    };
    caught(|| f(handle)).unwrap_or_else(|| {
        // SAFETY: `handle` is no longer used.
        unsafe { recover(h, repair) };
        fallback()
    })
}

fn caught<T>(f: impl FnOnce() -> T) -> Option<T> {
    catch_unwind(AssertUnwindSafe(|| {
        #[cfg(test)]
        inject::fire();
        f()
    }))
    .ok()
}

/// Repair the handle after a panic and tell the user. Guarded too, so a
/// second panic in here still can't reach the caller.
/// # Safety
/// `h` must be a live handle not aliased elsewhere.
unsafe fn recover(h: *mut FfiHandle, repair: impl FnOnce(&mut FfiHandle)) {
    let _ = catch_unwind(AssertUnwindSafe(|| {
        // SAFETY: forwarded from this function's contract.
        let handle = unsafe { &mut *h };
        repair(handle);
        let shown = handle
            .session
            .toasts
            .iter()
            .any(|t| t.text == PANIC_TOAST && t.until > handle.session.time);
        if !shown {
            handle.session.toast(PANIC_TOAST, true);
        }
        handle.session.bump_revision();
        // Ask for a tick so the toast is fetched. Only for a new toast: a call
        // that panics on every tick must not keep waking the app.
        if !shown
            && let Ok(slot) = handle.wake_cb.lock()
            && let Some((cb, ctx)) = *slot
        {
            cb(ctx as *mut c_void);
        }
    }));
}

/// Test hook: make the next guarded body on this thread panic.
#[cfg(test)]
pub(crate) mod inject {
    use std::cell::Cell;

    thread_local!(static ARMED: Cell<bool> = const { Cell::new(false) });

    pub(crate) fn arm() {
        ARMED.set(true);
    }

    /// Whether an armed panic is still waiting, i.e. no guard ran.
    pub(crate) fn armed() -> bool {
        ARMED.get()
    }

    pub(super) fn fire() {
        if ARMED.take() {
            panic!("injected panic");
        }
    }
}
