//! The STLR container and timeline (see `SPEC.md` at the repository root).
//!
//! * [`Reader`] opens a file from any [`Source`] (a `File`, a `Cursor` over bytes, or a host callback),
//!   validates every offset and size, and parses the timeline.
//! * [`Writer`] produces the fast-start layout: header, index, timeline, then entries in the order they were added.
//! * [`Timeline`] is the typed timeline (format version 2). Version 1 files from the prototype are converted on read.
//!
//! This crate never decodes pictures or tracks; it only stores and returns their bytes.

#![forbid(unsafe_code)]

mod container;
mod error;
mod timeline;

pub use container::{
    Entry, Kind, Limits, Reader, Source, Writer, FLAG_FASTSTART, LEGACY_VERSION, MAGIC, TIMELINE_ID, VERSION,
};
pub use error::{Error, Result};
pub use timeline::{
    parse_color, Chapter, Layer, Legacy, LegacyCaptions, PictureLayer, RectLayer, Scene, Timeline, Track, Visual,
    MAX_CANVAS,
};
