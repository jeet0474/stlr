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
