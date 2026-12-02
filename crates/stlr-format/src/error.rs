use std::fmt;

/// Everything that can go wrong reading or writing a `.stlr` file.
#[derive(Debug)]
#[non_exhaustive]
pub enum Error {
    /// The underlying source failed.
    Io(std::io::Error),
    /// Shorter than a header plus a footer.
    TooSmall,
    /// Does not start with `STLR`.
    BadMagic,
    /// Container version this reader does not know.
    UnsupportedVersion(u8),
    /// The footer is missing or points outside the file.
    BadFooter,
    /// The index chunk is missing, too large, or inconsistent.
    BadIndex(&'static str),
    /// An index entry points outside the file.
    EntryOutOfBounds(u32),
    /// Two entries share an id.
    DuplicateId(u32),
    /// No entry with this id.
    NoSuchEntry(u32),
    /// The timeline is larger than the configured limit (protects against zlib bombs).
    TimelineTooLarge,
    /// The timeline is not valid zlib + JSON, or does not match the schema.
    BadTimeline(String),
    /// The timeline parses but breaks a rule of the spec (bad reference, overlapping scenes, NaN, ...).
    InvalidTimeline(String),
    /// The writer was asked for something the format does not allow.
    BadWrite(&'static str),
}

/// Result alias for this crate.
pub type Result<T> = std::result::Result<T, Error>;

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Error::Io(e) => write!(f, "i/o error: {e}"),
            Error::TooSmall => write!(f, "not an STLR file (too small)"),
            Error::BadMagic => write!(f, "not an STLR file"),
            Error::UnsupportedVersion(v) => write!(f, "unsupported STLR version {v}"),
            Error::BadFooter => write!(f, "truncated STLR file (bad footer)"),
            Error::BadIndex(m) => write!(f, "bad index: {m}"),
            Error::EntryOutOfBounds(id) => write!(f, "entry {id} points outside the file"),
            Error::DuplicateId(id) => write!(f, "duplicate entry id {id}"),
            Error::NoSuchEntry(id) => write!(f, "no entry with id {id}"),
            Error::TimelineTooLarge => write!(f, "timeline larger than the allowed limit"),
            Error::BadTimeline(m) => write!(f, "bad timeline: {m}"),
            Error::InvalidTimeline(m) => write!(f, "invalid timeline: {m}"),
            Error::BadWrite(m) => write!(f, "cannot write: {m}"),
        }
    }
}

impl std::error::Error for Error {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Error::Io(e) => Some(e),
            _ => None,
        }
    }
}

impl From<std::io::Error> for Error {
    fn from(e: std::io::Error) -> Self {
        Error::Io(e)
    }
}

impl From<serde_json::Error> for Error {
    fn from(e: serde_json::Error) -> Self {
        Error::BadTimeline(e.to_string())
    }
}
