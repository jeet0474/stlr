use std::io::Cursor;

use serde_json::{json, Value};
use stlr_decode::stlr_format::{Kind, Timeline, Writer};
use stlr_decode::{Base, Decoder, Draw, Error, Run};

type Dec = Decoder<Cursor<Vec<u8>>>;

fn file(visual: Value, extra: Value) -> Vec<u8> {
    let mut t = json!({"v": 2, "visual": visual});
    for (k, v) in extra.as_object().unwrap() {
        t[k] = v.clone();
    }
    let t: Timeline = serde_json::from_value(t).unwrap();
    let mut w = Writer::new(1);
    w.timeline(&t).unwrap();
    w.add(1, Kind::PNG, b"png-1".to_vec()).unwrap();
    w.add(2, Kind::JPG, b"jpg-2".to_vec()).unwrap();
    w.add(3, Kind::TRAK, b"m4a-3".to_vec()).unwrap();
    w.to_bytes().unwrap()
}

fn open(visual: Value) -> Dec {
    Decoder::open(Cursor::new(file(visual, json!({"req": ["anim"]})))).unwrap()
}

/// 0-4 s: picture 1 + a flash rect at 0-0.5 s; gap 4-5 s; 5-10 s: picture 2 fading in over 1 s, zooming in.
fn sample() -> Dec {
    open(
        json!({"canvas": [100, 100], "fps": 10, "dur": 10, "bg": "#102030", "scenes": [
        {"t0": 0, "t1": 4, "layers": [
            {"a": 1, "x": 0, "y": 0, "w": 100, "h": 100},
            {"r": [10, 10, 20, 20], "c": "#ff0000", "s": 2, "t": [0, 0.5]},
            {"shape": "star"}]},
        {"t0": 5, "t1": 10, "layers": [
            {"a": 2, "x": 0, "y": 0, "w": 100, "h": 100, "fi": 1, "crop": [0, 0, 1, 1], "crop1": [0.5, 0.5, 0.5, 0.5]}]}]}),
    )
}

fn pic(d: &Draw) -> ([f64; 4], [f64; 4], f64) {
    match *d {
        Draw::Picture { src, dst, opacity, .. } => (src, dst, opacity),
        _ => panic!("not a picture"),
    }
}

#[test]
fn static_scene_and_timed_rect() {
    let d = sample();
    let f = d.frame_at(0.2);
    assert_eq!(f.scene, Some(0));
    assert_eq!(f.base, Base::Background([0x10, 0x20, 0x30]));
    assert_eq!(f.draws.len(), 2, "picture + rect; the unknown layer is skipped");
    assert_eq!(pic(&f.draws[0]), ([0.0, 0.0, 1.0, 1.0], [0.0, 0.0, 100.0, 100.0], 1.0));
    assert_eq!(
        f.draws[1],
        Draw::Rect {
            layer: 1,
            dst: [10.0, 10.0, 20.0, 20.0],
            color: [255, 0, 0],
            stroke: 2.0
        }
    );
    assert_eq!(d.frame_at(0.5).draws.len(), 1, "window end is exclusive");
}

#[test]
fn gap_shows_background() {
    let f = sample().frame_at(4.5);
    assert_eq!((f.scene, f.draws.len()), (None, 0));
    assert_eq!(f.base, Base::Background([0x10, 0x20, 0x30]));
}

#[test]
fn fade_and_crossfade_base() {
    let d = sample();
    let f = d.frame_at(5.25);
    assert!(matches!(f.base, Base::PreviousFrame { at } if (at - (5.0 - 1e-4)).abs() < 1e-12));
    assert!((pic(&f.draws[0]).2 - 0.25).abs() < 1e-12);
    let f = d.frame_at(6.5);
    assert_eq!(pic(&f.draws[0]).2, 1.0);
    assert_eq!(
        f.base,
        Base::Background([0x10, 0x20, 0x30]),
        "no cross-fade once fully visible"
    );
}

#[test]
fn zoom_progress() {
    let d = sample();
    let (src, dst, _) = pic(&d.frame_at(7.5).draws[0]); // halfway through the 5 s scene
    assert_eq!(src, [0.25, 0.25, 0.75, 0.75]);
    assert_eq!(dst, [0.0, 0.0, 100.0, 100.0]);
}

#[test]
fn ease_and_moving_rect_rounding() {
    let d = open(
        json!({"canvas": [100, 100], "fps": 10, "dur": 2, "scenes": [{"t0": 0, "t1": 2, "layers": [
        {"a": 1, "x": 0, "y": 0, "w": 10, "h": 10, "to": [50.4, 0, 11, 10], "ease": "inout", "t": [0, 2]}]}]}),
    );
    let (_, dst, _) = pic(&d.frame_at(0.5).draws[0]); // p = 0.25 -> smoothstep 0.15625
    assert_eq!(
        dst,
        [(50.4f64 * 0.15625).round(), 0.0, (10.0f64 + 0.15625).round(), 10.0]
    );
}

#[test]
fn fade_counts_from_when_the_layer_appears() {
    let d = open(
        json!({"canvas": [100, 100], "fps": 10, "dur": 4, "scenes": [{"t0": 0, "t1": 4, "layers": [
        {"a": 1, "x": 0, "y": 0, "w": 100, "h": 100, "fi": 1, "t": [2, 4]}]}]}),
    );
    assert!((pic(&d.frame_at(2.5).draws[0]).2 - 0.5).abs() < 1e-12);
}

#[test]
fn runs_merge_identical_frames() {
    let d = sample();
    let runs = d.runs();
    assert_eq!(runs.iter().map(|r| r.count).sum::<u64>(), 100);
    // 0-0.5 s with the flash (5 frames), 0.5-4 s static (35), gap (10), then every frame of the zoom changes (50).
    assert_eq!(
        &runs[..3],
        &[
            Run { first: 0, count: 5 },
            Run { first: 5, count: 35 },
            Run { first: 40, count: 10 }
        ]
    );
    assert_eq!(runs.len(), 3 + 50);
}

#[test]
fn next_change_points() {
    let d = sample();
    assert_eq!(d.next_change(0.1), Some(0.5), "flash ends");
    assert_eq!(d.next_change(1.0), Some(4.0), "scene ends");
    assert_eq!(d.next_change(4.2), Some(5.0), "next scene starts");
    assert!(
        (d.next_change(6.0).unwrap() - 6.1).abs() < 1e-9,
        "moving: one frame later"
    );
    assert_eq!(d.next_change(10.0), None);
}

#[test]
fn l1_pictures_and_tracks() {
    let mut d = Decoder::open(Cursor::new(file(
        json!({"canvas": [10, 10], "fps": 1, "dur": 1, "scenes": []}),
        json!({"tracks": [{"id": 3, "type": "audio", "mime": "audio/mp4"}]}),
    )))
    .unwrap();
    assert_eq!(d.picture(2).unwrap(), (Kind::JPG, b"jpg-2".to_vec()));
    assert!(matches!(d.picture(3), Err(Error::WrongKind(3))));
    assert_eq!(d.tracks()[0].mime, "audio/mp4");
    assert_eq!(d.track_data(3).unwrap(), b"m4a-3");
    assert!(matches!(d.track_data(1), Err(Error::WrongKind(1))));
}

#[test]
fn unknown_required_feature_is_refused() {
    let bytes = file(
        json!({"canvas": [10, 10], "fps": 1, "dur": 1, "scenes": []}),
        json!({"req": ["anim", "3d"]}),
    );
    match Decoder::open(Cursor::new(bytes)) {
        Err(Error::Unsupported(v)) => assert_eq!(v, ["3d"]),
        other => panic!("expected Unsupported, got {:?}", other.err()),
    }
}
