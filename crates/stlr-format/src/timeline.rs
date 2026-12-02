//! Timeline (SPEC sections 2, 3 and 5): typed, validated, version 1 converted on read.

use serde::{Deserialize, Deserializer, Serialize};
use serde_json::{json, Map, Value};

use crate::container::{Kind, LEGACY_VERSION};
use crate::error::{Error, Result};

/// Largest canvas side in pixels.
pub const MAX_CANVAS: u32 = 16384;
/// Longest video accepted, in seconds (24 hours): bounds the frame count at any frame rate.
pub const MAX_DURATION: f64 = 86_400.0;

fn is_zero(v: &f64) -> bool {
    *v == 0.0
}

fn is_false(v: &bool) -> bool {
    !*v
}

fn default_bg() -> String {
    "#000000".into()
}

/// The whole timeline (entry 0).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Timeline {
    /// Timeline version, 2.
    pub v: u32,
    /// Features a decoder must support to play the file (for example `"anim"`).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub req: Vec<String>,
    /// Free-form metadata (`title`, `author`, `lang`, ...).
    #[serde(default, skip_serializing_if = "Map::is_empty")]
    pub meta: Map<String, Value>,
    /// The visual track.
    pub visual: Visual,
    /// Audio, subtitle and attachment tracks.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub tracks: Vec<Track>,
    /// Chapter marks.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub chapters: Vec<Chapter>,
    /// Set only for version 1 (prototype) files: what could not be expressed in version 2.
    #[serde(skip)]
    pub legacy: Option<Legacy>,
}

/// The visual track (SPEC 3.1).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Visual {
    /// Logical canvas `[width, height]` in pixels.
    pub canvas: [u32; 2],
    /// Nominal frame rate.
    pub fps: f64,
    /// Duration in seconds.
    pub dur: f64,
    /// Background colour `#RRGGBB`.
    #[serde(default = "default_bg")]
    pub bg: String,
    /// Scenes, sorted and non-overlapping.
    pub scenes: Vec<Scene>,
}

/// One scene, covering `[t0, t1)`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Scene {
    /// Start, seconds.
    pub t0: f64,
    /// End, seconds (exclusive).
    pub t1: f64,
    /// Layers, bottom first.
    #[serde(default)]
    pub layers: Vec<Layer>,
}

/// A layer of a scene.
#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(untagged)]
pub enum Layer {
    /// A picture drawn into a rectangle.
    Picture(PictureLayer),
    /// A filled or outlined rectangle.
    Rect(RectLayer),
    /// A layer type this version does not know; decoders ignore it.
    Unknown(Value),
}

impl<'de> Deserialize<'de> for Layer {
    fn deserialize<D: Deserializer<'de>>(d: D) -> std::result::Result<Self, D::Error> {
        // Decide by the identifying key, so a malformed picture layer is an error instead of silently "unknown".
        let v = Value::deserialize(d)?;
        if v.get("a").is_some() {
            serde_json::from_value(v)
                .map(Layer::Picture)
                .map_err(serde::de::Error::custom)
        } else if v.get("r").is_some() {
            serde_json::from_value(v)
                .map(Layer::Rect)
                .map_err(serde::de::Error::custom)
        } else {
            Ok(Layer::Unknown(v))
        }
    }
}

/// Picture layer (SPEC 3.2, 3.4).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct PictureLayer {
    /// Entry id of the picture.
    pub a: u32,
    /// Destination x on the canvas.
    pub x: f64,
    /// Destination y on the canvas.
    pub y: f64,
    /// Destination width.
    pub w: f64,
    /// Destination height.
    pub h: f64,
    /// Fade-in seconds.
    #[serde(default, skip_serializing_if = "is_zero")]
    pub fi: f64,
    /// Visible window `[w0, w1]`, seconds from the scene start.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub t: Option<[f64; 2]>,
    /// Source window `[sx, sy, sw, sh]` as fractions of the picture.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub crop: Option<[f64; 4]>,
    /// Source window at the end of the animation.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub crop1: Option<[f64; 4]>,
    /// Destination rectangle at the end of the animation.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub to: Option<[f64; 4]>,
    /// `"inout"` for smoothstep; anything else is linear.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ease: Option<String>,
}

/// Rectangle layer (SPEC 3.2).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct RectLayer {
    /// `[x, y, w, h]` on the canvas.
    pub r: [f64; 4],
    /// Colour `#RRGGBB`.
    pub c: String,
    /// Stroke width inside the rectangle; 0 = filled.
    #[serde(default, skip_serializing_if = "is_zero")]
    pub s: f64,
    /// Visible window, as for pictures.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub t: Option<[f64; 2]>,
}

/// A non-visual track (SPEC 5).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Track {
    /// Entry id (kind `trak`).
    pub id: u32,
    /// `audio`, `subtitles` or `attachment`.
    #[serde(rename = "type")]
    pub kind: String,
    /// Media type of the stored file.
    pub mime: String,
    /// Presentation time where the track's time 0 plays.
    #[serde(default, skip_serializing_if = "is_zero")]
    pub start: f64,
    /// BCP 47 language tag.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub lang: Option<String>,
    /// Human-readable name.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub title: Option<String>,
    /// Selected by default within its type.
    #[serde(default, skip_serializing_if = "is_false")]
    pub default: bool,
    /// For example `cover`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub role: Option<String>,
}

/// Chapter mark.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Chapter {
    /// Start, seconds.
    pub t: f64,
    /// Title.
    pub title: String,
}

/// What a version 1 (prototype) file had that version 2 expresses differently.
#[derive(Clone, Debug, PartialEq, Default)]
pub struct Legacy {
    /// Captions stored inside the timeline (version 2 stores subtitle files as tracks).
    pub captions: Vec<LegacyCaptions>,
}

/// One language of version 1 captions.
#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct LegacyCaptions {
    /// Language.
    pub lang: String,
    /// `(start, end, text)`.
    pub cues: Vec<(f64, f64, String)>,
}

/// Parse `#RRGGBB`.
pub fn parse_color(s: &str) -> Result<[u8; 3]> {
    let b = s.as_bytes();
    let hex = |i: usize| u8::from_str_radix(std::str::from_utf8(&b[i..i + 2]).unwrap_or("x"), 16);
    if b.len() != 7 || b[0] != b'#' {
        return Err(Error::InvalidTimeline(format!("bad colour {s:?}")));
    }
    match (hex(1), hex(3), hex(5)) {
        (Ok(r), Ok(g), Ok(bl)) => Ok([r, g, bl]),
        _ => Err(Error::InvalidTimeline(format!("bad colour {s:?}"))),
    }
}

fn invalid<T>(msg: String) -> Result<T> {
    Err(Error::InvalidTimeline(msg))
}

fn finite(vals: &[f64], what: &str) -> Result<()> {
    if vals.iter().all(|v| v.is_finite()) {
        Ok(())
    } else {
        invalid(format!("{what}: not a finite number"))
    }
}

fn check_window(t: &Option<[f64; 2]>, what: &str) -> Result<()> {
    if let Some([w0, w1]) = t {
        finite(&[*w0, *w1], what)?;
        if w0 > w1 {
            return invalid(format!("{what}: window ends before it starts"));
        }
    }
    Ok(())
}

fn check_crop(c: &Option<[f64; 4]>, what: &str) -> Result<()> {
    if let Some([sx, sy, sw, sh]) = *c {
        finite(&[sx, sy, sw, sh], what)?;
        const EPS: f64 = 1e-6;
        if sx < -EPS || sy < -EPS || sw <= 0.0 || sh <= 0.0 || sx + sw > 1.0 + EPS || sy + sh > 1.0 + EPS {
            return invalid(format!("{what}: crop outside the picture"));
        }
    }
    Ok(())
}

impl Timeline {
    /// Parse decompressed timeline JSON for a container `version`, then validate it against the entry kinds.
    pub fn parse(json: &[u8], version: u8, kind_of: impl Fn(u32) -> Option<Kind>) -> Result<Timeline> {
        let value: Value = serde_json::from_slice(json)?;
        let t = if version == LEGACY_VERSION {
            Self::from_v1(value, &kind_of)?
        } else {
            let t: Timeline = serde_json::from_value(value)?;
            if t.v != 2 {
                return Err(Error::BadTimeline(format!(
                    "timeline version {} in a version 2 container",
                    t.v
                )));
            }
            t
        };
        t.validate(kind_of)?;
        Ok(t)
    }

    /// Convert a prototype (version 1) timeline: top-level visual fields, one `audio` soundtrack, inline captions.
    fn from_v1(mut v: Value, kind_of: &impl Fn(u32) -> Option<Kind>) -> Result<Timeline> {
        let o = v
            .as_object_mut()
            .ok_or_else(|| Error::BadTimeline("timeline is not an object".into()))?;
        let mut take = |k: &str| o.remove(k).unwrap_or(Value::Null);
        let visual =
            json!({"canvas": take("canvas"), "fps": take("fps"), "dur": take("dur"), "scenes": take("scenes")});
        let req = take("req");
        let audio = take("audio");
        let subs = take("subs");

        let mut tracks = Vec::new();
        if let Some(a) = audio.as_object() {
            let id = a.get("a").and_then(Value::as_u64).and_then(|i| u32::try_from(i).ok());
            let id = id.ok_or_else(|| Error::BadTimeline("version 1 audio without an entry id".into()))?;
            let mime = match kind_of(id).map(|k| k.0) {
                Some(k) if &k == b"mp3 " => "audio/mpeg",
                Some(k) if &k == b"aac " => "audio/aac",
                _ => "audio/mp4",
            };
            let start = a.get("t").and_then(Value::as_f64).unwrap_or(0.0);
            tracks.push(json!({"id": id, "type": "audio", "mime": mime, "start": start, "default": true}));
        } else if !audio.is_null() {
            return Err(Error::BadTimeline(
                "version 1 audio list (looping clips) is not supported".into(),
            ));
        }

        let mut t: Timeline = serde_json::from_value(json!({
            "v": 2,
            "req": if req.is_null() { json!([]) } else { req },
            "visual": visual,
            "tracks": tracks,
        }))?;
        let captions: Vec<LegacyCaptions> = if subs.is_null() {
            Vec::new()
        } else {
            serde_json::from_value(subs)?
        };
        t.legacy = Some(Legacy { captions });
        Ok(t)
    }

    /// Check the rules of SPEC 2-5 that the schema alone cannot express.
    pub fn validate(&self, kind_of: impl Fn(u32) -> Option<Kind>) -> Result<()> {
        let vis = &self.visual;
        let [w, h] = vis.canvas;
        if w == 0 || h == 0 || w > MAX_CANVAS || h > MAX_CANVAS {
            return invalid(format!("canvas {w}x{h} out of range"));
        }
        if !(vis.fps.is_finite() && vis.fps > 0.0 && vis.fps <= 1000.0) {
            return invalid(format!("fps {} out of range", vis.fps));
        }
        if !(vis.dur.is_finite() && (0.0..=MAX_DURATION).contains(&vis.dur)) {
            return invalid(format!("duration {} out of range", vis.dur));
        }
        parse_color(&vis.bg)?;

        let mut prev_end = f64::NEG_INFINITY;
        for (i, s) in vis.scenes.iter().enumerate() {
            let at = format!("scene {i}");
            finite(&[s.t0, s.t1], &at)?;
            if s.t0 >= s.t1 {
                return invalid(format!("{at}: ends before it starts"));
            }
            if s.t0 < prev_end - 1e-6 {
                return invalid(format!("{at}: overlaps the previous scene or is out of order"));
            }
            prev_end = s.t1;
            for (j, layer) in s.layers.iter().enumerate() {
                let at = format!("scene {i} layer {j}");
                match layer {
                    Layer::Picture(p) => {
                        if !kind_of(p.a).is_some_and(Kind::is_picture) {
                            return invalid(format!("{at}: entry {} is not a picture", p.a));
                        }
                        finite(&[p.x, p.y, p.w, p.h, p.fi], &at)?;
                        if p.w <= 0.0 || p.h <= 0.0 || p.fi < 0.0 {
                            return invalid(format!("{at}: empty rectangle or negative fade"));
                        }
                        if let Some(to) = p.to {
                            finite(&to, &at)?;
                            if to[2] <= 0.0 || to[3] <= 0.0 {
                                return invalid(format!("{at}: empty end rectangle"));
                            }
                        }
                        check_window(&p.t, &at)?;
                        check_crop(&p.crop, &at)?;
                        check_crop(&p.crop1, &at)?;
                    }
                    Layer::Rect(r) => {
                        finite(&r.r, &at)?;
                        finite(&[r.s], &at)?;
                        if r.r[2] < 0.0 || r.r[3] < 0.0 || r.s < 0.0 {
                            return invalid(format!("{at}: negative size or stroke"));
                        }
                        parse_color(&r.c)?;
                        check_window(&r.t, &at)?;
                    }
                    Layer::Unknown(_) => {}
                }
            }
        }

        for tr in &self.tracks {
            let at = format!("track {}", tr.id);
            match kind_of(tr.id) {
                Some(Kind::TRAK) => {}
                Some(_) if self.legacy.is_some() => {} // version 1 stored audio under its codec kind
                _ => return invalid(format!("{at}: no trak entry with this id")),
            }
            if tr.mime.trim().is_empty() {
                return invalid(format!("{at}: empty media type"));
            }
            finite(&[tr.start], &at)?;
        }
        for c in &self.chapters {
            finite(&[c.t], "chapter")?;
        }
        Ok(())
    }

    /// Features in `req` that are not in `supported`.
    pub fn missing_features<'a>(&'a self, supported: &[&str]) -> Vec<&'a str> {
        self.req
            .iter()
            .map(String::as_str)
            .filter(|f| !supported.contains(f))
            .collect()
    }
}
