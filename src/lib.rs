//! NLP Studio library: pure image processing (`engine`), UI-independent
//! application session (`session`), plus optional CLI (`cli`) and C ABI
//! (`ffi`) frontends. The macOS SwiftUI + Metal app links the staticlib
//! through `ffi`.
//!
//! Build with `--no-default-features` for a staticlib containing only
//! `engine` and `session` (no CLI).

#[cfg(feature = "cli")]
pub mod cli;
pub mod engine;
#[cfg(feature = "ffi")]
pub mod ffi;
pub mod session;

#[cfg(test)]
pub(crate) mod test_support;
