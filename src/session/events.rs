//! Messages sent from background work back to the session.
//!
//! Events are the only way a worker touches session state: it renders pixels
//! or loads a source, then hands the result over as an event. The enum has no
//! windowing dependencies, so workers and session logic run without a UI while
//! the caller decides how to display each result.

use std::path::PathBuf;

use serde::{Deserialize, Serialize};

/// A notification from a background job or the caller.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum SessionEvent {
    /// A grid thumbnail finished: `negative` when it shows the scanned negative.
    ThumbRendered {
        path: PathBuf,
        negative: bool,
        image_id: u64,
        width: usize,
        height: usize,
    },
    /// The frame is no longer shown as a negative: drop its negative thumbnail.
    ClearNegativeThumb { path: PathBuf },
    /// The Projects screen's mosaic for a roll finished rendering.
    RollCoverRendered { dir: PathBuf, image_ids: Vec<u64> },
    /// The roll's cover is no longer wanted.
    ClearRollCover { dir: PathBuf },
    /// Every cached roll cover should be dropped (for example on a refresh).
    ClearAllRollCovers,
    /// The editor opened a frame; `retry_load` asks for a fresh decode of a
    /// source whose proxy previously failed.
    EditorOpened { path: PathBuf, retry_load: bool },
    /// The editor's full-size source finished loading.
    EditorImageLoaded {
        path: PathBuf,
        ok: bool,
        error: Option<String>,
    },
    /// The editor's edits were committed for a frame.
    EditorCommitted { path: PathBuf },
    /// The editor closed; `reset` clears per-photo state such as the epoch.
    EditorClosed { reset: bool },
    /// The editor's outputs are stale and should be rebuilt from the frame.
    InvalidateEditor,
    /// Scroll the grid so the given frame is visible.
    ScrollGridTo { index: usize },
    /// The open roll changed: filters, cells and selection reset.
    ResetGridForRoll,
    /// Drop every frame texture, for example when closing a folder.
    ClearAllFrameTextures,
    /// A share export finished: `paths` are the files to hand to the macOS
    /// share service, or `error` explains why none were written.
    ShareExported {
        paths: Vec<PathBuf>,
        error: Option<String>,
    },
}
