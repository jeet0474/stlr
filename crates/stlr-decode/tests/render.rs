//! L3 tests: picture decoding, resampling, compositing (SPEC 3.3).
#![cfg(feature = "render")]

use std::io::Cursor;

use serde_json::{json, Value};
use stlr_decode::stlr_format::{Kind, Timeline, Writer};
use stlr_decode::{decode_picture, Decoder, Renderer, Rgb};

const QUAD_JPG: &[u8] = include_bytes!("data/quad.jpg");
const QUAD_WEBP: &[u8] = include_bytes!("data/quad.webp");
const QUAD_PNG: &[u8] = include_bytes!("data/quad_palette.png");
const RED: [u8; 3] = [220, 40, 40];
const GREEN: [u8; 3] = [40, 200, 60];
const BLUE: [u8; 3] = [40, 60, 220];
const YELLOW: [u8; 3] = [240, 220, 40];

fn png(w: u32, h: u32, color: png::ColorType, px: &[u8]) -> Vec<u8> {
    let mut out = Vec::new();
    let mut e = png::Encoder::new(&mut out, w, h);
    e.set_color(color);
    e.set_depth(png::BitDepth::Eight);
    e.write_header().unwrap().write_image_data(px).unwrap();
    out
}

fn decoder(scenes: Value, pictures: Vec<(u32, Kind, Vec<u8>)>) -> Decoder<Cursor<Vec<u8>>> {
    let t: Timeline = serde_json::from_value(json!({"v": 2, "req": ["anim"],
        "visual": {"canvas": [32, 32], "fps": 10, "dur": 4, "bg": "#000000", "scenes": scenes}}))
    .unwrap();
    let mut w = Writer::new(1);
    w.timeline(&t).unwrap();
    for (id, k, data) in pictures {
        w.add(id, k, data).unwrap();
    }
    Decoder::open(Cursor::new(w.to_bytes().unwrap())).unwrap()
}

fn at(img: &Rgb, x: u32, y: u32) -> [u8; 3] {
    let i = ((y * img.width + x) * 3) as usize;
    [img.pixels[i], img.pixels[i + 1], img.pixels[i + 2]]
}

fn near(a: [u8; 3], b: [u8; 3], tol: i32) -> bool {
    a.iter()
        .zip(b)
        .all(|(x, y)| (i32::from(*x) - i32::from(y)).abs() <= tol)
}

#[test]
fn decodes_every_picture_kind() {
    let w = decode_picture(Kind::WEBP, QUAD_WEBP).unwrap();
    assert_eq!((w.width, w.height, w.channels), (16, 16, 3));
    assert_eq!(&w.pixels[..3], &RED, "lossless WebP is exact");
    let j = decode_picture(Kind::JPG, QUAD_JPG).unwrap();
    assert!(near([j.pixels[0], j.pixels[1], j.pixels[2]], RED, 6));
    let p = decode_picture(Kind::PNG, QUAD_PNG).unwrap();
    assert_eq!((p.width, p.channels), (16, 3), "palette expanded to RGB");
    let g = decode_picture(
        Kind::PNG,
        &png(2, 1, png::ColorType::GrayscaleAlpha, &[10, 255, 200, 0]),
    )
    .unwrap();
    assert_eq!(
        (g.channels, &g.pixels[..]),
        (4, &[10, 10, 10, 255, 200, 200, 200, 0][..])
    );
    assert!(decode_picture(Kind::TRAK, QUAD_WEBP).is_err());
    assert!(decode_picture(Kind::JPG, b"not a jpeg").is_err());
}

#[test]
fn oversized_picture_is_refused_before_decoding() {
    let wide = png(20000, 1, png::ColorType::Grayscale, &vec![0; 20000]);
    assert!(decode_picture(Kind::PNG, &wide).unwrap_err().contains("out of range"));
}

#[test]
fn background_rects_and_exact_paste() {
    let mut d = decoder(
        json!([{"t0": 0, "t1": 4, "layers": [
            {"a": 1, "x": 8, "y": 8, "w": 16, "h": 16},
            {"r": [0, 0, 4, 4], "c": "#ffffff"},
            {"r": [20, 0, 10, 10], "c": "#00ff00", "s": 2}]}]),
        vec![(1, Kind::WEBP, QUAD_WEBP.to_vec())],
    );
    let img = Renderer::new().render(&mut d, 1.0).unwrap();
    assert_eq!((img.width, img.height), (32, 32));
    assert_eq!(at(&img, 31, 31), [0, 0, 0], "background");
    assert_eq!(at(&img, 3, 3), [255, 255, 255], "filled rect, inclusive edge");
    assert_eq!(at(&img, 4, 4), [0, 0, 0]);
    assert_eq!(at(&img, 8, 8), RED, "picture pasted 1:1");
    assert_eq!(at(&img, 23, 23), YELLOW);
    assert_eq!(at(&img, 21, 5), [0, 255, 0], "outline, 2 px inside");
    assert_eq!(at(&img, 22, 5), [0, 0, 0], "outline interior empty");
}

#[test]
fn fade_blends_over_previous_scene() {
    let red = png(1, 1, png::ColorType::Rgb, &[255, 0, 0]);
    let blue = png(1, 1, png::ColorType::Rgb, &[0, 0, 255]);
    let mut d = decoder(
        json!([
            {"t0": 0, "t1": 2, "layers": [{"a": 1, "x": 0, "y": 0, "w": 32, "h": 32}]},
            {"t0": 2, "t1": 4, "layers": [{"a": 2, "x": 0, "y": 0, "w": 32, "h": 32, "fi": 1}]}]),
        vec![(1, Kind::PNG, red), (2, Kind::PNG, blue)],
    );
    let mut r = Renderer::new();
    let mid = r.render(&mut d, 2.5).unwrap();
    let p = at(&mid, 16, 16);
    assert!(near(p, [128, 0, 127], 1), "half red, half blue: {p:?}");
    assert_eq!(at(&r.render(&mut d, 3.5).unwrap(), 16, 16), [0, 0, 255]);
}

#[test]
fn crop_selects_part_of_the_picture_and_downscale_keeps_flat_colour() {
    let mut d = decoder(
        json!([{"t0": 0, "t1": 4, "layers": [
            {"a": 1, "x": 0, "y": 0, "w": 32, "h": 32, "crop": [0.5, 0.5, 0.5, 0.5]}]}]),
        vec![(1, Kind::WEBP, QUAD_WEBP.to_vec())],
    );
    let img = Renderer::new().render(&mut d, 1.0).unwrap();
    assert_eq!(at(&img, 16, 16), YELLOW, "bottom-right quadrant, enlarged 4x");

    let mut d = decoder(
        json!([{"t0": 0, "t1": 4, "layers": [{"a": 1, "x": 0, "y": 0, "w": 8, "h": 8}]}]),
        vec![(1, Kind::WEBP, QUAD_WEBP.to_vec())],
    );
    let img = Renderer::new().render(&mut d, 1.0).unwrap();
    // Lanczos rings slightly near the edges, exactly as PIL does (PIL gives (218, 41, 41) here as well)
    assert_eq!(at(&img, 1, 1), [218, 41, 41]);
    assert!(near(at(&img, 6, 6), YELLOW, 3) && near(at(&img, 1, 6), BLUE, 3) && near(at(&img, 6, 1), GREEN, 3));
}

#[test]
fn alpha_and_opacity() {
    // a white picture whose right pixel is half transparent, over a black background
    let px = png(2, 1, png::ColorType::Rgba, &[255, 255, 255, 255, 255, 255, 255, 128]);
    let mut d = decoder(
        json!([{"t0": 0, "t1": 4, "layers": [{"a": 1, "x": 0, "y": 0, "w": 2, "h": 1}]}]),
        vec![(1, Kind::PNG, px)],
    );
    let img = Renderer::new().render(&mut d, 1.0).unwrap();
    assert_eq!((at(&img, 0, 0), at(&img, 1, 0)), ([255; 3], [128; 3]));
}

#[test]
fn moving_layers_are_not_cached_but_still_correct() {
    let mut d = decoder(
        json!([{"t0": 0, "t1": 4, "layers": [
            {"a": 1, "x": 0, "y": 0, "w": 32, "h": 32, "crop": [0, 0, 0.5, 0.5], "crop1": [0.5, 0.5, 0.5, 0.5]}]}]),
        vec![(1, Kind::WEBP, QUAD_WEBP.to_vec())],
    );
    let mut r = Renderer::with_budget(1);
    assert_eq!(at(&r.render(&mut d, 0.01).unwrap(), 16, 16), RED);
    assert_eq!(at(&r.render(&mut d, 3.99).unwrap(), 16, 16), YELLOW);
}

/// `STLR_BENCH="a.stlr;b.stlr" cargo test --release -p stlr-decode --test render bench -- --ignored --nocapture`
/// Time per frame for moving (pan, zoom, fade) and still frames, and a hash of all pixels drawn, which must not
/// change when the renderer is optimised.
#[test]
#[ignore]
fn bench() {
    use std::hash::{Hash, Hasher};
    for path in std::env::var("STLR_BENCH").unwrap().split(';') {
        let mut d = Decoder::open(std::fs::File::open(path).unwrap()).unwrap();
        let fps = d.timeline().visual.fps;
        let mut r = Renderer::new();
        let mut h = std::collections::hash_map::DefaultHasher::new();
        let (mut moving, mut still, mut repeat) = ((0, 0.0), (0, 0.0), (0, 0.0));
        for run in d.runs().into_iter().step_by(7).take(120) {
            let frames = if run.count == 1 {
                vec![run.first]
            } else {
                vec![run.first, run.first + run.count - 1]
            };
            for (k, f) in frames.into_iter().enumerate() {
                let t = (f as f64 + 0.5) / fps;
                let s = std::time::Instant::now();
                let img = r.render(&mut d, t).unwrap();
                let ms = s.elapsed().as_secs_f64() * 1000.0;
                let slot = match (run.count, k) {
                    (1, _) => &mut moving,
                    (_, 0) => &mut still,
                    _ => &mut repeat,
                };
                slot.0 += 1;
                slot.1 += ms;
                img.pixels.hash(&mut h);
            }
        }
        eprintln!(
            "{path}: moving {} frames {:.1} ms each, still {} frames {:.1} ms each (repeated {:.1} ms), pixels hash {:016x}",
            moving.0,
            moving.1 / moving.0.max(1) as f64,
            still.0,
            still.1 / still.0.max(1) as f64,
            repeat.1 / repeat.0.max(1) as f64,
            h.finish()
        );
    }
}

/// Found by fuzzing: png 0.18.1 panics expanding a palette that is not whole RGB entries (here 91 bytes).
/// The chunks carry correct checksums, so this reaches the palette in any build, not only under the fuzzer.
#[test]
fn png_with_broken_palette_is_an_error_not_a_panic() {
    fn crc(bytes: &[u8]) -> u32 {
        !bytes.iter().fold(!0u32, |c, &b| {
            (0..8).fold(c ^ u32::from(b), |c, _| {
                if c & 1 == 1 {
                    0xEDB8_8320 ^ (c >> 1)
                } else {
                    c >> 1
                }
            })
        })
    }
    fn chunk(out: &mut Vec<u8>, kind: &[u8; 4], data: &[u8]) {
        out.extend((data.len() as u32).to_be_bytes());
        let body = [&kind[..], data].concat();
        out.extend(&body);
        out.extend(crc(&body).to_be_bytes());
    }
    let mut png = b"\x89PNG\r\n\x1a\n".to_vec();
    chunk(&mut png, b"IHDR", &[0, 0, 0, 16, 0, 0, 0, 16, 2, 3, 0, 0, 0]); // 16x16, 2-bit palette
    chunk(&mut png, b"PLTE", &[40; 91]);
    // the fuzzer's pixel data (zlib)
    chunk(
        &mut png,
        b"IDAT",
        &[
            120, 156, 99, 248, 255, 63, 148, 129, 51, 73, 78, 242, 222, 103, 16, 209, 9, 0, 229, 91, 31, 225,
        ],
    );
    chunk(&mut png, b"IEND", &[]);
    assert!(decode_picture(Kind::PNG, &png).is_err());
}

/// Cache cost: plays each file in order (every distinct frame), at the default budget and at 64 MiB, and prints how
/// often pictures were decoded and resized and how long it took. The pixels hash must not depend on the budget.
/// `STLR_BENCH="a.stlr;b.stlr" cargo test --release -p stlr-decode --test render cache_bench -- --ignored --nocapture`
#[test]
#[ignore]
fn cache_bench() {
    use std::hash::{Hash, Hasher};
    for path in std::env::var("STLR_BENCH").unwrap().split(';') {
        let mut hashes = Vec::new();
        for budget in [512usize << 20, 64 << 20] {
            let mut d = Decoder::open(std::fs::File::open(path).unwrap()).unwrap();
            let fps = d.timeline().visual.fps;
            let pictures = d
                .timeline()
                .visual
                .scenes
                .iter()
                .flat_map(|s| {
                    s.layers.iter().filter_map(|l| match l {
                        stlr_decode::stlr_format::Layer::Picture(p) => Some(p.a),
                        _ => None,
                    })
                })
                .collect::<std::collections::HashSet<_>>()
                .len();
            let mut r = Renderer::with_budget(budget);
            let mut h = std::collections::hash_map::DefaultHasher::new();
            let s = std::time::Instant::now();
            for run in d.runs() {
                r.render(&mut d, (run.first as f64 + 0.5) / fps)
                    .unwrap()
                    .pixels
                    .hash(&mut h);
            }
            let st = r.stats();
            eprintln!(
                "{path} budget {} MiB: {pictures} pictures, {} decodes, {} resizes, {:.2} s",
                budget >> 20,
                st.decodes,
                st.resizes,
                s.elapsed().as_secs_f64()
            );
            hashes.push(h.finish());
        }
        assert!(
            hashes.windows(2).all(|w| w[0] == w[1]),
            "{path}: pixels depend on the cache budget"
        );
    }
}

#[test]
fn canvas_over_the_render_limit_is_an_error_not_an_allocation() {
    let open = |side: u32| {
        let t: Timeline = serde_json::from_value(json!({"v": 2,
            "visual": {"canvas": [side, side], "fps": 10, "dur": 1, "scenes": []}}))
        .unwrap();
        let mut w = Writer::new(1);
        w.timeline(&t).unwrap();
        Decoder::open(Cursor::new(w.to_bytes().unwrap())).unwrap()
    };
    // 16384×16384 is a valid file (768 MiB as RGB): it opens, but the renderer refuses to draw it
    let mut d = open(16384);
    assert!(matches!(
        Renderer::new().render(&mut d, 0.5),
        Err(stlr_decode::Error::TooLarge(_))
    ));
    assert_eq!(d.runs_iter().count(), 1, "runs need no frames drawn");
    let mut d = open(8192); // 192 MiB: inside the limit
    assert_eq!(Renderer::new().render(&mut d, 0.5).unwrap().width, 8192);
}

#[test]
fn huge_stroke_and_far_rects_clip_without_overflow() {
    // found by fuzzing: a stroke of 5.6e89 made the edge arithmetic overflow
    let mut d = decoder(
        json!([{"t0": 0, "t1": 4, "layers": [
            {"r": [30, 4, 24, 20], "c": "#00ff00", "s": 5.5e89},
            {"r": [-1e300, -1e300, 1e300, 1e300], "c": "#0000ff", "s": 3},
            {"r": [2, 2, 4, 4], "c": "#ff0000", "s": 1}]}]),
        vec![],
    );
    let img = Renderer::new().render(&mut d, 1.0).unwrap();
    assert_eq!(at(&img, 31, 5), [0, 255, 0], "a stroke wider than the rect fills it");
    assert_eq!(at(&img, 2, 2), [255, 0, 0]);
    assert_eq!(at(&img, 3, 3), [0, 0, 0], "a 1 px outline leaves the inside");
}
