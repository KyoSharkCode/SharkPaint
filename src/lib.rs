//! SharkPaint: a native painting application.
//!
//! The `engine` module is a self-contained raster painting engine with no UI
//! dependencies; the binary in `main.rs` wraps it in a desktop interface.
//! `i18n` holds the language of the texts, which both of them write.

pub mod engine;
pub mod i18n;
