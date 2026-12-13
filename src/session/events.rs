//! Messages sent from background work back to the session.
//!
//! Events are the only way a worker touches session state: it renders pixels
//! or loads a source, then hands the result over as an event. The enum has no
//! windowing dependencies, so workers and session logic run without a UI while
//! the app layer decides how to display each result.

use std::path::PathBuf;
use std::sync::Arc;

use crate::engine::decode::SourceImage;

use super::types::RenderedImage;

/// A notification from a background job or the app shell.
pub enum SessionEvent {
    /// A grid thumbnail finished: `negative` when it shows the scanned negative.
    ThumbRendered {
        path: PathBuf,
        negative: bool,
        image: RenderedImage,
    },
    /// The frame is no longer shown as a negative: drop its negative thumbnail.
    ClearNegativeThumb { path: PathBuf },
    /// The Projects screen's mosaic for a roll finished rendering.
    RollCoverRendered {
        dir: PathBuf,
        frames: Vec<RenderedImage>,
    },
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
        result: Result<Arc<SourceImage>, String>,
    },
    /// The editor's edits were committed for a frame.
    EditorCommitted { path: PathBuf },
    /// The editor closed; `reset` clears per-photo state such as the epoch.
    EditorClosed { reset: bool },
    /// The editor's outputs are stale and should be rebuilt from the frame.
    InvalidateEditor,
    /// Scroll the grid so the given frame is visible.
    ScrollGridTo(usize),
    /// The open roll changed: filters, cells and selection reset.
    ResetGridForRoll,
    /// Drop every frame texture, for example when closing a folder.
    ClearAllFrameTextures,
}
