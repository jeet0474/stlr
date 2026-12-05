//! Encoder behaviour: storage choice, sizing, dedup, timeline, tracks, project JSON.

use std::io::Cursor;

use stlr_decode::{decode_picture, Decoder};
use stlr_encode::stlr_format::{Kind, Layer, Track};
use stlr_encode::{Builder, Input, LayerOpts, Picture};

const QUAD_JPG: &[u8] = include_bytes!("../../stlr-decode/tests/data/quad.jpg");
const QUAD_WEBP: &[u8] = include_bytes!("../../stlr-decode/tests/data/quad.webp");

fn png(w: u32, h: u32, ch: u8, px: &[u8]) -> Vec<u8> {
    let mut out = Vec::new();
    let mut e = png::Encoder::new(&mut out, w, h);
    e.set_color(if ch == 4 {
        png::ColorType::Rgba
    } else {
        png::ColorType::Rgb
    });
    e.set_depth(png::BitDepth::Eight);
    e.write_header().unwrap().write_image_data(px).unwrap();
    out
}

/// Flat colour blocks: compresses far better losslessly.
fn flat(w: u32, h: u32) -> Vec<u8> {
    (0..w * h)
        .flat_map(|i| {
            if (i % w) < w / 2 {
                [30, 60, 200]
            } else {
                [250, 250, 250]
            }
        })
        .collect()
}

/// Smooth gradient with grain: photo-like, JPEG wins.
fn grainy(w: u32, h: u32) -> Vec<u8> {
    let mut s = 12345u32;
    (0..w * h)
        .flat_map(|i| {
            let (x, y) = (i % w, i / w);
            [0, 1, 2].map(|c| {
                s = s.wrapping_mul(1_103_515_245).wrapping_add(12345);
                let n = (s >> 16) % 24;
                (x * 200 / w + y * 40 / h + c * 10 + n) as u8
            })
        })
        .collect()
}

fn open(bytes: Vec<u8>) -> Decoder<Cursor<Vec<u8>>> {
    Decoder::open(Cursor::new(bytes)).unwrap()
}

fn stored(d: &mut Decoder<Cursor<Vec<u8>>>, id: u32) -> (Kind, Picture, Vec<u8>) {
    let (k, data) = d.picture(id).unwrap();
    (k, decode_picture(k, &data).unwrap(), data)
}

fn full(b: &mut Builder, input: Input, w: f64, h: f64) -> u32 {
    b.picture(input, w, h, false).unwrap()
}

#[test]
fn storage_choice_follows_the_content() {
    let mut b = Builder::new([256, 256], 30.0, 1);
    let slide = full(&mut b, Input::Bytes(png(256, 256, 3, &flat(256, 256))), 256.0, 256.0);
    let photo = full(&mut b, Input::Bytes(png(256, 256, 3, &grainy(256, 256))), 256.0, 256.0);
    let jpg = full(&mut b, Input::Bytes(QUAD_JPG.to_vec()), 16.0, 16.0);
    let alpha = full(
        &mut b,
        Input::Bytes(png(2, 2, 4, &[9, 9, 9, 0, 9, 9, 9, 255, 1, 2, 3, 128, 4, 5, 6, 255])),
        2.0,
        2.0,
    );
    let exact = b
        .picture(Input::Bytes(png(64, 64, 3, &grainy(64, 64))), 64.0, 64.0, true)
        .unwrap();
    let mut d = open(b.to_bytes().unwrap());
    assert_eq!(stored(&mut d, slide).0, Kind::WEBP, "flat graphics stay lossless");
    let (k, p, _) = stored(&mut d, slide);
    assert_eq!(
        (k, &p.pixels[..], p.width),
        (Kind::WEBP, &flat(256, 256)[..], 256),
        "lossless is exact"
    );
    assert_eq!(stored(&mut d, photo).0, Kind::JPG, "photo-like pictures become JPEG");
    assert_eq!(
        stored(&mut d, jpg).2,
        QUAD_JPG,
        "JPEG at its size is stored byte for byte"
    );
    let (k, p, _) = stored(&mut d, alpha);
    assert_eq!((k, p.channels, p.pixels[7]), (Kind::WEBP, 4, 255), "alpha kept");
    assert_eq!(
        stored(&mut d, exact).0,
        Kind::PNG,
        "a PNG marked lossless is kept as given"
    );
}

#[test]
fn pictures_are_stored_at_the_size_the_tier_needs() {
    let src = png(64, 32, 3, &grainy(64, 32));
    let mut b = Builder::new([64, 64], 30.0, 1);
    let small = full(&mut b, Input::Bytes(src.clone()), 16.0, 16.0);
    let zoom = b
        .layer(
            Input::Bytes(src.clone()),
            0.0,
            0.0,
            16.0,
            8.0,
            LayerOpts {
                crop: Some([0.0, 0.0, 0.5, 0.5]),
                ..Default::default()
            },
        )
        .unwrap();
    let big = full(&mut b, Input::Bytes(src.clone()), 640.0, 320.0);
    let Layer::Picture(zoom) = zoom else { panic!() };
    let mut d = open(b.to_bytes().unwrap());
    let (_, p, _) = stored(&mut d, small);
    assert_eq!((p.width, p.height), (16, 8), "fits 16x16, keeps the aspect ratio");
    let (_, p, _) = stored(&mut d, zoom.a);
    assert_eq!(
        (p.width, p.height),
        (32, 16),
        "half-picture crop shown at 16 px needs 32 px"
    );
    let (_, p, _) = stored(&mut d, big);
    assert_eq!((p.width, p.height), (64, 32), "never enlarged");

    let mut b = Builder::new([64, 64], 30.0, 0);
    let id = full(&mut b, Input::Bytes(src), 48.0, 24.0);
    let (_, p, _) = stored(&mut open(b.to_bytes().unwrap()), id);
    assert_eq!(p.width, 32, "tier 0 stores 2/3 of the displayed size");
}

#[test]
fn each_picture_is_stored_once() {
    let mut b = Builder::new([64, 64], 30.0, 1);
    let a = full(&mut b, Input::Bytes(png(32, 32, 3, &flat(32, 32))), 32.0, 32.0);
    let again = full(&mut b, Input::Bytes(png(32, 32, 3, &flat(32, 32))), 32.0, 32.0);
    let as_pixels = full(
        &mut b,
        Input::Pixels(Picture {
            width: 32,
            height: 32,
            channels: 3,
            pixels: flat(32, 32),
        }),
        32.0,
        32.0,
    );
    let webp = full(&mut b, Input::Bytes(QUAD_WEBP.to_vec()), 16.0, 16.0);
    let jpeg_of_same = full(&mut b, Input::Bytes(QUAD_JPG.to_vec()), 16.0, 16.0);
    let mut changed = flat(32, 32);
    changed[..3 * 6].fill(0); // a small local change: a different picture
    let other = full(&mut b, Input::Bytes(png(32, 32, 3, &changed)), 32.0, 32.0);
    assert_eq!((again, as_pixels, jpeg_of_same), (a, a, webp));
    assert_ne!(other, a);
    assert_eq!((b.stats.references, b.stats.stored, b.stats.near_duplicates), (6, 3, 1));

    let mut b = Builder::new([64, 64], 30.0, 1);
    b.near_dup = false;
    let w = full(&mut b, Input::Bytes(QUAD_WEBP.to_vec()), 16.0, 16.0);
    assert_ne!(full(&mut b, Input::Bytes(QUAD_JPG.to_vec()), 16.0, 16.0), w);
}

#[test]
fn timeline_tracks_and_first_use_order() {
    let mut b = Builder::new([64, 64], 25.0, 1);
    b.meta.insert("title".into(), "test".into());
    let late = b
        .layer(
            Input::Bytes(QUAD_WEBP.to_vec()),
            0.0,
            0.0,
            16.0,
            16.0,
            LayerOpts::default(),
        )
        .unwrap();
    let early = b
        .layer(
            Input::Bytes(png(8, 8, 3, &flat(8, 8))),
            0.0,
            0.0,
            8.0,
            8.0,
            LayerOpts {
                to: Some([8.0, 8.0, 8.0, 8.0]),
                ..Default::default()
            },
        )
        .unwrap();
    b.scene(
        0.0,
        2.0,
        vec![early, Builder::rect([0.0, 0.0, 4.0, 4.0], "#ff0000", 0.0, None)],
    );
    b.scene(2.0, 5.0, vec![late]);
    let vtt = b"WEBVTT\n\n00:00.000 --> 00:01.000\nHi\n".to_vec();
    let track = Track {
        id: 0,
        kind: "subtitles".into(),
        mime: "text/vtt".into(),
        start: 0.5,
        lang: Some("en".into()),
        title: None,
        default: true,
        role: None,
    };
    let tid = b.add_track(track, vtt.clone());
    b.chapter(2.0, "Two");
    b.chapter(0.5, "One"); // added out of order: stored sorted, as SPEC requires
    let mut d = open(b.to_bytes().unwrap());
    let t = d.timeline().clone();
    assert_eq!(
        (t.v, t.req.clone(), t.visual.dur, t.visual.fps),
        (2, vec!["anim".to_string()], 5.0, 25.0)
    );
    assert_eq!(
        (
            t.tracks[0].id,
            t.chapters[0].title.as_str(),
            t.chapters[1].title.as_str(),
            t.meta["title"].as_str()
        ),
        (tid, "One", "Two", Some("test"))
    );
    assert_eq!(d.track_data(tid).unwrap(), vtt, "tracks stored unchanged");
    let order: Vec<u32> = d.reader().entries().iter().map(|e| e.id).collect();
    assert_eq!(
        order,
        vec![0, 2, tid, 1],
        "timeline, then pictures and tracks by first use"
    );
    assert!(d.reader().faststart());
}

#[test]
fn project_json_builds_a_file() {
    let dir = std::env::temp_dir().join(format!("stlr-project-{}", std::process::id()));
    std::fs::create_dir_all(dir.join("pics")).unwrap();
    std::fs::write(dir.join("pics/a.png"), png(32, 32, 3, &flat(32, 32))).unwrap();
    std::fs::write(dir.join("pics/b.jpg"), QUAD_JPG).unwrap();
    std::fs::write(dir.join("en.vtt"), b"WEBVTT\n").unwrap();
    let project = r##"{
      "canvas": [64, 64], "fps": 24, "tier": 1, "bg": "#101010", "meta": {"title": "demo"},
      "scenes": [
        {"t0": 0, "t1": 2, "layers": [{"picture": "pics/a.png", "x": 0, "y": 0, "w": 32, "h": 32, "lossless": true}]},
        {"t0": 2, "t1": 4, "layers": [{"r": [0, 0, 64, 64], "c": "#000000"},
                                      {"picture": "pics/b.jpg", "x": 8, "y": 8, "w": 16, "h": 16, "fi": 0.5}]}],
      "tracks": [{"file": "en.vtt", "lang": "en", "default": true}],
      "chapters": [{"t": 2, "title": "Second"}]
    }"##;
    std::fs::write(dir.join("p.json"), project).unwrap();
    let out = dir.join("out/p.stlr");
    stlr_encode::project::load(dir.join("p.json"))
        .unwrap()
        .write_file(&out)
        .unwrap();
    let one = dir.join("out/one.stlr");
    stlr_encode::project::load_with_threads(dir.join("p.json"), 1)
        .unwrap()
        .write_file(&one)
        .unwrap();
    assert_eq!(
        std::fs::read(&one).unwrap(),
        std::fs::read(&out).unwrap(),
        "one thread and all cores give the same file"
    );
    let d = Decoder::open(std::fs::File::open(&out).unwrap()).unwrap();
    let t = d.timeline();
    assert_eq!(
        (t.visual.bg.as_str(), t.visual.scenes.len(), t.tracks[0].kind.as_str()),
        ("#101010", 2, "subtitles")
    );
    assert_eq!((t.tracks[0].mime.as_str(), t.chapters.len()), ("text/vtt", 1));

    std::fs::write(
        dir.join("bad.json"),
        r#"{"canvas": [64, 64], "scenes": [{"t0": 0, "t1": 1, "layers": [{"picture": "x.png", "x": 0}]}]}"#,
    )
    .unwrap();
    assert!(
        stlr_encode::project::load(dir.join("bad.json")).is_err(),
        "incomplete layer is an error"
    );
    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn small_and_edge_pixels_count_for_near_duplicates() {
    let px = |w: u32, h: u32, f: &dyn Fn(u32, u32) -> [u8; 3]| {
        Input::Pixels(Picture {
            width: w,
            height: h,
            channels: 3,
            pixels: (0..w * h).flat_map(|i| f(i % w, i / w)).collect(),
        })
    };
    let mut b = Builder::new([64, 64], 30.0, 1);
    // under 8 px on a side: no whole 8×8 block, so these used to be merged without comparing a pixel
    let red = full(&mut b, px(6, 6, &|_, _| [255, 0, 0]), 6.0, 6.0);
    let blue = full(&mut b, px(6, 6, &|_, _| [0, 0, 255]), 6.0, 6.0);
    let line_a = full(&mut b, px(1, 20, &|_, _| [0, 0, 0]), 1.0, 20.0);
    let line_b = full(&mut b, px(1, 20, &|_, _| [255, 255, 255]), 1.0, 20.0);
    // 20×20: identical except the last 4 columns, which fall outside every whole 8×8 block
    let base = |x: u32, y: u32| [(x * 12) as u8, (y * 12) as u8, 100];
    let a = full(&mut b, px(20, 20, &base), 20.0, 20.0);
    let edge = full(
        &mut b,
        px(20, 20, &|x, y| if x >= 16 { [255, 255, 255] } else { base(x, y) }),
        20.0,
        20.0,
    );
    assert_ne!(red, blue);
    assert_ne!(line_a, line_b);
    assert_ne!(a, edge);
}

#[test]
fn pixel_input_follows_the_decoder_limits() {
    let mut b = Builder::new([64, 64], 30.0, 1);
    let pic = |w: u32, h: u32, ch: u8, n: usize| {
        Input::Pixels(Picture {
            width: w,
            height: h,
            channels: ch,
            pixels: vec![0; n],
        })
    };
    // width * height * channels overflowed u32 here and matched a short buffer
    assert!(b.picture(pic(65536, 65536, 4, 0), 8.0, 8.0, false).is_err());
    assert!(
        b.picture(pic(16385, 1, 3, 16385 * 3), 8.0, 8.0, false).is_err(),
        "side over the limit"
    );
    assert!(
        b.picture(pic(8192, 8192, 3, 8192 * 8192 * 3), 8.0, 8.0, false).is_err(),
        "over 64 MiB as RGBA"
    );
    assert!(b.picture(pic(0, 4, 3, 0), 8.0, 8.0, false).is_err());
    assert!(b.picture(pic(4, 4, 2, 32), 8.0, 8.0, false).is_err());
    assert!(b.picture(pic(4, 4, 3, 47), 8.0, 8.0, false).is_err());
    assert!(b.picture(pic(4, 4, 3, 49), 8.0, 8.0, false).is_err());
    assert!(b.picture(pic(4, 4, 3, 48), 8.0, 8.0, false).is_ok());
}
