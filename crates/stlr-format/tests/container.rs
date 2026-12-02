use std::io::Cursor;

use serde_json::json;
use stlr_format::{Error, Kind, Layer, Reader, Timeline, Writer, FLAG_FASTSTART, VERSION};

fn timeline(extra: serde_json::Value) -> Timeline {
    let mut v = json!({
        "v": 2,
        "req": ["anim"],
        "visual": {"canvas": [1920, 1080], "fps": 30, "dur": 10, "scenes": [
            {"t0": 0, "t1": 4, "layers": [
                {"a": 1, "x": 0, "y": 0, "w": 1920, "h": 1080},
                {"r": [10, 10, 100, 50], "c": "#e8453c", "s": 4, "t": [0, 1]}]},
            {"t0": 4, "t1": 10, "layers": [
                {"a": 2, "x": 0, "y": 0, "w": 1920, "h": 1080, "fi": 0.5, "crop": [0, 0, 1, 1], "crop1": [0.25, 0.25, 0.5, 0.5], "ease": "inout"},
                {"a": 1, "x": 100, "y": 100, "w": 640, "h": 360}]}]},
        "tracks": [{"id": 3, "type": "audio", "mime": "audio/mp4", "lang": "en", "default": true}],
        "chapters": [{"t": 0, "title": "Start"}]
    });
    if let (Some(o), Some(e)) = (v.as_object_mut(), extra.as_object()) {
        for (k, val) in e {
            o.insert(k.clone(), val.clone());
        }
    }
    serde_json::from_value(v).unwrap()
}

fn writer(t: &Timeline) -> Writer {
    let mut w = Writer::new(1);
    w.timeline(t).unwrap();
    w.add(1, Kind::PNG, b"picture one".to_vec()).unwrap();
    w.add(2, Kind::JPG, b"picture two, a bit longer".to_vec()).unwrap();
    w.add(3, Kind::TRAK, b"an m4a file".to_vec()).unwrap();
    w
}

fn sample() -> Vec<u8> {
    writer(&timeline(json!({}))).to_bytes().unwrap()
}

fn open(bytes: &[u8]) -> stlr_format::Result<Reader<Cursor<&[u8]>>> {
    Reader::open(Cursor::new(bytes))
}

#[test]
fn round_trip() {
    let t = timeline(json!({}));
    let bytes = writer(&t).to_bytes().unwrap();
    let mut r = open(&bytes).unwrap();
    assert_eq!((r.version(), r.tier(), r.faststart()), (VERSION, 1, true));
    assert_eq!(r.timeline(), &t);
    assert_eq!(r.read(2).unwrap(), b"picture two, a bit longer");
    assert_eq!(r.read(3).unwrap(), b"an m4a file");
    assert!(matches!(r.read(9), Err(Error::NoSuchEntry(9))));
    assert_eq!(r.timeline().missing_features(&["anim"]), Vec::<&str>::new());
    assert_eq!(r.timeline().missing_features(&[]), vec!["anim"]);
}

#[test]
fn fast_start_layout() {
    let bytes = sample();
    let r = open(&bytes).unwrap();
    assert_eq!(&bytes[8..12], b"INDX", "index right after the header");
    let ids: Vec<u32> = r.entries().iter().map(|e| e.id).collect();
    assert_eq!(ids, [0, 1, 2, 3], "timeline first, then entries in the order added");
    let offs: Vec<u64> = r.entries().iter().map(|e| e.offset).collect();
    assert!(offs.windows(2).all(|w| w[0] < w[1]));
    assert_eq!(&bytes[bytes.len() - 4..], b"STLR");
    assert_eq!(
        u64::from_le_bytes(bytes[bytes.len() - 12..bytes.len() - 4].try_into().unwrap()),
        8
    );
}

#[test]
fn every_truncation_is_rejected() {
    // Any cut into the data must fail. Cutting only the 12-byte footer is fine: a fast-start file finds its index
    // after the header, which is what lets players open a file that is still downloading.
    let bytes = sample();
    let data_end = bytes.len() - 12;
    for n in 0..data_end {
        assert!(open(&bytes[..n]).is_err(), "prefix of {n} bytes was accepted");
    }
    assert!(
        open(&bytes[..data_end]).is_ok(),
        "complete data without the footer opens (streaming)"
    );
}

#[test]
fn corrupted_bytes_never_panic() {
    let bytes = sample();
    for i in 0..bytes.len() {
        for flip in [0x01u8, 0x80, 0xff] {
            let mut b = bytes.clone();
            b[i] ^= flip;
            if let Ok(mut r) = open(&b) {
                for id in r.entries().iter().map(|e| e.id).collect::<Vec<_>>() {
                    let _ = r.read(id);
                }
            }
        }
    }
}

#[test]
fn header_errors() {
    let mut b = sample();
    b[0] = b'X';
    assert!(matches!(open(&b), Err(Error::BadMagic)));
    let mut b = sample();
    b[4] = 9;
    assert!(matches!(open(&b), Err(Error::UnsupportedVersion(9))));
    assert!(matches!(open(b"STLR"), Err(Error::TooSmall)));
}

#[test]
fn footer_used_without_fast_start() {
    let mut b = sample();
    b[6] &= !FLAG_FASTSTART;
    assert!(open(&b).is_ok(), "footer locates the index");
    let n = b.len();
    b[n - 1] = b'X';
    assert!(matches!(open(&b), Err(Error::BadFooter)));
}

#[test]
fn index_errors() {
    // entry count far larger than the index chunk
    let mut b = sample();
    b[20..24].copy_from_slice(&u32::MAX.to_le_bytes());
    assert!(matches!(open(&b), Err(Error::BadIndex(_))));
    // first asset (entry 1) length pointing past the end of the file
    let mut b = sample();
    let len_at = 24 + 24 + 12;
    b[len_at..len_at + 8].copy_from_slice(&(1u64 << 40).to_le_bytes());
    assert!(matches!(open(&b), Err(Error::EntryOutOfBounds(1))));
    // duplicate id
    let mut b = sample();
    b[48..52].copy_from_slice(&2u32.to_le_bytes());
    assert!(matches!(open(&b), Err(Error::DuplicateId(2))));
}

#[test]
fn zlib_bomb_is_refused() {
    let mut w = Writer::new(1);
    w.timeline_compressed(miniz_oxide::deflate::compress_to_vec_zlib(&vec![b' '; 17 << 20], 6));
    let b = w.to_bytes().unwrap();
    assert!(matches!(open(&b), Err(Error::TimelineTooLarge)));
}

#[test]
fn writer_rules() {
    let mut w = Writer::new(0);
    assert!(matches!(w.add(0, Kind::PNG, vec![]), Err(Error::BadWrite(_))));
    w.add(5, Kind::PNG, vec![]).unwrap();
    assert!(matches!(w.add(5, Kind::JPG, vec![]), Err(Error::DuplicateId(5))));
    assert!(matches!(w.to_bytes(), Err(Error::BadWrite(_))), "timeline missing");
}

/// Refused either by a spec rule or by the schema (JSON has no NaN, so a NaN is written as null).
fn invalid(t: Timeline) -> bool {
    matches!(
        open(&writer(&t).to_bytes().unwrap()),
        Err(Error::InvalidTimeline(_) | Error::BadTimeline(_))
    )
}

#[test]
fn timeline_rules() {
    let mut t = timeline(json!({}));
    if let Layer::Picture(p) = &mut t.visual.scenes[0].layers[0] {
        p.a = 3; // the audio track, not a picture
    }
    assert!(invalid(t));

    let mut t = timeline(json!({}));
    t.visual.scenes[1].t0 = 3.0; // overlaps scene 0
    assert!(invalid(t));

    let mut t = timeline(json!({}));
    t.visual.bg = "black".into();
    assert!(invalid(t));

    let mut t = timeline(json!({}));
    if let Layer::Picture(p) = &mut t.visual.scenes[1].layers[0] {
        p.crop1 = Some([0.8, 0.0, 0.5, 0.5]); // runs off the picture
    }
    assert!(invalid(t));

    let mut t = timeline(json!({}));
    t.visual.fps = f64::NAN;
    assert!(invalid(t));

    let mut t = timeline(json!({}));
    t.tracks[0].id = 2; // a picture, not a trak entry
    assert!(invalid(t));
}

#[test]
fn unknown_things_are_ignored() {
    let t = timeline(json!({"future_field": {"x": 1}}));
    let mut t2 = t.clone();
    t2.visual.scenes[0]
        .layers
        .push(serde_json::from_value(json!({"shape": "circle", "radius": 5})).unwrap());
    let bytes = writer(&t2).to_bytes().unwrap();
    let r = open(&bytes).unwrap();
    assert!(matches!(
        r.timeline().visual.scenes[0].layers.last(),
        Some(Layer::Unknown(_))
    ));
}

#[test]
fn malformed_picture_layer_is_an_error_not_unknown() {
    let bad: Result<Layer, _> = serde_json::from_value(json!({"a": "one", "x": 0}));
    assert!(bad.is_err());
}
