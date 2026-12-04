//! STLR decoder for WebAssembly hosts (browsers, Node), without wasm-bindgen: plain exported functions over linear
//! memory, wrapped by `bindings/js/stlr-decoder.js`. Draw lists and the timeline cross the boundary as JSON (one
//! small object per frame).
//!
//! Calls that produce data return its length and leave it in an output buffer read through `stlr_out_ptr`.
//! Errors return `-(len + 1)` and leave their message (`len` bytes) there.
//!
//! Two ways to open:
//! * `stlr_open`: the whole file in memory.
//! * Streaming: `stlr_source_new(size)`, then `stlr_source_add` the byte ranges the host has and `stlr_source_open`.
//!   When opening needs bytes that were not added, it fails with the message `need OFFSET LENGTH`; the host fetches
//!   that range (a `Range` request, `Blob.slice`), adds it and calls `stlr_source_open` again. Opening reads only the
//!   header, index and timeline (and the footer for files not in the fast-start layout). Pictures and tracks are then
//!   read by the host from the offsets in `stlr_info`, so the file never has to be in memory.

use std::sync::{Arc, Mutex, MutexGuard};

use serde_json::{json, Value};
use stlr_decode::stlr_format::{Error as FormatError, Result as FormatResult, Source};
use stlr_decode::Decoder;

/// The byte ranges of a file that the host has supplied.
#[derive(Default)]
struct Ranges {
    size: u64,
    parts: Vec<(u64, Vec<u8>)>,
    /// The first read that was not covered, as (offset, length).
    miss: Option<(u64, u64)>,
}

#[derive(Clone, Default)]
struct Sparse(Arc<Mutex<Ranges>>);

impl Source for Sparse {
    fn size(&mut self) -> FormatResult<u64> {
        Ok(lock(&self.0).size)
    }

    fn read_at(&mut self, offset: u64, buf: &mut [u8]) -> FormatResult<()> {
        let mut r = lock(&self.0);
        let end = offset.checked_add(buf.len() as u64);
        let hit = r
            .parts
            .iter()
            .find(|(at, data)| *at <= offset && end.is_some_and(|e| e <= at + data.len() as u64));
        if let Some((at, data)) = hit {
            let i = (offset - at) as usize;
            buf.copy_from_slice(&data[i..i + buf.len()]);
            return Ok(());
        }
        if r.miss.is_none() {
            r.miss = Some((offset, buf.len() as u64));
        }
        Err(FormatError::Io(std::io::Error::new(
            std::io::ErrorKind::UnexpectedEof,
            "byte range not loaded",
        )))
    }
}

type Dec = Decoder<Sparse>;

static DECODERS: Mutex<Vec<Option<Dec>>> = Mutex::new(Vec::new());
static SOURCES: Mutex<Vec<Option<Sparse>>> = Mutex::new(Vec::new());
// The last output of each thread. In a browser there is one thread per instance; natively (tests, other hosts)
// each thread reads its own result, so calls from several threads cannot overwrite each other.
thread_local! {
    #[allow(clippy::missing_const_for_thread_local)] // false positive: the initializer is already const
    static OUT: std::cell::RefCell<Vec<u8>> = const { std::cell::RefCell::new(Vec::new()) };
}

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

fn out(bytes: Vec<u8>) -> i32 {
    let n = bytes.len() as i32;
    OUT.with(|o| *o.borrow_mut() = bytes);
    n
}

fn fail(msg: String) -> i32 {
    -out(msg.into_bytes()) - 1
}

/// Store `x` in a handle table (handle 0 is never valid).
/// Store `x` in the first free slot (handle 0 is never used), so opening and closing files does not grow the table.
// ponytail: no generation counter; the JS wrapper drops its handle on close, so a reused slot is not reached by a
// stale one. Add generations if hosts call the raw exports directly.
fn insert<T>(table: &Mutex<Vec<Option<T>>>, x: T) -> i32 {
    let mut t = lock(table);
    if t.is_empty() {
        t.push(None);
    }
    match t.iter().skip(1).position(Option::is_none) {
        Some(i) => {
            t[i + 1] = Some(x);
            i as i32 + 1
        }
        None => {
            t.push(Some(x));
            t.len() as i32 - 1
        }
    }
}

fn with<T>(h: u32, f: impl FnOnce(&mut Dec) -> T) -> Option<T> {
    lock(&DECODERS).get_mut(h as usize).and_then(Option::as_mut).map(f)
}

/// Reserve `len` bytes for the host to fill. Free with `stlr_free` unless ownership is passed on.
#[no_mangle]
pub extern "C" fn stlr_alloc(len: usize) -> *mut u8 {
    let mut v = Vec::<u8>::with_capacity(len);
    let p = v.as_mut_ptr();
    std::mem::forget(v);
    p
}

/// Free a buffer from `stlr_alloc` that was not passed to `stlr_open` or `stlr_source_add`.
///
/// # Safety
/// `ptr` and `len` must come from one `stlr_alloc` call.
#[no_mangle]
pub unsafe extern "C" fn stlr_free(ptr: *mut u8, len: usize) {
    drop(Vec::from_raw_parts(ptr, 0, len));
}

/// Where this thread's last output (JSON, bytes or error message) starts; valid until its next call.
#[no_mangle]
pub extern "C" fn stlr_out_ptr() -> *const u8 {
    OUT.with(|o| o.borrow().as_ptr())
}

fn open_source(src: Sparse) -> i32 {
    lock(&src.0).miss = None;
    match Decoder::open(src.clone()) {
        Ok(d) => insert(&DECODERS, d),
        Err(e) => match lock(&src.0).miss {
            Some((at, len)) => fail(format!("need {at} {len}")),
            None => fail(e.to_string()),
        },
    }
}

/// Open a whole file held in a `stlr_alloc` buffer of `len` bytes (ownership moves to the decoder).
/// Returns a handle (>= 1), or an error as described above.
///
/// # Safety
/// `ptr` must come from `stlr_alloc(len)` and be filled with `len` bytes.
#[no_mangle]
pub unsafe extern "C" fn stlr_open(ptr: *mut u8, len: usize) -> i32 {
    let data = Vec::from_raw_parts(ptr, len, len);
    open_source(Sparse(Arc::new(Mutex::new(Ranges {
        size: len as u64,
        parts: vec![(0, data)],
        miss: None,
    }))))
}

/// Start a streaming open of a file of `size` bytes. Returns a source handle.
#[no_mangle]
pub extern "C" fn stlr_source_new(size: f64) -> i32 {
    if !(size.is_finite() && size >= 0.0) {
        return fail("bad size".into());
    }
    insert(
        &SOURCES,
        Sparse(Arc::new(Mutex::new(Ranges {
            size: size as u64,
            ..Default::default()
        }))),
    )
}

/// Add the bytes at `offset` (a `stlr_alloc` buffer of `len` bytes; ownership moves to the source).
///
/// # Safety
/// `ptr` must come from `stlr_alloc(len)` and be filled with `len` bytes.
#[no_mangle]
pub unsafe extern "C" fn stlr_source_add(src: u32, offset: f64, ptr: *mut u8, len: usize) -> i32 {
    let data = Vec::from_raw_parts(ptr, len, len);
    match lock(&SOURCES).get(src as usize).and_then(Option::as_ref) {
        Some(s) if offset.is_finite() && offset >= 0.0 => {
            lock(&s.0).parts.push((offset as u64, data));
            0
        }
        _ => fail("bad source handle or offset".into()),
    }
}

/// Try to open from the ranges added so far: a decoder handle, or `need OFFSET LENGTH`, or another error.
#[no_mangle]
pub extern "C" fn stlr_source_open(src: u32) -> i32 {
    let s = lock(&SOURCES).get(src as usize).and_then(Option::clone);
    match s {
        Some(s) => open_source(s),
        None => fail("bad source handle".into()),
    }
}

/// Release a source (the decoder keeps the ranges it needs).
#[no_mangle]
pub extern "C" fn stlr_source_free(src: u32) {
    if let Some(slot) = lock(&SOURCES).get_mut(src as usize) {
        *slot = None;
    }
}

/// Release a decoder.
#[no_mangle]
pub extern "C" fn stlr_close(h: u32) {
    if let Some(slot) = lock(&DECODERS).get_mut(h as usize) {
        *slot = None;
    }
}

/// The timeline (version 2 form, also for prototype files), `entries` (id, kind, offset, len) and, for prototype
/// files, `captions` stored inside the timeline. JSON.
#[no_mangle]
pub extern "C" fn stlr_info(h: u32) -> i32 {
    let info = with(h, |d| {
        let r = d.reader();
        let entries: Vec<Value> = r
            .entries()
            .iter()
            .map(|e| json!({"id": e.id, "kind": e.kind.as_str().trim(), "offset": e.offset, "len": e.len}))
            .collect();
        let captions: Vec<Value> = d
            .timeline()
            .legacy
            .iter()
            .flat_map(|l| &l.captions)
            .map(|c| json!({"lang": c.lang, "cues": c.cues}))
            .collect();
        json!({"version": r.version(), "tier": r.tier(), "size": r.size(), "timeline": d.timeline(),
               "entries": entries, "captions": captions})
    });
    match info {
        Some(v) => out(v.to_string().into_bytes()),
        None => fail("bad handle".into()),
    }
}

/// Copy a stored entry (picture or track) out, unchanged. For a streamed file, only entries whose bytes were added.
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
    let v = with(h, |d| d.frame_at(t).to_json());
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
