//! STLR decoder for WebAssembly hosts (browsers, Node), without wasm-bindgen: plain exported functions over linear
//! memory, wrapped by `bindings/js/stlr.js`. Draw lists and the timeline cross the boundary as JSON (one small
//! object per frame); stored files are copied out as bytes for the host's own image and audio decoders.
//!
//! Calls that produce data return its length and leave it in an output buffer read through `stlr_out_ptr`.
//! Errors return `-(len + 1)` and leave their message (`len` bytes) there.

use std::io::Cursor;
use std::sync::{Mutex, MutexGuard};

use serde_json::{json, Value};
use stlr_decode::{Base, Decoder, Draw};

type Dec = Decoder<Cursor<Vec<u8>>>;

static DECODERS: Mutex<Vec<Option<Dec>>> = Mutex::new(Vec::new());
static OUT: Mutex<Vec<u8>> = Mutex::new(Vec::new());

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

fn out(bytes: Vec<u8>) -> i32 {
    let n = bytes.len() as i32;
    *lock(&OUT) = bytes;
    n
}

fn fail(msg: String) -> i32 {
    -out(msg.into_bytes()) - 1
}

fn with<T>(h: u32, f: impl FnOnce(&mut Dec) -> T) -> Option<T> {
    lock(&DECODERS).get_mut(h as usize).and_then(Option::as_mut).map(f)
}

/// Reserve `len` bytes for the host to fill (the file to open). Free with `stlr_free`.
#[no_mangle]
pub extern "C" fn stlr_alloc(len: usize) -> *mut u8 {
    let mut v = Vec::<u8>::with_capacity(len);
    let p = v.as_mut_ptr();
    std::mem::forget(v);
    p
}

/// Free a buffer from `stlr_alloc` that was not passed to `stlr_open`.
///
/// # Safety
/// `ptr` and `len` must come from one `stlr_alloc` call.
#[no_mangle]
pub unsafe extern "C" fn stlr_free(ptr: *mut u8, len: usize) {
    drop(Vec::from_raw_parts(ptr, 0, len));
}

/// Where the last output (JSON, bytes or error message) starts.
#[no_mangle]
pub extern "C" fn stlr_out_ptr() -> *const u8 {
    lock(&OUT).as_ptr()
}

/// Open a whole file held in a `stlr_alloc` buffer of `len` bytes (ownership moves to the decoder).
/// Returns a handle (>= 1), or an error as described above.
///
/// # Safety
/// `ptr` must come from `stlr_alloc(len)` and be filled with `len` bytes.
#[no_mangle]
pub unsafe extern "C" fn stlr_open(ptr: *mut u8, len: usize) -> i32 {
    let data = Vec::from_raw_parts(ptr, len, len);
    match Decoder::open(Cursor::new(data)) {
        Ok(d) => {
            let mut ds = lock(&DECODERS);
            if ds.is_empty() {
                ds.push(None); // handle 0 is never valid
            }
            ds.push(Some(d));
            ds.len() as i32 - 1
        }
        Err(e) => fail(e.to_string()),
    }
}

/// Release a decoder.
#[no_mangle]
pub extern "C" fn stlr_close(h: u32) {
    if let Some(slot) = lock(&DECODERS).get_mut(h as usize) {
        *slot = None;
    }
}

/// The timeline (version 2 form, also for prototype files) plus `entries` (id, kind, len) and, for prototype files,
/// `captions` stored inside the timeline. JSON.
#[no_mangle]
pub extern "C" fn stlr_info(h: u32) -> i32 {
    let info = with(h, |d| {
        let r = d.reader();
        let entries: Vec<Value> = r
            .entries()
            .iter()
            .map(|e| json!({"id": e.id, "kind": e.kind.as_str().trim(), "len": e.len}))
            .collect();
        let captions: Vec<Value> = d
            .timeline()
            .legacy
            .iter()
            .flat_map(|l| &l.captions)
            .map(|c| json!({"lang": c.lang, "cues": c.cues}))
            .collect();
        json!({"version": r.version(), "tier": r.tier(), "timeline": d.timeline(), "entries": entries, "captions": captions})
    });
    match info {
        Some(v) => out(v.to_string().into_bytes()),
        None => fail("bad handle".into()),
    }
}

/// Copy a stored entry (picture or track) out, unchanged.
#[no_mangle]
pub extern "C" fn stlr_entry(h: u32, id: u32) -> i32 {
    let r = with(h, |d| {
        if d.tracks().iter().any(|t| t.id == id) {
            d.track_data(id).map_err(|e| e.to_string())
        } else {
            d.picture(id).map(|(_, b)| b).map_err(|e| e.to_string())
        }
    });
    match r {
        Some(Ok(b)) => out(b),
        Some(Err(e)) => fail(e),
        None => fail("bad handle".into()),
    }
}

/// The draw list at time `t` as JSON: `{scene, base: {bg: [r,g,b]} | {prev: t}, draws: [...]}`.
#[no_mangle]
pub extern "C" fn stlr_frame(h: u32, t: f64) -> i32 {
    let v = with(h, |d| {
        let f = d.frame_at(t);
        let base = match f.base {
            Base::Background(c) => json!({"bg": c}),
            Base::PreviousFrame { at } => json!({"prev": at}),
        };
        let draws: Vec<Value> = f
            .draws
            .iter()
            .map(|x| match *x {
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
        json!({"scene": f.scene, "base": base, "draws": draws})
    });
    match v {
        Some(v) => out(v.to_string().into_bytes()),
        None => fail("bad handle".into()),
    }
}

/// The next time after `t` at which the frame may change; -1 when it never does (or a bad handle).
#[no_mangle]
pub extern "C" fn stlr_next_change(h: u32, t: f64) -> f64 {
    with(h, |d| d.next_change(t)).flatten().unwrap_or(-1.0)
}
