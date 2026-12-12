//! Editor top bar, bottom view bar, and filmstrip.
//!
//! The view bar and the filmstrip sit under the canvas; the toolbar is the
//! frame's title bar and owns its ⋯ menu. The bars stay inherent methods on
//! `NlpApp`, so callers need no imports: `self.view_bar`, `self.filmstrip`
//! and `self.toolbar`.

mod filmstrip;
mod toolbar;
mod view_bar;
