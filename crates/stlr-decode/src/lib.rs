//! STLR decoder.
//!
//! * **L1** — [`Decoder::picture`], [`Decoder::tracks`], [`Decoder::track_data`]: the stored bytes, for hosts that
//!   decode pictures and media themselves.
//! * **L2** — [`Decoder::frame_at`] returns what to draw at a time (SPEC 3.3), [`Decoder::next_change`] when that
//!   changes, [`Decoder::runs`] the whole video as runs of identical frames.
//!
//! * **L3** — [`Renderer`] (feature `render`, on by default): finished RGB frames.
//!
//! Audio, subtitles and attachments are never decoded here: hosts pass the track bytes to their own decoders.

#![forbid(unsafe_code)]

use stlr_format::{
    parse_color, Error as FormatError, Kind, Layer, PictureLayer, Reader, Scene, Source, Timeline, Track,
};

pub use stlr_format;

#[cfg(feature = "render")]
mod render;
#[cfg(feature = "render")]
pub use render::{
    check_picture_size, decode_picture, resample, Filter, Picture, RenderStats, Renderer, Rgb, MAX_CANVAS_BYTES,
    MAX_PICTURE_BYTES, MAX_PICTURE_SIDE,
};

/// Threads used when none are asked for: half the cores, at least 1, so a build, export or render leaves room
/// for other work. Every `threads` setting in STLR uses this for 0.
pub fn default_threads() -> usize {
    std::thread::available_parallelism().map_or(1, |n| (n.get() / 2).max(1))
}

/// Timeline features this decoder can draw.
pub const SUPPORTED: &[&str] = &["anim"];

/// Decoder errors.
#[derive(Debug)]
#[non_exhaustive]
pub enum Error {
    /// The container or timeline is broken.
    Format(FormatError),
    /// The file needs features this decoder does not have (`req`).
    Unsupported(Vec<String>),
    /// The entry exists but is not a picture / not a track.
    WrongKind(u32),
    /// A picture could not be decoded (id, reason).
    Picture(u32, String),
    /// The file is valid but too large for this decoder's limits, for example a canvas over `MAX_CANVAS_BYTES`.
    TooLarge(String),
}

impl std::fmt::Display for Error {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Error::Format(e) => e.fmt(f),
            Error::Unsupported(v) => write!(f, "file needs decoder features {v:?}; update the player"),
            Error::WrongKind(id) => write!(f, "entry {id} has the wrong kind for this call"),
            Error::Picture(id, e) => write!(f, "picture {id} cannot be decoded: {e}"),
            Error::TooLarge(e) => write!(f, "{e}"),
        }
    }
}

impl std::error::Error for Error {}

impl From<FormatError> for Error {
    fn from(e: FormatError) -> Self {
        Error::Format(e)
    }
}

/// Result alias for this crate.
pub type Result<T> = std::result::Result<T, Error>;

/// What a frame is drawn on.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Base {
    /// A plain background colour.
    Background([u8; 3]),
    /// The frame at time `at` (the previous scene's last frame): a cross-fade is in progress.
    PreviousFrame {
        /// Time of the frame to draw first.
        at: f64,
    },
}

/// One draw command, in canvas pixels.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Draw {
    /// Draw (part of) a picture into a rectangle.
    Picture {
        /// Entry id of the picture.
        id: u32,
        /// Index of the layer in its scene.
        layer: usize,
        /// Source window `[x, y, w, h]` as fractions of the picture (0..1).
        src: [f64; 4],
        /// Destination `[x, y, w, h]` on the canvas.
        dst: [f64; 4],
        /// 0..1, multiplied with the picture's own alpha.
        opacity: f64,
    },
    /// A rectangle: filled when `stroke` is 0, else an outline of that width drawn inside `dst`.
    Rect {
        /// Index of the layer in its scene.
        layer: usize,
        /// `[x, y, w, h]` on the canvas.
        dst: [f64; 4],
        /// RGB colour.
        color: [u8; 3],
        /// Stroke width.
        stroke: f64,
    },
}

/// Everything needed to draw one frame.
#[derive(Clone, Debug, PartialEq)]
pub struct Frame {
    /// Index of the scene, or `None` outside every scene (background only).
    pub scene: Option<usize>,
    /// What to start from.
    pub base: Base,
    /// Draw in order, bottom first.
    pub draws: Vec<Draw>,
}

impl Frame {
    /// The draw list as JSON, the form conformance files and the WebAssembly build use:
    /// `{"scene": i | null, "base": {"bg": [r, g, b]} | {"prev": t}, "draws": [{"type": "picture", "id", "layer",
    /// "src", "dst", "opacity"} | {"type": "rect", "layer", "dst", "color", "stroke"}]}`.
    pub fn to_json(&self) -> serde_json::Value {
        use serde_json::json;
        let base = match self.base {
            Base::Background(c) => json!({"bg": c}),
            Base::PreviousFrame { at } => json!({"prev": at}),
        };
        let draws: Vec<_> = self
            .draws
            .iter()
            .map(|d| match *d {
                Draw::Picture {
                    id,
                    layer,
                    src,
                    dst,
                    opacity,
                } => {
                    json!({"type": "picture", "id": id, "layer": layer, "src": src, "dst": dst, "opacity": opacity})
                }
                Draw::Rect {
                    layer,
                    dst,
                    color,
                    stroke,
                } => {
                    json!({"type": "rect", "layer": layer, "dst": dst, "color": color, "stroke": stroke})
                }
            })
            .collect();
        json!({"scene": self.scene, "base": base, "draws": draws})
    }
}

/// A run of identical frames on the `fps` grid: frames `first .. first + count`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Run {
    /// First frame number.
    pub first: u64,
    /// Number of frames.
    pub count: u64,
}

/// An open file, ready to answer what to draw.
pub struct Decoder<S> {
    reader: Reader<S>,
    bg: [u8; 3],
    fade_from_scene_start: bool,
}

/// Active layer: (layer index, opacity, animation progress if animated).
type Active<'a> = (usize, &'a Layer, f64, Option<f64>);

/// Frame identity: scene index + (layer, quantised opacity, quantised progress) per active layer.
type Signature = (usize, Vec<(usize, i64, i64)>);

fn lerp(a: [f64; 4], b: [f64; 4], p: f64) -> [f64; 4] {
    std::array::from_fn(|i| a[i] + (b[i] - a[i]) * p)
}

fn animated(p: &PictureLayer) -> bool {
    p.to.is_some() || p.crop1.is_some()
}

fn window(layer: &Layer) -> Option<[f64; 2]> {
    match layer {
        Layer::Picture(p) => p.t,
        Layer::Rect(r) => r.t,
        _ => None,
    }
}

fn quant(v: f64) -> i64 {
    (v * 1e4).round() as i64
}

impl<S: Source> Decoder<S> {
    /// Open a file; refuses files that need features this decoder lacks.
    pub fn open(src: S) -> Result<Self> {
        Self::from_reader(Reader::open(src)?)
    }

    /// Open with custom limits for the timeline size and the entry count (SPEC 1.5 gives the defaults).
    pub fn open_with(src: S, limits: stlr_format::Limits) -> Result<Self> {
        Self::from_reader(Reader::open_with(src, limits)?)
    }

    /// Wrap an already open reader.
    pub fn from_reader(reader: Reader<S>) -> Result<Self> {
        let t = reader.timeline();
        let missing: Vec<String> = t.missing_features(SUPPORTED).into_iter().map(String::from).collect();
        if !missing.is_empty() {
            return Err(Error::Unsupported(missing));
        }
        let bg = parse_color(&t.visual.bg)?;
        // Prototype (version 1) files time fades from the scene start; version 2 from when the layer appears.
        let fade_from_scene_start = t.legacy.is_some();
        Ok(Decoder {
            reader,
            bg,
            fade_from_scene_start,
        })
    }

    /// The validated timeline.
    pub fn timeline(&self) -> &Timeline {
        self.reader.timeline()
    }

    /// The container reader underneath.
    pub fn reader(&self) -> &Reader<S> {
        &self.reader
    }

    // ---------------------------------------------------------------- L1

    /// A picture's stored file bytes and kind (`jpg `, `png `, `webp`).
    pub fn picture(&mut self, id: u32) -> Result<(Kind, Vec<u8>)> {
        let kind = self.reader.entry(id).ok_or(FormatError::NoSuchEntry(id))?.kind;
        if !kind.is_picture() {
            return Err(Error::WrongKind(id));
        }
        Ok((kind, self.reader.read(id)?))
    }

    /// Audio, subtitle and attachment tracks.
    pub fn tracks(&self) -> &[Track] {
        &self.reader.timeline().tracks
    }

    /// A track's stored file, unchanged (hand it to the platform's decoder together with `Track::mime`).
    pub fn track_data(&mut self, id: u32) -> Result<Vec<u8>> {
        if !self.tracks().iter().any(|t| t.id == id) {
            return Err(Error::WrongKind(id));
        }
        Ok(self.reader.read(id)?)
    }

    // ---------------------------------------------------------------- L2

    fn scene_at(&self, t: f64) -> Option<usize> {
        let s = &self.timeline().visual.scenes;
        let i = s.partition_point(|sc| sc.t0 <= t);
        (i > 0 && t < s[i - 1].t1).then(|| i - 1)
    }

    fn progress(p: &PictureLayer, s: &Scene, el: f64) -> f64 {
        let [w0, w1] = p.t.unwrap_or([0.0, s.t1 - s.t0]);
        let x = if w1 > w0 {
            ((el - w0) / (w1 - w0)).clamp(0.0, 1.0)
        } else {
            1.0
        };
        if p.ease.as_deref() == Some("inout") {
            x * x * (3.0 - 2.0 * x)
        } else {
            x
        }
    }

    fn active<'a>(&self, s: &'a Scene, el: f64) -> Vec<Active<'a>> {
        let mut out = Vec::new();
        for (j, layer) in s.layers.iter().enumerate() {
            let w = window(layer);
            if let Some([w0, w1]) = w {
                if !(w0 <= el && el < w1) {
                    continue;
                }
            }
            match layer {
                Layer::Picture(p) => {
                    let since = if self.fade_from_scene_start {
                        el
                    } else {
                        el - w.map_or(0.0, |w| w[0])
                    };
                    let opacity = if p.fi > 0.0 && since < p.fi {
                        (since / p.fi).min(1.0)
                    } else {
                        1.0
                    };
                    out.push((j, layer, opacity, animated(p).then(|| Self::progress(p, s, el))));
                }
                Layer::Rect(_) => out.push((j, layer, 1.0, None)),
                Layer::Unknown(_) => {}
            }
        }
        out
    }

    /// What to draw at time `t` seconds.
    pub fn frame_at(&self, t: f64) -> Frame {
        let Some(i) = self.scene_at(t) else {
            return Frame {
                scene: None,
                base: Base::Background(self.bg),
                draws: Vec::new(),
            };
        };
        let s = &self.timeline().visual.scenes[i];
        let el = t - s.t0;
        let act = self.active(s, el);
        let fading = act.iter().any(|a| a.2 < 1.0);
        let base = if fading && i > 0 {
            Base::PreviousFrame { at: s.t0 - 1e-4 }
        } else {
            Base::Background(self.bg)
        };
        let mut draws = Vec::with_capacity(act.len());
        for (j, layer, opacity, prog) in act {
            match layer {
                Layer::Picture(p) => {
                    let mut dst = [p.x, p.y, p.w, p.h];
                    let mut src = p.crop.unwrap_or([0.0, 0.0, 1.0, 1.0]);
                    if let Some(pr) = prog {
                        if let Some(to) = p.to {
                            dst = lerp(dst, to, pr);
                        }
                        if let Some(c1) = p.crop1 {
                            src = lerp(src, c1, pr);
                        }
                        dst = [
                            dst[0].round(),
                            dst[1].round(),
                            dst[2].round().max(1.0),
                            dst[3].round().max(1.0),
                        ];
                    }
                    draws.push(Draw::Picture {
                        id: p.a,
                        layer: j,
                        src,
                        dst,
                        opacity,
                    });
                }
                Layer::Rect(r) => {
                    let color = parse_color(&r.c).unwrap_or([0, 0, 0]); // validated on open
                    draws.push(Draw::Rect {
                        layer: j,
                        dst: r.r,
                        color,
                        stroke: r.s,
                    });
                }
                Layer::Unknown(_) => {}
            }
        }
        Frame {
            scene: Some(i),
            base,
            draws,
        }
    }

    /// Equal signatures mean identical frames (same scene, layers, opacities and animation positions).
    fn signature(&self, t: f64) -> Option<Signature> {
        let i = self.scene_at(t)?;
        let s = &self.timeline().visual.scenes[i];
        let act = self.active(s, t - s.t0);
        Some((
            i,
            act.into_iter()
                .map(|(j, _, a, p)| (j, quant(a), p.map_or(0, quant)))
                .collect(),
        ))
    }

    /// Frame count on the `fps` grid; frame `k` shows time `(k + 0.5) / fps`.
    pub fn frame_count(&self) -> u64 {
        let v = &self.timeline().visual;
        (v.dur * v.fps).round() as u64
    }

    /// The whole video as runs of identical frames: render each run once and hold it. A file may have up to 86.4
    /// million frames (24 hours at 1000 fps), so prefer `runs_iter` when the runs need not be kept.
    pub fn runs(&self) -> Vec<Run> {
        self.runs_iter().collect()
    }

    /// The runs one by one, without keeping them.
    pub fn runs_iter(&self) -> impl Iterator<Item = Run> + '_ {
        let (fps, n) = (self.timeline().visual.fps, self.frame_count());
        let sig = move |k: u64| self.signature((k as f64 + 0.5) / fps);
        let mut k = 0;
        std::iter::from_fn(move || {
            if k >= n {
                return None;
            }
            let (first, s) = (k, sig(k));
            k += 1;
            while k < n && sig(k) == s {
                k += 1;
            }
            Some(Run {
                first,
                count: k - first,
            })
        })
    }

    /// The earliest time after `t` at which the frame may look different, or `None` if it stays the same until the end.
    /// While something fades or moves this is one frame later.
    pub fn next_change(&self, t: f64) -> Option<f64> {
        let v = &self.timeline().visual;
        if t >= v.dur {
            return None;
        }
        let step = 1.0 / v.fps;
        let Some(i) = self.scene_at(t) else {
            return v.scenes.iter().map(|s| s.t0).find(|&t0| t0 > t).filter(|&x| x < v.dur);
        };
        let s = &v.scenes[i];
        let el = t - s.t0;
        let act = self.active(s, el);
        if act.iter().any(|a| a.2 < 1.0 || a.3.is_some_and(|p| p > 0.0 && p < 1.0)) {
            return Some((t + step).min(v.dur));
        }
        let mut next = s.t1;
        for layer in &s.layers {
            let mut marks = Vec::new();
            if let Some([w0, w1]) = window(layer) {
                marks.extend([w0, w1]);
            }
            if let Layer::Picture(p) = layer {
                if animated(p) && p.t.is_none() {
                    marks.push(0.0); // animates over the whole scene: moving from its start
                }
            }
            for m in marks {
                let at = s.t0 + m;
                if at > t + 1e-9 && at < next {
                    next = at;
                }
            }
        }
        (next < v.dur).then_some(next)
    }
}
