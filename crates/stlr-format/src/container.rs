//! Container layout (SPEC section 1): header | INDX | TIME | ASET* | footer, all little-endian.

use std::collections::HashMap;
use std::fmt;
use std::io::{Read, Seek, SeekFrom, Write};

use miniz_oxide::inflate::{decompress_to_vec_zlib_with_limit, TINFLStatus};

use crate::error::{Error, Result};
use crate::timeline::Timeline;

/// File magic, also the last 4 bytes of the footer.
pub const MAGIC: [u8; 4] = *b"STLR";
/// Container version written by this crate.
pub const VERSION: u8 = 2;
/// Version used by the pre-release prototype; read (and converted) but never written by default.
pub const LEGACY_VERSION: u8 = 1;
/// Header flag: index right after the header, timeline first, entries in first-use order.
pub const FLAG_FASTSTART: u8 = 1;
/// Entry id of the timeline.
pub const TIMELINE_ID: u32 = 0;

const HEADER_LEN: u64 = 8;
const CHUNK_LEN: u64 = 12;
const ENTRY_LEN: u64 = 24;
const FOOTER_LEN: u64 = 12;
const ASET_PREFIX: u64 = 8;

/// Four-byte entry kind (SPEC 1.4).
#[derive(Clone, Copy, PartialEq, Eq, Hash)]
pub struct Kind(pub [u8; 4]);

impl Kind {
    /// The timeline.
    pub const TIME: Kind = Kind(*b"TIME");
    /// JPEG picture.
    pub const JPG: Kind = Kind(*b"jpg ");
    /// PNG picture.
    pub const PNG: Kind = Kind(*b"png ");
    /// WebP picture.
    pub const WEBP: Kind = Kind(*b"webp");
    /// A non-visual track stored as a complete standard file.
    pub const TRAK: Kind = Kind(*b"trak");

    /// True for the picture kinds every decoder must support.
    pub fn is_picture(self) -> bool {
        matches!(self, Kind::JPG | Kind::PNG | Kind::WEBP)
    }

    /// The kind as text with trailing spaces removed (`"jpg"`, `"trak"`), or `"?"` if it is not ASCII.
    pub fn as_str(&self) -> &str {
        std::str::from_utf8(&self.0).map(str::trim_end).unwrap_or("?")
    }
}

impl fmt::Debug for Kind {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{:?}", self.as_str())
    }
}

impl fmt::Display for Kind {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.pad(self.as_str())
    }
}

/// One index entry: where an entry's data bytes are.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Entry {
    /// Entry id (0 = timeline).
    pub id: u32,
    /// Offset of the data bytes in the file.
    pub offset: u64,
    /// Length of the data bytes.
    pub len: u64,
    /// What the data is.
    pub kind: Kind,
}

/// Resource limits applied while opening untrusted files.
#[derive(Clone, Copy, Debug)]
pub struct Limits {
    /// Maximum size of the timeline, compressed and decompressed. Default 16 MiB.
    pub max_timeline_bytes: usize,
    /// Maximum number of index entries. Default 1,048,576.
    pub max_entries: u32,
}

impl Default for Limits {
    fn default() -> Self {
        Limits {
            max_timeline_bytes: 16 << 20,
            max_entries: 1 << 20,
        }
    }
}

/// Random-access byte source. Implemented for every `Read + Seek` (files, `Cursor`s); hosts can implement it for
/// HTTP ranges or platform streams.
pub trait Source {
    /// Total size in bytes.
    fn size(&mut self) -> Result<u64>;
    /// Fill `buf` with the bytes starting at `offset`; fail if fewer are available.
    fn read_at(&mut self, offset: u64, buf: &mut [u8]) -> Result<()>;
}

impl<T: Read + Seek> Source for T {
    fn size(&mut self) -> Result<u64> {
        Ok(self.seek(SeekFrom::End(0))?)
    }

    fn read_at(&mut self, offset: u64, buf: &mut [u8]) -> Result<()> {
        self.seek(SeekFrom::Start(offset))?;
        self.read_exact(buf)?;
        Ok(())
    }
}

fn u32_at(b: &[u8], at: usize) -> u32 {
    u32::from_le_bytes(b[at..at + 4].try_into().expect("4 bytes"))
}

fn u64_at(b: &[u8], at: usize) -> u64 {
    u64::from_le_bytes(b[at..at + 8].try_into().expect("8 bytes"))
}

fn buffer(len: u64) -> Result<Vec<u8>> {
    let n = usize::try_from(len).map_err(|_| Error::BadIndex("entry too large for this platform"))?;
    Ok(vec![0; n])
}

/// An open `.stlr` file.
pub struct Reader<S> {
    src: S,
    size: u64,
    version: u8,
    tier: u8,
    flags: u8,
    entries: Vec<Entry>,
    by_id: HashMap<u32, usize>,
    timeline_json: Vec<u8>,
    timeline: Timeline,
}

impl<S: Source> Reader<S> {
    /// Open with the default [`Limits`].
    pub fn open(src: S) -> Result<Self> {
        Self::open_with(src, Limits::default())
    }

    /// Open, validate the container and the timeline, and keep the source for reading entries later.
    pub fn open_with(mut src: S, limits: Limits) -> Result<Self> {
        let size = src.size()?;
        if size < HEADER_LEN + FOOTER_LEN {
            return Err(Error::TooSmall);
        }
        let mut h = [0u8; HEADER_LEN as usize];
        src.read_at(0, &mut h)?;
        if h[0..4] != MAGIC {
            return Err(Error::BadMagic);
        }
        let (version, tier, flags) = (h[4], h[5], h[6]);
        if version != VERSION && version != LEGACY_VERSION {
            return Err(Error::UnsupportedVersion(version));
        }

        // Fast-start files have the index right after the header (works before the file is complete);
        // otherwise the footer says where it is.
        let idx_off = if flags & FLAG_FASTSTART != 0 {
            HEADER_LEN
        } else {
            let mut f = [0u8; FOOTER_LEN as usize];
            src.read_at(size - FOOTER_LEN, &mut f)?;
            if f[8..12] != MAGIC {
                return Err(Error::BadFooter);
            }
            u64_at(&f, 0)
        };
        if idx_off.checked_add(CHUNK_LEN).map_or(true, |end| end > size) {
            return Err(Error::BadIndex("index outside the file"));
        }
        let mut ch = [0u8; CHUNK_LEN as usize];
        src.read_at(idx_off, &mut ch)?;
        if &ch[0..4] != b"INDX" {
            return Err(Error::BadIndex("missing INDX chunk"));
        }
        let n = u64_at(&ch, 4);
        let max_payload = 4 + u64::from(limits.max_entries) * ENTRY_LEN;
        if n < 4 || n > max_payload || n > size - idx_off - CHUNK_LEN {
            return Err(Error::BadIndex("bad index length"));
        }
        let mut buf = buffer(n)?;
        src.read_at(idx_off + CHUNK_LEN, &mut buf)?;
        let count = u64::from(u32_at(&buf, 0));
        if 4 + count * ENTRY_LEN > n {
            return Err(Error::BadIndex("entry count does not fit the index"));
        }

        let mut entries = Vec::with_capacity(count as usize);
        let mut by_id = HashMap::with_capacity(count as usize);
        for i in 0..count as usize {
            let at = 4 + i * ENTRY_LEN as usize;
            let e = Entry {
                id: u32_at(&buf, at),
                offset: u64_at(&buf, at + 4),
                len: u64_at(&buf, at + 12),
                kind: Kind(buf[at + 20..at + 24].try_into().expect("4 bytes")),
            };
            if e.offset.checked_add(e.len).map_or(true, |end| end > size) {
                return Err(Error::EntryOutOfBounds(e.id));
            }
            if by_id.insert(e.id, i).is_some() {
                return Err(Error::DuplicateId(e.id));
            }
            entries.push(e);
        }

        let t = *by_id
            .get(&TIMELINE_ID)
            .map(|&i| &entries[i])
            .ok_or(Error::BadIndex("timeline missing"))?;
        if t.kind != Kind::TIME {
            return Err(Error::BadIndex("entry 0 is not the timeline"));
        }
        if t.len > limits.max_timeline_bytes as u64 {
            return Err(Error::TimelineTooLarge);
        }
        let mut z = buffer(t.len)?;
        src.read_at(t.offset, &mut z)?;
        let timeline_json =
            decompress_to_vec_zlib_with_limit(&z, limits.max_timeline_bytes).map_err(|e| match e.status {
                TINFLStatus::HasMoreOutput => Error::TimelineTooLarge,
                _ => Error::BadTimeline("timeline is not valid zlib data".into()),
            })?;
        let kind_of = |id: u32| by_id.get(&id).map(|&i| entries[i].kind);
        let timeline = Timeline::parse(&timeline_json, version, kind_of)?;

        Ok(Reader {
            src,
            size,
            version,
            tier,
            flags,
            entries,
            by_id,
            timeline_json,
            timeline,
        })
    }

    /// Container version in the header (2, or 1 for prototype files).
    pub fn version(&self) -> u8 {
        self.version
    }

    /// Picture tier from the header (SPEC 4).
    pub fn tier(&self) -> u8 {
        self.tier
    }

    /// Header flags.
    pub fn flags(&self) -> u8 {
        self.flags
    }

    /// True when the file uses the fast-start layout.
    pub fn faststart(&self) -> bool {
        self.flags & FLAG_FASTSTART != 0
    }

    /// File size in bytes.
    pub fn size(&self) -> u64 {
        self.size
    }

    /// All entries in index order (the timeline included).
    pub fn entries(&self) -> &[Entry] {
        &self.entries
    }

    /// The entry with this id.
    pub fn entry(&self, id: u32) -> Option<&Entry> {
        self.by_id.get(&id).map(|&i| &self.entries[i])
    }

    /// The parsed, validated timeline (version 1 files are converted to version 2).
    pub fn timeline(&self) -> &Timeline {
        &self.timeline
    }

    /// The decompressed timeline JSON exactly as stored.
    pub fn timeline_json(&self) -> &[u8] {
        &self.timeline_json
    }

    /// The data bytes of an entry (for id 0: the compressed timeline as stored).
    pub fn read(&mut self, id: u32) -> Result<Vec<u8>> {
        let e = *self.entry(id).ok_or(Error::NoSuchEntry(id))?;
        let mut buf = buffer(e.len)?;
        self.src.read_at(e.offset, &mut buf)?;
        Ok(buf)
    }

    /// Give back the source.
    pub fn into_inner(self) -> S {
        self.src
    }
}

/// Builds a file in the fast-start layout. Entries are written in the order they are added (add them in
/// first-use order so players can start early).
pub struct Writer {
    version: u8,
    tier: u8,
    timeline: Option<Vec<u8>>,
    entries: Vec<(u32, Kind, Vec<u8>)>,
    ids: HashMap<u32, ()>,
}

impl Writer {
    /// A version-2 file for this picture tier.
    pub fn new(tier: u8) -> Self {
        Writer {
            version: VERSION,
            tier,
            timeline: None,
            entries: Vec::new(),
            ids: HashMap::new(),
        }
    }

    /// Override the header version. Only meant for rewriting prototype (version 1) files byte for byte.
    pub fn with_version(mut self, version: u8) -> Self {
        self.version = version;
        self
    }

    /// Set the timeline (serialised as compact JSON, zlib level 9).
    pub fn timeline(&mut self, timeline: &Timeline) -> Result<()> {
        let json = serde_json::to_vec(timeline)?;
        self.timeline = Some(miniz_oxide::deflate::compress_to_vec_zlib(&json, 9));
        Ok(())
    }

    /// Set the timeline from already-compressed bytes (zlib), stored unchanged.
    pub fn timeline_compressed(&mut self, zlib: Vec<u8>) {
        self.timeline = Some(zlib);
    }

    /// Add a picture or track. Ids must be unique and not 0.
    pub fn add(&mut self, id: u32, kind: Kind, data: Vec<u8>) -> Result<()> {
        if id == TIMELINE_ID || kind == Kind::TIME {
            return Err(Error::BadWrite("id 0 and kind TIME are reserved for the timeline"));
        }
        if self.ids.insert(id, ()).is_some() {
            return Err(Error::DuplicateId(id));
        }
        self.entries.push((id, kind, data));
        Ok(())
    }

    /// Write the whole file; returns its size.
    pub fn write_to<W: Write>(&self, w: &mut W) -> Result<u64> {
        let time = self.timeline.as_ref().ok_or(Error::BadWrite("timeline missing"))?;
        let count = self.entries.len() as u64 + 1;
        if count > u64::from(u32::MAX) {
            return Err(Error::BadWrite("too many entries"));
        }
        let payload = 4 + count * ENTRY_LEN;
        let mut pos = HEADER_LEN + CHUNK_LEN + payload;
        let mut index = Vec::with_capacity(payload as usize);
        index.extend_from_slice(&(count as u32).to_le_bytes());
        let mut entry = |id: u32, offset: u64, len: u64, kind: Kind| {
            index.extend_from_slice(&id.to_le_bytes());
            index.extend_from_slice(&offset.to_le_bytes());
            index.extend_from_slice(&len.to_le_bytes());
            index.extend_from_slice(&kind.0);
        };
        entry(TIMELINE_ID, pos + CHUNK_LEN, time.len() as u64, Kind::TIME);
        pos += CHUNK_LEN + time.len() as u64;
        for (id, kind, data) in &self.entries {
            entry(*id, pos + CHUNK_LEN + ASET_PREFIX, data.len() as u64, *kind);
            pos += CHUNK_LEN + ASET_PREFIX + data.len() as u64;
        }

        let chunk = |w: &mut W, kind: &[u8; 4], len: u64| -> std::io::Result<()> {
            w.write_all(kind)?;
            w.write_all(&len.to_le_bytes())
        };
        w.write_all(&MAGIC)?;
        w.write_all(&[self.version, self.tier, FLAG_FASTSTART, 0])?;
        chunk(w, b"INDX", payload)?;
        w.write_all(&index)?;
        chunk(w, b"TIME", time.len() as u64)?;
        w.write_all(time)?;
        for (id, kind, data) in &self.entries {
            chunk(w, b"ASET", ASET_PREFIX + data.len() as u64)?;
            w.write_all(&id.to_le_bytes())?;
            w.write_all(&kind.0)?;
            w.write_all(data)?;
        }
        w.write_all(&HEADER_LEN.to_le_bytes())?;
        w.write_all(&MAGIC)?;
        Ok(pos + FOOTER_LEN)
    }

    /// Write the whole file into memory.
    pub fn to_bytes(&self) -> Result<Vec<u8>> {
        let mut out = Vec::new();
        self.write_to(&mut out)?;
        Ok(out)
    }
}
