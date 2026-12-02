//! STLR conformance kit.
//!
//! * [`valid_cases`] builds the valid files; [`expected`] computes what a decoder must report for them.
//! * [`invalid_cases`] builds files a decoder must reject.
//! * [`exercise`] pushes any bytes through every decoder entry point (used by the mutation test and the fuzzers).
//!
//! `cargo run -p stlr-conformance --bin generate` writes everything into `conformance/files/`; `cargo test -p
//! stlr-conformance` checks the reference decoder against the files. Everything is deterministic.

use std::io::Cursor;

use serde_json::{json, Value};
use stlr_decode::stlr_format::{Kind, Reader};
use stlr_decode::{Decoder, Renderer, Rgb};

/// Pictures used by the cases (the 16×16 four-colour test pictures).
pub const QUAD_JPG: &[u8] = include_bytes!("../../crates/stlr-decode/tests/data/quad.jpg");
/// Lossless WebP of the same picture.
pub const QUAD_WEBP: &[u8] = include_bytes!("../../crates/stlr-decode/tests/data/quad.webp");

/// Reference frames must match at this PSNR or better (SPEC 6).
pub const MIN_PSNR: f64 = 45.0;

// ------------------------------------------------------------------ building files by hand

/// One entry of a hand-built file.
pub struct Entry {
    /// Id.
    pub id: u32,
    /// Kind, 4 bytes.
    pub kind: [u8; 4],
    /// Data.
    pub data: Vec<u8>,
}

/// Entry helper.
pub fn entry(id: u32, kind: &[u8; 4], data: &[u8]) -> Entry {
    Entry {
        id,
        kind: *kind,
        data: data.to_vec(),
    }
}

/// Builds container bytes directly from SPEC 1, independently of the reference writer, so the files also test the
/// writer-independent layout rules: footer layout, unknown chunks, any version byte.
pub struct Raw {
    /// Header version byte.
    pub version: u8,
    /// Header tier byte.
    pub tier: u8,
    /// Fast-start layout (index right after the header) or footer layout (index at the end).
    pub faststart: bool,
    /// The compressed timeline (entry 0).
    pub timeline: Vec<u8>,
    /// Pictures and tracks.
    pub entries: Vec<Entry>,
    /// An extra chunk of an unknown type, written before the index; readers must skip it.
    pub unknown_chunk: bool,
}

/// zlib-compress (what TIME holds).
pub fn zlib(json: &[u8]) -> Vec<u8> {
    miniz_oxide::deflate::compress_to_vec_zlib(json, 6)
}

impl Raw {
    /// A version 2 fast-start file around `timeline` JSON.
    pub fn new(timeline: &Value, entries: Vec<Entry>) -> Raw {
        Raw {
            version: 2,
            tier: 1,
            faststart: true,
            timeline: zlib(timeline.to_string().as_bytes()),
            entries,
            unknown_chunk: false,
        }
    }

    /// The file.
    pub fn bytes(&self) -> Vec<u8> {
        let chunk = |out: &mut Vec<u8>, kind: &[u8; 4], payload: &[u8]| {
            out.extend_from_slice(kind);
            out.extend_from_slice(&(payload.len() as u64).to_le_bytes());
            out.extend_from_slice(payload);
        };
        let n = self.entries.len() + 1;
        let index_len = 12 + 4 + 24 * n;
        // body: TIME, ASETs, [XTRA]; remember where each entry's data lands relative to the body start
        let mut body = Vec::new();
        let mut at = vec![(0u32, *b"TIME", 12u64, self.timeline.len() as u64)];
        chunk(&mut body, b"TIME", &self.timeline);
        for e in &self.entries {
            let start = body.len() as u64 + 12 + 8;
            let mut p = e.id.to_le_bytes().to_vec();
            p.extend_from_slice(&e.kind);
            p.extend_from_slice(&e.data);
            chunk(&mut body, b"ASET", &p);
            at.push((e.id, e.kind, start, e.data.len() as u64));
        }
        if self.unknown_chunk {
            chunk(&mut body, b"XTRA", b"readers skip chunk types they do not know");
        }
        let body_at = if self.faststart { 8 + index_len as u64 } else { 8 };
        let mut index = (n as u32).to_le_bytes().to_vec();
        for (id, kind, off, len) in at {
            index.extend_from_slice(&id.to_le_bytes());
            index.extend_from_slice(&(body_at + off).to_le_bytes());
            index.extend_from_slice(&len.to_le_bytes());
            index.extend_from_slice(&kind);
        }
        let mut out = b"STLR".to_vec();
        out.extend_from_slice(&[self.version, self.tier, u8::from(self.faststart), 0]);
        let index_at;
        if self.faststart {
            index_at = out.len() as u64;
            chunk(&mut out, b"INDX", &index);
            out.extend_from_slice(&body);
        } else {
            out.extend_from_slice(&body);
            index_at = out.len() as u64;
            chunk(&mut out, b"INDX", &index);
        }
        out.extend_from_slice(&index_at.to_le_bytes());
        out.extend_from_slice(b"STLR");
        out
    }
}

/// A PNG file.
pub fn png(w: u32, h: u32, rgba: bool, px: &[u8]) -> Vec<u8> {
    let mut out = Vec::new();
    let mut e = png::Encoder::new(&mut out, w, h);
    e.set_color(if rgba {
        png::ColorType::Rgba
    } else {
        png::ColorType::Rgb
    });
    e.set_depth(png::BitDepth::Eight);
    e.write_header().and_then(|mut w| w.write_image_data(px)).expect("png");
    out
}

/// A 16×16 RGBA picture: opaque left half, transparent-to-opaque gradient on the right.
fn alpha_png() -> Vec<u8> {
    let px: Vec<u8> = (0..256u32)
        .flat_map(|i| {
            let (x, y) = (i % 16, i / 16);
            if x < 8 {
                [250, 250, 250, 255]
            } else {
                [20, 200, 120, (y * 17) as u8]
            }
        })
        .collect();
    png(16, 16, true, &px)
}

fn solid(c: [u8; 3]) -> Vec<u8> {
    png(4, 4, false, &c.repeat(16))
}

fn v2(canvas: [u32; 2], dur: f64, scenes: Value) -> Value {
    json!({"v": 2, "visual": {"canvas": canvas, "fps": 10, "dur": dur, "bg": "#203040", "scenes": scenes}})
}

// ------------------------------------------------------------------ valid cases

/// A valid file and the times to check it at.
pub struct Case {
    /// File name without extension.
    pub name: &'static str,
    /// What it tests.
    pub about: &'static str,
    /// The file.
    pub bytes: Vec<u8>,
    /// Times (seconds) whose draw list and frame are recorded.
    pub times: Vec<f64>,
}

/// All valid cases.
pub fn valid_cases() -> Vec<Case> {
    let pics = || {
        vec![
            entry(1, b"jpg ", QUAD_JPG),
            entry(2, b"webp", QUAD_WEBP),
            entry(3, b"png ", &alpha_png()),
        ]
    };
    let mut out = Vec::new();
    let mut case = |name, about, bytes, times: &[f64]| {
        out.push(Case {
            name,
            about,
            bytes,
            times: times.to_vec(),
        })
    };

    case(
        "background",
        "No scenes: every frame is the background colour, also before and after scenes.",
        Raw::new(&v2([64, 36], 1.0, json!([])), vec![]).bytes(),
        &[0.0, 0.5, 0.99],
    );

    case(
        "rects",
        "Filled and outlined rectangles; a visibility window [w0, w1) with an inclusive start and exclusive end.",
        Raw::new(
            &v2(
                [64, 36],
                2.0,
                json!([{"t0": 0, "t1": 2, "layers": [
            {"r": [2, 2, 20, 10], "c": "#ff0000"},
            {"r": [30, 4, 24, 20], "c": "#00ff00", "s": 3},
            {"r": [10, 20, 12, 12], "c": "#ffff00", "t": [0.5, 1.0]},
            {"r": [60, 30, 10, 10], "c": "#ffffff"}]}]),
            ),
            vec![],
        )
        .bytes(),
        &[0.25, 0.5, 0.75, 1.0, 1.5],
    );

    case(
        "pictures",
        "JPEG, WebP and PNG with alpha; scaled up and down; partly off the canvas; a crop.",
        Raw::new(
            &v2(
                [64, 36],
                1.0,
                json!([{"t0": 0, "t1": 1, "layers": [
            {"a": 1, "x": 0, "y": 0, "w": 32, "h": 36},
            {"a": 2, "x": 36, "y": 2, "w": 8, "h": 8},
            {"a": 2, "x": 50, "y": 20, "w": 32, "h": 32, "crop": [0.5, 0, 0.5, 1]},
            {"a": 3, "x": -6, "y": 20, "w": 24, "h": 24}]}]),
            ),
            pics(),
        )
        .bytes(),
        &[0.5],
    );

    case(
        "fades",
        "Fade-in from the background in the first scene; cross-fade from the previous scene's last frame; \
        a fade inside a visibility window counts from the window start (version 2).",
        Raw::new(
            &v2(
                [64, 36],
                3.0,
                json!([
            {"t0": 0, "t1": 1, "layers": [{"a": 1, "x": 0, "y": 0, "w": 64, "h": 36, "fi": 0.5}]},
            {"t0": 1, "t1": 3, "layers": [
                {"a": 2, "x": 0, "y": 0, "w": 64, "h": 36, "fi": 0.5},
                {"a": 3, "x": 40, "y": 4, "w": 16, "h": 16, "t": [1.0, 2.0], "fi": 0.4}]}]),
            ),
            pics(),
        )
        .bytes(),
        &[0.25, 0.75, 1.25, 1.75, 2.2, 2.5],
    );

    case(
        "fade_chain",
        "Every scene is still fading when it ends, so each cross-fade starts from a frame that is itself \
        a cross-fade, back to the first scene.",
        Raw::new(
            &v2(
                [32, 18],
                2.0,
                json!((0..8)
                    .map(|k| json!({"t0": k as f64 * 0.25, "t1": (k + 1) as f64 * 0.25,
            "layers": [{"a": 10 + k % 4, "x": 0, "y": 0, "w": 32, "h": 18, "fi": 1.0}]}))
                    .collect::<Vec<_>>()),
            ),
            [[255, 0, 0], [0, 255, 0], [0, 0, 255], [255, 255, 255]]
                .iter()
                .enumerate()
                .map(|(k, c)| entry(10 + k as u32, b"png ", &solid(*c)))
                .collect(),
        )
        .bytes(),
        &[0.1, 0.6, 1.1, 1.9],
    );

    case(
        "anim",
        "Pan and zoom (crop to crop1), movement (to) with smoothstep easing, and animation over a window.",
        Raw::new(
            &json!({"v": 2, "req": ["anim"], "visual": {"canvas": [64, 36], "fps": 10, "dur": 2, "scenes": [
            {"t0": 0, "t1": 2, "layers": [
                {"a": 2, "x": 0, "y": 0, "w": 36, "h": 36, "crop": [0, 0, 1, 1], "crop1": [0.25, 0.25, 0.5, 0.5]},
                {"a": 1, "x": 40, "y": 0, "w": 8, "h": 8, "to": [52, 24, 12, 12], "ease": "inout"},
                {"a": 3, "x": 40, "y": 24, "w": 8, "h": 8, "to": [40, 12, 8, 8], "t": [0.5, 1.5]}]}]}}),
            pics(),
        )
        .bytes(),
        &[0.0, 0.25, 0.5, 1.0, 1.5, 1.95],
    );

    case(
        "big_layer",
        "A layer far larger than the canvas (a deep zoom expressed as size): only the visible part is drawn.",
        Raw::new(
            &v2(
                [64, 36],
                1.0,
                json!([{"t0": 0, "t1": 1, "layers": [
            {"a": 2, "x": -3000, "y": -3000, "w": 6400, "h": 6400}]}]),
            ),
            pics(),
        )
        .bytes(),
        &[0.5],
    );

    let vtt = b"WEBVTT\n\n00:00.000 --> 00:01.000\nHello\n";
    case(
        "tracks",
        "Audio, subtitle and attachment tracks stored unchanged; chapters; metadata.",
        Raw::new(
            &json!({"v": 2, "meta": {"title": "Tracks", "author": "conformance"},
            "visual": {"canvas": [64, 36], "fps": 25, "dur": 2, "scenes": [
                {"t0": 0, "t1": 2, "layers": [{"a": 2, "x": 0, "y": 0, "w": 64, "h": 36}]}]},
            "tracks": [
                {"id": 20, "type": "audio", "mime": "audio/mp4", "lang": "en", "default": true, "start": 0.5},
                {"id": 21, "type": "audio", "mime": "audio/ogg; codecs=opus", "lang": "hi", "title": "Hindi"},
                {"id": 22, "type": "subtitles", "mime": "text/vtt", "lang": "en"},
                {"id": 23, "type": "attachment", "mime": "image/png", "role": "cover"}],
            "chapters": [{"t": 0, "title": "Start"}, {"t": 1, "title": "End"}]}),
            vec![
                entry(2, b"webp", QUAD_WEBP),
                entry(20, b"trak", b"not decoded by STLR decoders: any bytes"),
                entry(21, b"trak", b"OggS..."),
                entry(22, b"trak", vtt),
                entry(23, b"trak", &solid([9, 9, 9])),
            ],
        )
        .bytes(),
        &[1.0],
    );

    case(
        "unknown_parts",
        "Unknown JSON fields, an unknown layer shape, an unknown track type and an unknown chunk type \
        are ignored.",
        Raw {
            unknown_chunk: true,
            ..Raw::new(
                &json!({"v": 2, "future": {"x": 1},
            "visual": {"canvas": [64, 36], "fps": 10, "dur": 1, "hdr": true, "scenes": [
                {"t0": 0, "t1": 1, "mood": "calm", "layers": [
                    {"a": 2, "x": 0, "y": 0, "w": 64, "h": 36, "blend": "multiply"},
                    {"text": "a layer type from the future", "x": 1},
                    {"r": [4, 4, 8, 8], "c": "#000000", "radius": 3}]}]},
            "tracks": [{"id": 30, "type": "haptics", "mime": "application/x-haptics"}]}),
                vec![entry(2, b"webp", QUAD_WEBP), entry(30, b"trak", b"\x00\x01")],
            )
        }
        .bytes(),
        &[0.5],
    );

    case(
        "footer_layout",
        "The index at the end, found through the footer (fast-start flag off), behind an unknown chunk.",
        Raw {
            faststart: false,
            unknown_chunk: true,
            ..Raw::new(
                &v2(
                    [64, 36],
                    1.0,
                    json!([{"t0": 0, "t1": 1, "layers": [
            {"a": 1, "x": 8, "y": 2, "w": 48, "h": 32}]}]),
                ),
                pics(),
            )
        }
        .bytes(),
        &[0.5],
    );

    case(
        "prototype_v1",
        "A version 1 (prototype) file: one soundtrack, captions inside the timeline, fades timed \
        from the scene start.",
        Raw {
            version: 1,
            ..Raw::new(
                &json!({"v": 1, "canvas": [64, 36], "fps": 10, "dur": 2, "audio": {"a": 9, "t": 0.5},
            "subs": [{"lang": "en", "cues": [[0, 1, "First"], [1, 2, "Second"]]}],
            "scenes": [{"t0": 0, "t1": 2, "layers": [
                {"a": 1, "x": 0, "y": 0, "w": 64, "h": 36},
                {"a": 3, "x": 20, "y": 4, "w": 24, "h": 24, "t": [0.5, 1.5], "fi": 1.0}]}]}),
                vec![
                    entry(1, b"jpg ", QUAD_JPG),
                    entry(3, b"png ", &alpha_png()),
                    entry(9, b"m4a ", b"aac bytes"),
                ],
            )
        }
        .bytes(),
        &[0.25, 0.75, 1.25],
    );

    out
}

// ------------------------------------------------------------------ invalid cases

/// A file a decoder must reject, and when.
pub struct Invalid {
    /// File name without extension.
    pub name: &'static str,
    /// `"open"`: opening must fail. `"render"`: opening may succeed; drawing a frame that uses the picture must fail.
    pub stage: &'static str,
    /// Why.
    pub why: &'static str,
    /// The file.
    pub bytes: Vec<u8>,
}

/// All invalid cases.
pub fn invalid_cases() -> Vec<Invalid> {
    let ok_tl = || {
        v2(
            [64, 36],
            1.0,
            json!([{"t0": 0, "t1": 1, "layers": [{"a": 1, "x": 0, "y": 0, "w": 64, "h": 36}]}]),
        )
    };
    let pic = || vec![entry(1, b"webp", QUAD_WEBP)];
    let good = Raw::new(&ok_tl(), pic()).bytes();
    let with_tl = |tl: Value| Raw::new(&tl, pic()).bytes();
    let patch = |at: usize, b: &[u8]| {
        let mut f = good.clone();
        f[at..at + b.len()].copy_from_slice(b);
        f
    };
    // fast-start layout: header 8 | INDX chunk header 12 | count 4 | entries of 24: id 4, offset 8, length 8, kind 4
    let entry_at = |k: usize| 8 + 12 + 4 + 24 * k;
    let mut out = Vec::new();
    let mut bad = |name, stage, why, bytes| {
        out.push(Invalid {
            name,
            stage,
            why,
            bytes,
        })
    };

    bad(
        "too_short",
        "open",
        "Shorter than 20 bytes.",
        b"STLR\x02\x01\x01\x00".to_vec(),
    );
    bad("bad_magic", "open", "Does not start with STLR.", patch(0, b"STLX"));
    bad("unknown_version", "open", "Header version 3.", patch(4, &[3]));
    bad("bad_footer", "open", "Footer layout whose footer magic is wrong.", {
        let mut f = Raw {
            faststart: false,
            ..Raw::new(&ok_tl(), pic())
        }
        .bytes();
        let n = f.len();
        f[n - 4..].copy_from_slice(b"XXXX");
        f
    });
    bad(
        "index_count_too_large",
        "open",
        "Index count larger than the index chunk can hold.",
        patch(8 + 12, &1000u32.to_le_bytes()),
    );
    bad(
        "entry_out_of_bounds",
        "open",
        "An entry's offset + length runs past the end of the file.",
        patch(entry_at(1) + 12, &1_000_000u64.to_le_bytes()),
    );
    bad(
        "entry_offset_overflow",
        "open",
        "offset + length overflows 64 bits.",
        patch(entry_at(1) + 4, &(u64::MAX - 4).to_le_bytes()),
    );
    bad(
        "no_timeline",
        "open",
        "No entry with id 0.",
        patch(entry_at(0), &7u32.to_le_bytes()),
    );
    bad(
        "duplicate_id",
        "open",
        "Two entries with the same id.",
        patch(entry_at(1), &0u32.to_le_bytes()),
    );
    bad("zlib_bomb", "open", "The timeline decompresses to more than 16 MiB.", {
        let mut r = Raw::new(&ok_tl(), pic());
        let mut json = ok_tl().to_string().into_bytes();
        json.pop();
        json.extend(std::iter::repeat(b' ').take(17 << 20));
        json.push(b'}');
        r.timeline = zlib(&json);
        r.bytes()
    });
    bad("not_zlib", "open", "The timeline is not zlib data.", {
        let mut r = Raw::new(&ok_tl(), pic());
        r.timeline = ok_tl().to_string().into_bytes();
        r.bytes()
    });
    bad("bad_json", "open", "The timeline is not JSON.", {
        let mut r = Raw::new(&ok_tl(), pic());
        r.timeline = zlib(b"{\"v\": 2, \"visual\": ");
        r.bytes()
    });
    bad(
        "no_visual",
        "open",
        "The timeline has no visual track.",
        with_tl(json!({"v": 2})),
    );
    bad(
        "canvas_zero",
        "open",
        "Canvas width 0.",
        with_tl(json!({"v": 2, "visual": {"canvas": [0, 36], "fps": 10, "dur": 1, "scenes": []}})),
    );
    bad(
        "canvas_too_large",
        "open",
        "Canvas above 16384.",
        with_tl(json!({"v": 2, "visual": {"canvas": [20000, 36], "fps": 10, "dur": 1, "scenes": []}})),
    );
    bad(
        "fps_zero",
        "open",
        "Frame rate 0.",
        with_tl(json!({"v": 2, "visual": {"canvas": [64, 36], "fps": 0, "dur": 1, "scenes": []}})),
    );
    bad(
        "duration_too_long",
        "open",
        "Duration above 24 hours.",
        with_tl(json!({"v": 2, "visual": {"canvas": [64, 36], "fps": 10, "dur": 1e9, "scenes": []}})),
    );
    bad(
        "scene_reversed",
        "open",
        "A scene that ends before it starts.",
        with_tl(v2([64, 36], 1.0, json!([{"t0": 1, "t1": 0.5, "layers": []}]))),
    );
    bad(
        "scenes_overlap",
        "open",
        "Scenes that overlap.",
        with_tl(v2(
            [64, 36],
            2.0,
            json!([{"t0": 0, "t1": 1.5, "layers": []}, {"t0": 1, "t1": 2, "layers": []}]),
        )),
    );
    bad(
        "missing_picture",
        "open",
        "A layer refers to a picture id that does not exist.",
        with_tl(v2(
            [64, 36],
            1.0,
            json!([{"t0": 0, "t1": 1, "layers": [{"a": 5, "x": 0, "y": 0, "w": 8, "h": 8}]}]),
        )),
    );
    bad(
        "picture_is_track",
        "open",
        "A layer refers to a track entry.",
        Raw::new(
            &v2(
                [64, 36],
                1.0,
                json!([{"t0": 0, "t1": 1, "layers": [{"a": 4, "x": 0, "y": 0, "w": 8, "h": 8}]}]),
            ),
            vec![entry(4, b"trak", b"x")],
        )
        .bytes(),
    );
    bad(
        "empty_layer",
        "open",
        "A picture layer with width 0.",
        with_tl(v2(
            [64, 36],
            1.0,
            json!([{"t0": 0, "t1": 1, "layers": [{"a": 1, "x": 0, "y": 0, "w": 0, "h": 8}]}]),
        )),
    );
    bad(
        "crop_out_of_range",
        "open",
        "A crop window outside the picture.",
        with_tl(v2(
            [64, 36],
            1.0,
            json!([{"t0": 0, "t1": 1, "layers": [{"a": 1, "x": 0, "y": 0, "w": 8, "h": 8, "crop": [0.5, 0, 0.8, 1]}]}]),
        )),
    );
    bad(
        "bad_colour",
        "open",
        "A colour that is not #RRGGBB.",
        with_tl(v2(
            [64, 36],
            1.0,
            json!([{"t0": 0, "t1": 1, "layers": [{"r": [0, 0, 8, 8], "c": "red"}]}]),
        )),
    );
    bad(
        "unknown_feature",
        "open",
        "req lists a drawing feature the decoder does not have.",
        with_tl(
            json!({"v": 2, "req": ["hologram"], "visual": {"canvas": [64, 36], "fps": 10, "dur": 1, "scenes": []}}),
        ),
    );
    bad(
        "track_without_entry",
        "open",
        "A track whose id has no trak entry.",
        with_tl(
            json!({"v": 2, "visual": {"canvas": [64, 36], "fps": 10, "dur": 1, "scenes": []},
            "tracks": [{"id": 8, "type": "audio", "mime": "audio/mp4"}]}),
        ),
    );
    bad(
        "picture_too_large",
        "render",
        "A PNG whose header claims 20000 × 1 pixels: refused before decoding.",
        Raw::new(
            &ok_tl(),
            vec![entry(1, b"png ", &png(20000, 1, false, &vec![0; 60000]))],
        )
        .bytes(),
    );
    bad(
        "picture_corrupt",
        "render",
        "A picture entry whose bytes are not a valid file of its kind.",
        Raw::new(&ok_tl(), vec![entry(1, b"jpg ", b"\xff\xd8\xff not really a jpeg")]).bytes(),
    );
    out
}

// ------------------------------------------------------------------ expected results

/// What a conforming decoder reports for a valid file: container facts, the parsed timeline, runs, and the draw
/// list and next change at each time.
pub fn expected(bytes: &[u8], times: &[f64]) -> Value {
    let d = Decoder::open(Cursor::new(bytes.to_vec())).expect("valid case opens");
    let r = d.reader();
    let captions: Vec<Value> = d
        .timeline()
        .legacy
        .iter()
        .flat_map(|l| &l.captions)
        .map(|c| json!({"lang": c.lang, "cues": c.cues}))
        .collect();
    json!({
        "version": r.version(),
        "tier": r.tier(),
        "faststart": r.faststart(),
        "entries": r.entries().iter().map(|e| json!({"id": e.id, "kind": e.kind.as_str(), "length": e.len})).collect::<Vec<_>>(),
        "timeline": d.timeline(),
        "captions": captions,
        "frame_count": d.frame_count(),
        "runs": d.runs().iter().map(|r| [r.first, r.count]).collect::<Vec<_>>(),
        "frames": times.iter().map(|&t| json!({"t": t, "frame": d.frame_at(t).to_json(), "next_change": d.next_change(t)})).collect::<Vec<_>>(),
    })
}

/// The reference frame at `t`.
pub fn reference_frame(bytes: &[u8], t: f64) -> Rgb {
    let mut d = Decoder::open(Cursor::new(bytes.to_vec())).expect("valid case opens");
    Renderer::new().render(&mut d, t).expect("valid case renders")
}

/// Encode a frame as PNG.
pub fn frame_png(img: &Rgb) -> Vec<u8> {
    png(img.width, img.height, false, &img.pixels)
}

/// PSNR between two equally sized RGB buffers (99 when identical).
pub fn psnr(a: &[u8], b: &[u8]) -> f64 {
    assert_eq!(a.len(), b.len(), "frame sizes differ");
    let mse = a
        .iter()
        .zip(b)
        .map(|(x, y)| (f64::from(*x) - f64::from(*y)).powi(2))
        .sum::<f64>()
        / a.len() as f64;
    if mse == 0.0 {
        99.0
    } else {
        10.0 * (255.0f64 * 255.0 / mse).log10()
    }
}

// ------------------------------------------------------------------ robustness

/// Push any bytes through every decoder entry point. Must never panic, hang or exhaust memory: errors are fine.
/// Returns whether the file opened.
pub fn exercise(data: &[u8]) -> bool {
    let Ok(mut d) = Decoder::open(Cursor::new(data.to_vec())) else {
        return false;
    };
    let tl = d.timeline().clone();
    let _ = serde_json::to_vec(&tl);
    let entries: Vec<(u32, Kind)> = d.reader().entries().iter().map(|e| (e.id, e.kind)).collect();
    for &(id, kind) in &entries {
        if kind.is_picture() {
            let _ = d.picture(id);
        }
    }
    for t in &tl.tracks {
        let _ = d.track_data(t.id);
    }
    let dur = tl.visual.dur;
    for t in [
        -1.0,
        0.0,
        dur * 0.37,
        dur * 0.5,
        dur - 1e-9,
        dur,
        dur + 1.0,
        f64::NAN,
        f64::INFINITY,
        f64::NEG_INFINITY,
        f64::MAX,
    ] {
        let _ = d.frame_at(t).to_json();
        let _ = d.next_change(t);
    }
    if d.frame_count() <= 20_000 {
        let _ = d.runs();
    }
    let [w, h] = tl.visual.canvas;
    if u64::from(w) * u64::from(h) <= 1 << 18 {
        let mut r = Renderer::with_budget(64 << 20);
        for t in [dur * 0.25, dur * 0.75] {
            let _ = r.render(&mut d, t);
        }
    }
    true
}

/// Small deterministic random numbers (xorshift64*).
pub struct Rng(pub u64);

impl Rng {
    /// Next value.
    pub fn next_u64(&mut self) -> u64 {
        self.0 ^= self.0 >> 12;
        self.0 ^= self.0 << 25;
        self.0 ^= self.0 >> 27;
        self.0.wrapping_mul(0x2545_f491_4f6c_dd1d)
    }

    /// 0..n.
    pub fn below(&mut self, n: usize) -> usize {
        (self.next_u64() % n.max(1) as u64) as usize
    }
}

/// Damage `file` in one of several ways: flips, overwrites with boundary values, truncation, insertion, or a
/// structural change of the timeline JSON (re-compressed, so it reaches the timeline checks).
pub fn mutate(file: &[u8], rng: &mut Rng) -> Vec<u8> {
    let mut f = file.to_vec();
    let n = f.len();
    if n == 0 {
        return (0..rng.below(64)).map(|_| rng.next_u64() as u8).collect();
    }
    match rng.below(7) {
        0 => {
            for _ in 0..1 + rng.below(8) {
                let i = rng.below(n);
                f[i] ^= 1 << rng.below(8);
            }
        }
        1 => {
            // a header, index or chunk field set to a boundary value
            let i = rng.below(n.min(200));
            let v: [u8; 8] = match rng.below(4) {
                0 => [0; 8],
                1 => [0xff; 8],
                2 => (rng.next_u64() % 4096).to_le_bytes(),
                _ => (u64::MAX / 2 + rng.next_u64() % 16).to_le_bytes(),
            };
            let k = (n - i).min(1 + rng.below(8));
            f[i..i + k].copy_from_slice(&v[..k]);
        }
        2 => f.truncate(rng.below(n)),
        3 => {
            let i = rng.below(n);
            let junk: Vec<u8> = (0..1 + rng.below(32)).map(|_| rng.next_u64() as u8).collect();
            f.splice(i..i, junk);
        }
        4 => {
            let i = rng.below(n);
            f.drain(i..(i + 1 + rng.below(64)).min(n));
        }
        5 => {
            if let Some(g) = mutate_entry(file, rng) {
                return g;
            }
        }
        _ => {
            if let Some(g) = mutate_timeline(file, rng) {
                return g;
            }
        }
    }
    f
}

/// Damage bytes inside one stored picture or track, keeping the container valid.
fn mutate_entry(file: &[u8], rng: &mut Rng) -> Option<Vec<u8>> {
    let r = Reader::open(Cursor::new(file.to_vec())).ok()?;
    let e: Vec<_> = r.entries().iter().filter(|e| e.id != 0 && e.len > 0).collect();
    let e = e.get(rng.below(e.len()))?;
    let (off, len) = (e.offset as usize, e.len as usize);
    let mut f = file.to_vec();
    for _ in 0..1 + rng.below(16) {
        let i = off + rng.below(len);
        f[i] = match rng.below(3) {
            0 => f[i] ^ (1 << rng.below(8)),
            1 => 0xff,
            _ => rng.next_u64() as u8,
        };
    }
    Some(f)
}

fn mutate_timeline(file: &[u8], rng: &mut Rng) -> Option<Vec<u8>> {
    let mut r = Reader::open(Cursor::new(file.to_vec())).ok()?;
    let mut tl: Value = serde_json::from_slice(r.timeline_json()).ok()?;
    let weird = [
        json!(null),
        json!(-1),
        json!(0),
        json!(1e308),
        json!(-1e308),
        json!(5e-324),
        json!(4294967295u64),
        json!(9007199254740993u64),
        json!(""),
        json!("#zzzzzz"),
        json!([]),
        json!({}),
        json!(true),
        json!([1e308, -1e308, 0, 1]),
        json!([0, 0, 0, 0]),
        json!(1e9),
        json!("anim"),
    ];
    for _ in 0..1 + rng.below(3) {
        let mut paths = Vec::new();
        collect(&tl, &mut Vec::new(), &mut paths);
        let path = paths.get(rng.below(paths.len()))?.clone();
        let mut node = &mut tl;
        for p in &path {
            node = match p {
                Ok(i) => &mut node[*i],
                Err(k) => &mut node[k.as_str()],
            };
        }
        *node = match node.as_f64() {
            // half the time nudge a number, which keeps many files valid but unusual
            Some(v) if rng.below(2) == 0 => {
                let k = [-1.0, 0.0, 0.5, 0.999, 1.001, 2.0, 1000.0][rng.below(7)];
                json!(v * k + [0.0, 1e-4, -1e-4, 1.0, -1.0][rng.below(5)])
            }
            _ => weird[rng.below(weird.len())].clone(),
        };
    }
    let ids: Vec<(u32, [u8; 4])> = r
        .entries()
        .iter()
        .filter(|e| e.id != 0)
        .map(|e| (e.id, e.kind.0))
        .collect();
    let mut entries = Vec::new();
    for (id, kind) in ids {
        entries.push(Entry {
            id,
            kind,
            data: r.read(id).ok()?,
        });
    }
    Some(
        Raw {
            version: r.version(),
            ..Raw::new(&tl, entries)
        }
        .bytes(),
    )
}

type Path = Vec<Result<usize, String>>;

fn collect(v: &Value, at: &mut Path, out: &mut Vec<Path>) {
    out.push(at.clone());
    match v {
        Value::Array(a) => a.iter().enumerate().for_each(|(i, x)| {
            at.push(Ok(i));
            collect(x, at, out);
            at.pop();
        }),
        Value::Object(o) => o.iter().for_each(|(k, x)| {
            at.push(Err(k.clone()));
            collect(x, at, out);
            at.pop();
        }),
        _ => {}
    }
}
