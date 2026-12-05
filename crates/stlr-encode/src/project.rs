//! Project JSON: a plain description of a video (pictures by path, scenes, tracks) that `stlr build` turns into a
//! file. Format: docs/PROJECT.md. Paths are relative to the project file.

use std::path::{Path, PathBuf};

use serde::Deserialize;
use serde_json::{Map, Value};
use stlr_format::{Chapter, Layer, RectLayer, Track};

use crate::{Builder, Error, Input, LayerOpts, Result};

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Project {
    canvas: [u32; 2],
    #[serde(default = "thirty")]
    fps: f64,
    #[serde(default = "one")]
    tier: u8,
    #[serde(default)]
    bg: Option<String>,
    #[serde(default)]
    meta: Map<String, Value>,
    scenes: Vec<SceneSpec>,
    #[serde(default)]
    tracks: Vec<TrackSpec>,
    #[serde(default)]
    chapters: Vec<Chapter>,
}

fn thirty() -> f64 {
    30.0
}

fn one() -> u8 {
    1
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct SceneSpec {
    t0: f64,
    t1: f64,
    #[serde(default)]
    layers: Vec<LayerSpec>,
}

#[derive(Deserialize)]
#[serde(untagged)]
enum LayerSpec {
    Picture(PictureSpec),
    Rect(RectLayer),
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct PictureSpec {
    picture: PathBuf,
    x: f64,
    y: f64,
    w: f64,
    h: f64,
    #[serde(default)]
    fi: f64,
    t: Option<[f64; 2]>,
    crop: Option<[f64; 4]>,
    crop1: Option<[f64; 4]>,
    to: Option<[f64; 4]>,
    ease: Option<String>,
    #[serde(default)]
    lossless: bool,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct TrackSpec {
    file: PathBuf,
    #[serde(rename = "type")]
    kind: Option<String>,
    mime: Option<String>,
    #[serde(default)]
    start: f64,
    lang: Option<String>,
    title: Option<String>,
    #[serde(default)]
    default: bool,
    role: Option<String>,
}

/// Media type from a file extension, for the formats players commonly accept.
pub fn mime_for(path: &Path) -> Option<&'static str> {
    let ext = path.extension()?.to_str()?.to_ascii_lowercase();
    Some(match ext.as_str() {
        "m4a" | "mp4" | "m4b" => "audio/mp4",
        "mp3" => "audio/mpeg",
        "aac" => "audio/aac",
        "ogg" | "oga" => "audio/ogg",
        "opus" => "audio/ogg; codecs=opus",
        "flac" => "audio/flac",
        "wav" => "audio/wav",
        "vtt" => "text/vtt",
        "srt" => "application/x-subrip",
        "ass" | "ssa" => "text/x-ssa",
        "ttf" => "font/ttf",
        "otf" => "font/otf",
        "jpg" | "jpeg" => "image/jpeg",
        "png" => "image/png",
        _ => return None,
    })
}

/// Track type (`audio`, `subtitles`, `attachment`) from a media type.
pub fn kind_for(mime: &str) -> &'static str {
    if mime.starts_with("audio/") {
        "audio"
    } else if mime.starts_with("text/") || mime == "application/x-subrip" {
        "subtitles"
    } else {
        "attachment"
    }
}

/// Read a project file into a ready-to-write [`Builder`], on the default number of threads (half the cores).
pub fn load(path: impl AsRef<Path>) -> Result<Builder> {
    load_with_threads(path, 0)
}

/// Like [`load`], on `threads` threads (0 = half the cores) for reading the pictures now and encoding them in `write`.
pub fn load_with_threads(path: impl AsRef<Path>, threads: usize) -> Result<Builder> {
    let path = path.as_ref();
    let text = std::fs::read(path).map_err(|e| Error::Project(format!("{}: {e}", path.display())))?;
    let p: Project = serde_json::from_slice(&text).map_err(|e| Error::Project(format!("{}: {e}", path.display())))?;
    let dir = path.parent().unwrap_or(Path::new(""));
    let mut b = Builder::new(p.canvas, p.fps, p.tier);
    b.threads = threads;
    if let Some(bg) = p.bg {
        b.bg = bg;
    }
    b.meta = p.meta;
    let mut files: Vec<_> = p
        .scenes
        .iter()
        .flat_map(|s| &s.layers)
        .filter_map(|l| match l {
            LayerSpec::Picture(q) => Some(dir.join(&q.picture)),
            LayerSpec::Rect(_) => None,
        })
        .collect();
    files.sort();
    files.dedup();
    b.prepare_files(&files);
    for s in p.scenes {
        let mut layers = Vec::with_capacity(s.layers.len());
        for l in s.layers {
            layers.push(match l {
                LayerSpec::Rect(r) => Layer::Rect(r),
                LayerSpec::Picture(q) => {
                    let opts = LayerOpts {
                        fi: q.fi,
                        t: q.t,
                        crop: q.crop,
                        crop1: q.crop1,
                        to: q.to,
                        ease: q.ease,
                        lossless: q.lossless,
                    };
                    let file = dir.join(&q.picture);
                    let input = Input::file(&file)?;
                    b.layer(input, q.x, q.y, q.w, q.h, opts)
                        .map_err(|e| Error::Picture(format!("{}: {e}", file.display())))?
                }
            });
        }
        b.scene(s.t0, s.t1, layers);
    }
    for t in p.tracks {
        let file = dir.join(&t.file);
        let mime = t
            .mime
            .or_else(|| mime_for(&file).map(String::from))
            .ok_or_else(|| Error::Project(format!("{}: unknown file type, give \"mime\"", file.display())))?;
        let data = std::fs::read(&file).map_err(|e| Error::Project(format!("{}: {e}", file.display())))?;
        let kind = t.kind.unwrap_or_else(|| kind_for(&mime).into());
        let track = Track {
            id: 0,
            kind,
            mime,
            start: t.start,
            lang: t.lang,
            title: t.title,
            default: t.default,
            role: t.role,
        };
        b.add_track(track, data);
    }
    for c in p.chapters {
        b.chapter(c.t, &c.title);
    }
    Ok(b)
}
