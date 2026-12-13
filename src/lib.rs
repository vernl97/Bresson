//! NLP Studio library: pure image processing (`engine`), UI-independent
//! application session (`session`), plus optional CLI (`cli`) and egui GUI
//! (`app`) frontends.
//!
//! Build with `--no-default-features` for a staticlib containing only
//! `engine` and `session` (no `eframe`, `wgpu`, or AppKit windowing).

#[cfg(feature = "gui")]
pub mod app;
#[cfg(feature = "cli")]
pub mod cli;
pub mod engine;
#[cfg(feature = "ffi")]
pub mod ffi;
pub mod session;
