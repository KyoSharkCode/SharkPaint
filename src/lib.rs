//! SharkPaint: a native painting application.
//!
//! The `engine` module is a self-contained raster painting engine with no UI
//! dependencies; the binary in `main.rs` wraps it in a desktop interface.
//! `i18n` holds the language of the texts, which both of them write. `update`
//! looks for new versions of SharkPaint, with `net` and `version` under it: the
//! only part that connects to the internet.

pub mod engine;
pub mod i18n;
pub mod net;
pub mod update;
pub mod version;
