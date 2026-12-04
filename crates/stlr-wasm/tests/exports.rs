//! The exported functions, called natively the way the JS wrapper calls them.

use serde_json::{json, Value};
use stlr_decode::stlr_format::{Kind, Timeline, Writer};
use stlr_wasm::*;

fn output(n: i32) -> Vec<u8> {
    let len = if n < 0 { -n - 1 } else { n } as usize;
    unsafe { std::slice::from_raw_parts(stlr_out_ptr(), len).to_vec() }
}

fn open(bytes: &[u8]) -> i32 {
    let p = stlr_alloc(bytes.len());
    unsafe {
        std::ptr::copy_nonoverlapping(bytes.as_ptr(), p, bytes.len());
        stlr_open(p, bytes.len())
    }
}

#[test]
fn open_info_frame_entry_errors() {
    let t: Timeline = serde_json::from_value(json!({"v": 2,
        "visual": {"canvas": [64, 64], "fps": 10, "dur": 4, "scenes": [
            {"t0": 0, "t1": 4, "layers": [{"a": 1, "x": 0, "y": 0, "w": 64, "h": 64, "fi": 1}]}]},
        "tracks": [{"id": 2, "type": "subtitles", "mime": "text/vtt"}]}))
    .unwrap();
    let mut w = Writer::new(1);
    w.timeline(&t).unwrap();
    w.add(1, Kind::PNG, b"PNG".to_vec()).unwrap();
    w.add(2, Kind::TRAK, b"WEBVTT\n".to_vec()).unwrap();
    let h = open(&w.to_bytes().unwrap());
    assert!(h >= 1);

    let info: Value = serde_json::from_slice(&output(stlr_info(h as u32))).unwrap();
    assert_eq!(
        (info["version"].as_u64(), info["entries"].as_array().map(Vec::len)),
        (Some(2), Some(3))
    );
    assert_eq!(info["timeline"]["tracks"][0]["mime"], "text/vtt");
    let f: Value = serde_json::from_slice(&output(stlr_frame(h as u32, 0.5))).unwrap();
    assert_eq!(
        (f["scene"].as_u64(), f["draws"][0]["opacity"].as_f64()),
        (Some(0), Some(0.5))
    );
    assert_eq!(output(stlr_entry(h as u32, 2)), b"WEBVTT\n", "track bytes unchanged");
    assert_eq!(output(stlr_entry(h as u32, 1)), b"PNG");
    assert_eq!(stlr_next_change(h as u32, 0.5), 0.6);

    let n = stlr_entry(h as u32, 9);
    assert!(
        n < 0 && String::from_utf8(output(n)).unwrap().contains("9"),
        "errors carry their message"
    );
    stlr_close(h as u32);
    assert!(stlr_frame(h as u32, 0.0) < 0, "closed handle refused");
    let n = open(b"not an stlr file at all, but long enough to be checked");
    assert!(n < 0 && String::from_utf8(output(n)).unwrap().contains("STLR"));
}

/// Streaming open: add only the ranges the module asks for, the way the JS wrapper does with Range requests.
fn open_streaming(file: &[u8], chunk: usize) -> (i32, usize, usize) {
    let src = stlr_source_new(file.len() as f64);
    assert!(src >= 1);
    let (mut fetched, mut rounds) = (0usize, 0usize);
    let (mut at, mut len) = (0usize, chunk.min(file.len()));
    loop {
        rounds += 1;
        let p = stlr_alloc(len);
        unsafe {
            std::ptr::copy_nonoverlapping(file[at..at + len].as_ptr(), p, len);
            assert_eq!(stlr_source_add(src as u32, at as f64, p, len), 0);
        }
        fetched += len;
        let h = stlr_source_open(src as u32);
        if h >= 0 || rounds > 10 {
            stlr_source_free(src as u32);
            return (h, fetched, rounds);
        }
        let msg = String::from_utf8(output(h)).unwrap();
        let mut it = msg.strip_prefix("need ").unwrap_or_else(|| panic!("{msg}")).split(' ');
        at = it.next().unwrap().parse().unwrap();
        let need: usize = it.next().unwrap().parse().unwrap();
        len = need.max(chunk).min(file.len() - at);
    }
}

#[test]
fn streaming_open_reads_only_what_it_needs() {
    let dir = concat!(env!("CARGO_MANIFEST_DIR"), "/../../conformance/files/valid/");
    for (name, max_rounds) in [("pictures.stlr", 1), ("footer_layout.stlr", 4)] {
        let file = std::fs::read(format!("{dir}{name}")).unwrap();
        let (h, fetched, rounds) = open_streaming(&file, 64);
        assert!(h >= 1, "{name}: {}", String::from_utf8_lossy(&output(h)));
        assert!(rounds <= max_rounds + 3, "{name}: {rounds} rounds");
        let info: Value = serde_json::from_slice(&output(stlr_info(h as u32))).unwrap();
        let pics: u64 = info["entries"]
            .as_array()
            .unwrap()
            .iter()
            .filter(|e| e["id"] != 0)
            .map(|e| e["len"].as_u64().unwrap())
            .sum();
        assert!(
            fetched < file.len() - pics as usize / 2,
            "{name}: fetched {fetched} of {} bytes",
            file.len()
        );
        let f: Value = serde_json::from_slice(&output(stlr_frame(h as u32, 0.5))).unwrap();
        assert!(
            !f["draws"].as_array().unwrap().is_empty(),
            "{name}: draw list without the pictures' bytes"
        );
        // a picture's bytes were never added: reading it reports the missing range instead of failing silently
        let n = stlr_entry(h as u32, info["entries"][1]["id"].as_u64().unwrap() as u32);
        assert!(n < 0);
        stlr_close(h as u32);
    }
}

#[test]
fn closed_handles_are_reused() {
    let t: Timeline = serde_json::from_value(json!({"v": 2,
        "visual": {"canvas": [8, 8], "fps": 10, "dur": 1, "scenes": []}}))
    .unwrap();
    let mut w = Writer::new(1);
    w.timeline(&t).unwrap();
    let file = w.to_bytes().unwrap();
    // 500 opens and closes; other tests run alongside and hold a few handles, never hundreds
    let most = (0..500)
        .map(|_| {
            let h = open(&file);
            assert!(h > 0);
            stlr_close(h as u32);
            h
        })
        .max()
        .unwrap();
    assert!(most < 50, "handle table grew to {most}");
}
