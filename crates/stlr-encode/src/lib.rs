//! STLR encoder. Pictures go in as files or pixels; each unique picture is stored once, at the size the tier needs
//! for its largest on-screen use, in the smallest suitable format. Tracks (audio, subtitles, attachments) are stored
//! unchanged.
//!
//! ```no_run
//! use stlr_encode::{Builder, Input, LayerOpts};
//! let mut b = Builder::new([1920, 1080], 30.0, 1);
//! let slide = b.layer(Input::file("slide1.png")?, 0.0, 0.0, 1920.0, 1080.0, LayerOpts::default())?;
//! b.scene(0.0, 5.0, vec![slide]);
//! b.write_file("talk.stlr")?;
//! # Ok::<(), stlr_encode::Error>(())
//! ```

mod image;
pub mod project;

use std::collections::hash_map::DefaultHasher;
use std::collections::HashMap;
use std::hash::{Hash, Hasher};
use std::path::Path;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Mutex;

pub use stlr_decode::Picture;
pub use stlr_format;
use stlr_format::{Chapter, Kind, Layer, PictureLayer, RectLayer, Scene, Timeline, Track, Visual, Writer};

pub use crate::image::JPEG_QUALITY;

/// Encoder errors.
#[derive(Debug)]
pub enum Error {
    /// Reading an input file failed.
    Io(std::io::Error),
    /// A picture could not be read or encoded.
    Picture(String),
    /// The result would not be a valid file.
    Format(stlr_format::Error),
    /// A project file is invalid.
    Project(String),
}

impl std::fmt::Display for Error {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Error::Io(e) => write!(f, "{e}"),
            Error::Picture(e) => write!(f, "picture: {e}"),
            Error::Format(e) => write!(f, "{e}"),
            Error::Project(e) => write!(f, "project: {e}"),
        }
    }
}

impl std::error::Error for Error {}

impl From<std::io::Error> for Error {
    fn from(e: std::io::Error) -> Self {
        Error::Io(e)
    }
}

impl From<stlr_format::Error> for Error {
    fn from(e: stlr_format::Error) -> Self {
        Error::Format(e)
    }
}

/// Result alias.
pub type Result<T> = std::result::Result<T, Error>;

/// A picture to store.
pub enum Input {
    /// A JPEG, PNG or WebP file's bytes. JPEG and WebP are stored byte for byte when no resizing is needed.
    Bytes(Vec<u8>),
    /// Decoded pixels (3 = RGB or 4 = RGBA channels), treated like a lossless source.
    Pixels(Picture),
}

impl Input {
    /// Read a picture file.
    pub fn file(path: impl AsRef<Path>) -> Result<Input> {
        let p = path.as_ref();
        Ok(Input::Bytes(
            std::fs::read(p).map_err(|e| Error::Picture(format!("{}: {e}", p.display())))?,
        ))
    }
}

/// Optional parts of a picture layer (SPEC 3.2, 3.4).
#[derive(Clone, Debug, Default)]
pub struct LayerOpts {
    /// Fade-in seconds.
    pub fi: f64,
    /// Visible window, seconds from the scene start.
    pub t: Option<[f64; 2]>,
    /// Source window (fractions of the picture).
    pub crop: Option<[f64; 4]>,
    /// Source window at the end of the animation.
    pub crop1: Option<[f64; 4]>,
    /// Destination rectangle at the end of the animation.
    pub to: Option<[f64; 4]>,
    /// `"inout"` for smoothstep.
    pub ease: Option<String>,
    /// Keep the picture exact (lossless WebP), for text that must stay crisp.
    pub lossless: bool,
}

/// Stored picture scale relative to its on-screen size, per tier (SPEC 4).
pub fn tier_scale(tier: u8) -> f64 {
    match tier {
        0 => 2.0 / 3.0,
        1 => 1.0,
        _ => 2.0,
    }
}

enum Pending {
    /// Stored exactly as given.
    Keep(Kind, Vec<u8>),
    /// Resized and/or re-encoded in `write`.
    Encode {
        input: Input,
        target: Option<(u32, u32)>,
        lossless: bool,
    },
}

type Group = ((u32, u32), Option<(u32, u32)>, bool);
type DedupKey = (u64, (u32, u32), Option<(u32, u32)>, bool);
type Encoded = Mutex<Option<Result<(Kind, Vec<u8>)>>>;

/// Builds one STLR file.
pub struct Builder {
    canvas: [u32; 2],
    fps: f64,
    tier: u8,
    /// Background colour `#RRGGBB`.
    pub bg: String,
    /// Free metadata (title, author, …).
    pub meta: serde_json::Map<String, serde_json::Value>,
    /// Perceptual dedup (same picture saved as PNG and as JPEG is stored once). On by default.
    pub near_dup: bool,
    /// Threads used to encode pictures in `write`; 0 = all cores.
    pub threads: usize,
    entries: Vec<(u32, Pending)>,
    seen: HashMap<DedupKey, u32>,
    near: Vec<(Group, u64, Picture, u32)>,
    scenes: Vec<Scene>,
    tracks: Vec<Track>,
    chapters: Vec<Chapter>,
    next_id: u32,
    /// Picture references, unique pictures and perceptual duplicates found so far.
    pub stats: Stats,
}

/// What the dedup did.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Stats {
    /// `picture` calls.
    pub references: usize,
    /// Pictures stored.
    pub stored: usize,
    /// References matched to a stored picture by the perceptual check.
    pub near_duplicates: usize,
}

impl Builder {
    /// A builder for a `canvas` (logical pixels) at `fps`, storing pictures for `tier` (0, 1 or 2).
    pub fn new(canvas: [u32; 2], fps: f64, tier: u8) -> Self {
        Builder {
            canvas,
            fps,
            tier: tier.min(2),
            bg: "#000000".into(),
            meta: Default::default(),
            near_dup: true,
            threads: 0,
            entries: Vec::new(),
            seen: HashMap::new(),
            near: Vec::new(),
            scenes: Vec::new(),
            tracks: Vec::new(),
            chapters: Vec::new(),
            next_id: 1,
            stats: Stats::default(),
        }
    }

    fn new_id(&mut self) -> u32 {
        self.next_id += 1;
        self.next_id - 1
    }

    /// Register a picture shown at up to `w x h` logical pixels. Returns its entry id; the same picture always
    /// returns the same id.
    pub fn picture(&mut self, input: Input, w: f64, h: f64, lossless: bool) -> Result<u32> {
        self.stats.references += 1;
        let (pic, kind, orientation) = image::load(&input)?;
        let s = tier_scale(self.tier);
        let (tw, th) = (((w * s).round() as u32).max(1), ((h * s).round() as u32).max(1));
        let size = (pic.width, pic.height);
        let target = (pic.width > tw || pic.height > th).then_some((tw, th));
        let key = (image::pixel_hash(&pic), size, target, lossless);
        if let Some(&id) = self.seen.get(&key) {
            return Ok(id);
        }
        let group = (size, target, lossless);
        let mut sig = None;
        if self.near_dup {
            let (dhash, proxy) = image::signature(&pic);
            if let Some(&(_, _, _, id)) = self.near.iter().find(|(g, h, p, _)| {
                *g == group && (h ^ dhash).count_ones() <= image::NEAR_HAMMING && image::near_same(p, &proxy)
            }) {
                self.seen.insert(key, id);
                self.stats.near_duplicates += 1;
                return Ok(id);
            }
            sig = Some((dhash, proxy));
        }
        let pending = match (input, kind) {
            (Input::Bytes(b), Some(k)) if target.is_none() && orientation == 1 && (k != Kind::PNG || lossless) => {
                Pending::Keep(k, b)
            }
            (input, _) => Pending::Encode {
                input,
                target,
                lossless,
            },
        };
        let id = self.new_id();
        self.entries.push((id, pending));
        self.seen.insert(key, id);
        if let Some((h, p)) = sig {
            self.near.push((group, h, p, id));
        }
        self.stats.stored += 1;
        Ok(id)
    }

    /// A picture layer drawn at `x, y, w, h`. The picture is stored large enough for the deepest zoom of the layer.
    pub fn layer(&mut self, input: Input, x: f64, y: f64, w: f64, h: f64, o: LayerOpts) -> Result<Layer> {
        let (mut fw, mut fh) = (1.0f64, 1.0f64);
        let end = o.to.map_or([w, h], |r| [r[2], r[3]]);
        for ([dw, dh], c) in [([w, h], o.crop), (end, o.crop1.or(o.crop))] {
            let c = c.unwrap_or([0.0, 0.0, 1.0, 1.0]);
            fw = fw.max(dw / c[2]);
            fh = fh.max(dh / c[3]);
        }
        let a = self.picture(input, fw.round(), fh.round(), o.lossless)?;
        Ok(Layer::Picture(PictureLayer {
            a,
            x,
            y,
            w,
            h,
            fi: o.fi,
            t: o.t,
            crop: o.crop,
            crop1: o.crop1,
            to: o.to,
            ease: o.ease,
        }))
    }

    /// A rectangle layer; `stroke` 0 = filled.
    pub fn rect(r: [f64; 4], color: &str, stroke: f64, window: Option<[f64; 2]>) -> Layer {
        Layer::Rect(RectLayer {
            r,
            c: color.into(),
            s: stroke,
            t: window,
        })
    }

    /// Add a scene from `t0` to `t1` seconds.
    pub fn scene(&mut self, t0: f64, t1: f64, layers: Vec<Layer>) {
        self.scenes.push(Scene { t0, t1, layers });
    }

    /// Add a track (audio, subtitles, attachment) stored unchanged. `track.id` is assigned; returns it.
    pub fn add_track(&mut self, mut track: Track, data: Vec<u8>) -> u32 {
        track.id = self.new_id();
        self.entries.push((track.id, Pending::Keep(Kind::TRAK, data)));
        self.tracks.push(track);
        self.tracks.last().map_or(0, |t| t.id)
    }

    /// Add a chapter mark.
    pub fn chapter(&mut self, t: f64, title: &str) {
        self.chapters.push(Chapter { t, title: title.into() });
    }

    /// The timeline that `write` will store.
    pub fn timeline(&self) -> Timeline {
        let anim = self
            .scenes
            .iter()
            .flat_map(|s| &s.layers)
            .any(|l| matches!(l, Layer::Picture(p) if p.crop.is_some() || p.crop1.is_some() || p.to.is_some()));
        Timeline {
            v: 2,
            req: if anim { vec!["anim".into()] } else { vec![] },
            meta: self.meta.clone(),
            visual: Visual {
                canvas: self.canvas,
                fps: self.fps,
                dur: self.scenes.iter().map(|s| s.t1).fold(0.0, f64::max),
                bg: self.bg.clone(),
                scenes: self.scenes.clone(),
            },
            tracks: self.tracks.clone(),
            chapters: self.chapters.clone(),
            legacy: None,
        }
    }

    /// Encode the pictures (on all cores) and return the finished file. Entries are stored in first-use order.
    pub fn to_bytes(self) -> Result<Vec<u8>> {
        let tl = self.timeline();
        let kinds: HashMap<u32, Kind> = self
            .entries
            .iter()
            .map(|(id, p)| (*id, if let Pending::Keep(k, _) = p { *k } else { Kind::WEBP }))
            .collect();
        tl.validate(|id| kinds.get(&id).copied())?;

        let mut first: HashMap<u32, f64> = HashMap::new();
        for s in &tl.visual.scenes {
            for l in &s.layers {
                if let Layer::Picture(p) = l {
                    let t = s.t0 + p.t.map_or(0.0, |w| w[0]);
                    let e = first.entry(p.a).or_insert(t);
                    *e = e.min(t);
                }
            }
        }
        for t in &tl.tracks {
            first.insert(t.id, t.start);
        }
        let mut entries = self.entries;
        entries.sort_by(|a, b| {
            let fa = first.get(&a.0).copied().unwrap_or(f64::INFINITY);
            let fb = first.get(&b.0).copied().unwrap_or(f64::INFINITY);
            fa.total_cmp(&fb).then(a.0.cmp(&b.0))
        });

        let threads = match self.threads {
            0 => std::thread::available_parallelism().map_or(4, |n| n.get()),
            n => n,
        };
        let next = AtomicUsize::new(0);
        let done: Vec<Encoded> = entries.iter().map(|_| Mutex::new(None)).collect();
        std::thread::scope(|s| {
            for _ in 0..threads.min(entries.len()) {
                s.spawn(|| loop {
                    let i = next.fetch_add(1, Ordering::Relaxed);
                    let Some((_, p)) = entries.get(i) else { break };
                    let r = match p {
                        Pending::Keep(k, b) => Ok((*k, b.clone())),
                        Pending::Encode {
                            input,
                            target,
                            lossless,
                        } => image::encode(input, *target, *lossless),
                    };
                    *done[i].lock().unwrap_or_else(|e| e.into_inner()) = Some(r);
                });
            }
        });

        let mut w = Writer::new(self.tier);
        w.timeline(&tl)?;
        for ((id, _), r) in entries.iter().zip(done) {
            let r = r.into_inner().unwrap_or_else(|e| e.into_inner());
            let (kind, data) = r.ok_or_else(|| Error::Picture(format!("entry {id} was not encoded")))??;
            w.add(*id, kind, data)?;
        }
        Ok(w.to_bytes()?)
    }

    /// Encode and write the file; creates missing parent folders. Returns the file size.
    pub fn write_file(self, path: impl AsRef<Path>) -> Result<u64> {
        let path = path.as_ref();
        let bytes = self.to_bytes()?;
        if let Some(dir) = path.parent().filter(|d| !d.as_os_str().is_empty()) {
            std::fs::create_dir_all(dir)?;
        }
        std::fs::write(path, &bytes)?;
        Ok(bytes.len() as u64)
    }
}

pub(crate) fn hash64(parts: &[&[u8]]) -> u64 {
    // ponytail: 64-bit SipHash as the exact-dedup key; collision odds ~1e-11 at 10k pictures. Use a 128-bit hash if
    // files ever hold millions of pictures.
    let mut h = DefaultHasher::new();
    for p in parts {
        p.hash(&mut h);
    }
    h.finish()
}
