//! C interface to the STLR decoder and encoder (`builder.rs`). The header is `include/stlr.h`; keep the two in sync.
//!
//! Every entry point checks its pointers, never unwinds into C (panics become `STLR_ERR_PANIC`), and never frees
//! memory it did not allocate.

#![allow(clippy::missing_safety_doc)]

use std::cell::{OnceCell, RefCell};
use std::ffi::{c_char, c_int, c_void, CString};
use std::io::Cursor;
use std::panic::{catch_unwind, AssertUnwindSafe};

mod builder;
pub use builder::*;

use stlr_decode::stlr_format::{self, Error as FormatError, Source};
use stlr_decode::{Base, Decoder, Draw, Error, Renderer, Run};

pub const STLR_OK: c_int = 0;
pub const STLR_ERR_ARGUMENT: c_int = 1;
pub const STLR_ERR_IO: c_int = 2;
pub const STLR_ERR_FORMAT: c_int = 3;
pub const STLR_ERR_TIMELINE: c_int = 4;
pub const STLR_ERR_UNSUPPORTED: c_int = 5;
pub const STLR_ERR_NOT_FOUND: c_int = 6;
pub const STLR_ERR_PANIC: c_int = 7;

/// Host read callback: fill `buf` with `len` bytes at `offset`, return 0 on success.
pub type StlrReadFn = unsafe extern "C" fn(ctx: *mut c_void, offset: u64, buf: *mut u8, len: usize) -> c_int;

enum Src {
    Memory(Cursor<Vec<u8>>),
    Callback {
        read: StlrReadFn,
        ctx: *mut c_void,
        size: u64,
    },
}

impl Source for Src {
    fn size(&mut self) -> stlr_format::Result<u64> {
        match self {
            Src::Memory(c) => c.size(),
            Src::Callback { size, .. } => Ok(*size),
        }
    }

    fn read_at(&mut self, offset: u64, buf: &mut [u8]) -> stlr_format::Result<()> {
        match self {
            Src::Memory(c) => c.read_at(offset, buf),
            Src::Callback { read, ctx, .. } => {
                // SAFETY: the host promised `read` writes at most `len` bytes into `buf`.
                if unsafe { read(*ctx, offset, buf.as_mut_ptr(), buf.len()) } == 0 {
                    Ok(())
                } else {
                    Err(FormatError::Io(std::io::Error::other("read callback failed")))
                }
            }
        }
    }
}

/// Opaque handle (`stlr_decoder` in C).
pub struct StlrDecoder {
    dec: RefCell<Decoder<Src>>,
    renderer: RefCell<Renderer>,
    json: CString,
    tracks: Vec<[CString; 5]>,
    runs: OnceCell<Vec<Run>>,
    last_error: RefCell<CString>,
}

#[repr(C)]
pub struct StlrInfo {
    pub version: u32,
    pub tier: u32,
    pub canvas_w: u32,
    pub canvas_h: u32,
    pub fps: f64,
    pub duration: f64,
    pub scene_count: u32,
    pub track_count: u32,
    pub frame_count: u64,
}

#[repr(C)]
pub struct StlrTrack {
    pub id: u32,
    pub kind: *const c_char,
    pub mime: *const c_char,
    pub lang: *const c_char,
    pub title: *const c_char,
    pub role: *const c_char,
    pub start: f64,
    pub is_default: i32,
}

#[repr(C)]
#[derive(Clone, Copy, Default)]
pub struct StlrDraw {
    pub kind: u32,
    pub id: u32,
    pub layer: u32,
    pub pad: u32,
    pub src: [f64; 4],
    pub dst: [f64; 4],
    pub opacity: f64,
    pub stroke: f64,
    pub color: [u8; 4],
}

#[repr(C)]
pub struct StlrFrame {
    pub scene: i32,
    pub base: u32,
    pub base_at: f64,
    pub background: [u8; 4],
    pub draw_count: u32,
}

#[repr(C)]
pub struct StlrRun {
    pub first: u64,
    pub count: u64,
}

fn code(e: &Error) -> c_int {
    match e {
        Error::Format(FormatError::Io(_)) => STLR_ERR_IO,
        Error::Format(
            FormatError::BadTimeline(_) | FormatError::InvalidTimeline(_) | FormatError::TimelineTooLarge,
        ) => STLR_ERR_TIMELINE,
        Error::Format(FormatError::NoSuchEntry(_)) | Error::WrongKind(_) => STLR_ERR_NOT_FOUND,
        Error::Unsupported(_) | Error::TooLarge(_) => STLR_ERR_UNSUPPORTED,
        _ => STLR_ERR_FORMAT,
    }
}

fn cstr(s: &str) -> CString {
    CString::new(s.replace('\0', "")).unwrap_or_default()
}

fn guard(f: impl FnOnce() -> c_int) -> c_int {
    catch_unwind(AssertUnwindSafe(f)).unwrap_or(STLR_ERR_PANIC)
}

impl StlrDecoder {
    fn fail(&self, e: &Error) -> c_int {
        *self.last_error.borrow_mut() = cstr(&e.to_string());
        code(e)
    }
}

/// Memory limits for opening (stlr.h `stlr_limits`). Zero fields keep their defaults.
#[repr(C)]
#[derive(Clone, Copy, Default)]
pub struct StlrLimits {
    pub max_timeline_bytes: u64,
    pub max_entries: u32,
    pub reserved: u32,
    pub cache_bytes: u64,
}

fn open(src: Src, err: *mut c_int) -> *mut StlrDecoder {
    open_ex(src, StlrLimits::default(), err)
}

fn open_ex(src: Src, l: StlrLimits, err: *mut c_int) -> *mut StlrDecoder {
    let result = catch_unwind(AssertUnwindSafe(|| -> Result<StlrDecoder, c_int> {
        let mut limits = stlr_decode::stlr_format::Limits::default();
        if l.max_timeline_bytes > 0 {
            limits.max_timeline_bytes = usize::try_from(l.max_timeline_bytes).unwrap_or(usize::MAX);
        }
        if l.max_entries > 0 {
            limits.max_entries = l.max_entries;
        }
        let renderer = match l.cache_bytes {
            0 => Renderer::new(),
            n => Renderer::with_budget(usize::try_from(n).unwrap_or(usize::MAX)),
        };
        let dec = Decoder::open_with(src, limits).map_err(|e| code(&e))?;
        let json = CString::new(dec.reader().timeline_json().to_vec()).unwrap_or_default();
        let tracks = dec
            .tracks()
            .iter()
            .map(|t| {
                let opt = |s: &Option<String>| cstr(s.as_deref().unwrap_or(""));
                [cstr(&t.kind), cstr(&t.mime), opt(&t.lang), opt(&t.title), opt(&t.role)]
            })
            .collect();
        Ok(StlrDecoder {
            dec: RefCell::new(dec),
            renderer: RefCell::new(renderer),
            json,
            tracks,
            runs: OnceCell::new(),
            last_error: RefCell::new(CString::default()),
        })
    }));
    let (ptr, status) = match result {
        Ok(Ok(d)) => (Box::into_raw(Box::new(d)), STLR_OK),
        Ok(Err(c)) => (std::ptr::null_mut(), c),
        Err(_) => (std::ptr::null_mut(), STLR_ERR_PANIC),
    };
    if !err.is_null() {
        // SAFETY: caller passes a valid int pointer or NULL.
        unsafe { *err = status };
    }
    ptr
}

#[no_mangle]
pub extern "C" fn stlr_api_version() -> u32 {
    4
}

#[no_mangle]
pub extern "C" fn stlr_error_string(code: c_int) -> *const c_char {
    let s: &'static [u8] = match code {
        STLR_OK => b"ok\0",
        STLR_ERR_ARGUMENT => b"invalid argument\0",
        STLR_ERR_IO => b"read failed\0",
        STLR_ERR_FORMAT => b"not an STLR file or damaged\0",
        STLR_ERR_TIMELINE => b"timeline broken or invalid\0",
        STLR_ERR_UNSUPPORTED => b"file needs features this decoder does not have\0",
        STLR_ERR_NOT_FOUND => b"no such entry or track\0",
        STLR_ERR_PANIC => b"internal error\0",
        _ => b"unknown error\0",
    };
    s.as_ptr().cast()
}

#[no_mangle]
pub unsafe extern "C" fn stlr_open_memory(data: *const u8, len: usize, err: *mut c_int) -> *mut StlrDecoder {
    if data.is_null() {
        if !err.is_null() {
            *err = STLR_ERR_ARGUMENT;
        }
        return std::ptr::null_mut();
    }
    let bytes = std::slice::from_raw_parts(data, len).to_vec();
    open(Src::Memory(Cursor::new(bytes)), err)
}

#[no_mangle]
pub unsafe extern "C" fn stlr_open_callback(
    read: Option<StlrReadFn>,
    ctx: *mut c_void,
    size: u64,
    err: *mut c_int,
) -> *mut StlrDecoder {
    match read {
        Some(read) => open(Src::Callback { read, ctx, size }, err),
        None => {
            if !err.is_null() {
                *err = STLR_ERR_ARGUMENT;
            }
            std::ptr::null_mut()
        }
    }
}

unsafe fn limits(p: *const StlrLimits) -> StlrLimits {
    p.as_ref().copied().unwrap_or_default()
}

#[no_mangle]
pub unsafe extern "C" fn stlr_open_memory_ex(
    data: *const u8,
    len: usize,
    lim: *const StlrLimits,
    err: *mut c_int,
) -> *mut StlrDecoder {
    if data.is_null() {
        if !err.is_null() {
            *err = STLR_ERR_ARGUMENT;
        }
        return std::ptr::null_mut();
    }
    let bytes = std::slice::from_raw_parts(data, len).to_vec();
    open_ex(Src::Memory(Cursor::new(bytes)), limits(lim), err)
}

#[no_mangle]
pub unsafe extern "C" fn stlr_open_callback_ex(
    read: Option<StlrReadFn>,
    ctx: *mut c_void,
    size: u64,
    lim: *const StlrLimits,
    err: *mut c_int,
) -> *mut StlrDecoder {
    match read {
        Some(read) => open_ex(Src::Callback { read, ctx, size }, limits(lim), err),
        None => {
            if !err.is_null() {
                *err = STLR_ERR_ARGUMENT;
            }
            std::ptr::null_mut()
        }
    }
}

#[no_mangle]
pub unsafe extern "C" fn stlr_close(d: *mut StlrDecoder) {
    if !d.is_null() {
        drop(Box::from_raw(d));
    }
}

#[no_mangle]
pub unsafe extern "C" fn stlr_last_error(d: *const StlrDecoder) -> *const c_char {
    match d.as_ref() {
        Some(d) => d.last_error.borrow().as_ptr(),
        None => b"\0".as_ptr().cast(),
    }
}

#[no_mangle]
pub unsafe extern "C" fn stlr_get_info(d: *const StlrDecoder, out: *mut StlrInfo) -> c_int {
    let (Some(d), Some(out)) = (d.as_ref(), out.as_mut()) else {
        return STLR_ERR_ARGUMENT;
    };
    guard(|| {
        let dec = d.dec.borrow();
        let t = dec.timeline();
        *out = StlrInfo {
            version: dec.reader().version().into(),
            tier: dec.reader().tier().into(),
            canvas_w: t.visual.canvas[0],
            canvas_h: t.visual.canvas[1],
            fps: t.visual.fps,
            duration: t.visual.dur,
            scene_count: t.visual.scenes.len() as u32,
            track_count: t.tracks.len() as u32,
            frame_count: dec.frame_count(),
        };
        STLR_OK
    })
}

#[no_mangle]
pub unsafe extern "C" fn stlr_timeline_json(d: *const StlrDecoder, len: *mut usize) -> *const c_char {
    let Some(d) = d.as_ref() else { return std::ptr::null() };
    if let Some(len) = len.as_mut() {
        *len = d.json.as_bytes().len();
    }
    d.json.as_ptr()
}

#[no_mangle]
pub unsafe extern "C" fn stlr_entry_read(
    d: *mut StlrDecoder,
    id: u32,
    buf: *mut u8,
    cap: usize,
    len: *mut usize,
    kind: *mut c_char,
) -> c_int {
    let (Some(d), Some(len)) = (d.as_ref(), len.as_mut()) else {
        return STLR_ERR_ARGUMENT;
    };
    guard(|| {
        let mut dec = d.dec.borrow_mut();
        let entry = match dec.reader().entry(id) {
            Some(e) if e.kind.is_picture() || dec.tracks().iter().any(|t| t.id == id) => *e,
            _ => return d.fail(&Error::WrongKind(id)),
        };
        if !kind.is_null() {
            let k = std::slice::from_raw_parts_mut(kind.cast::<u8>(), 5);
            k[..4].copy_from_slice(&entry.kind.0);
            k[4] = 0;
        }
        let Ok(n) = usize::try_from(entry.len) else {
            return STLR_ERR_ARGUMENT;
        };
        *len = n;
        if buf.is_null() {
            return STLR_OK;
        }
        if cap < n {
            return STLR_ERR_ARGUMENT;
        }
        let data = if entry.kind.is_picture() {
            dec.picture(id).map(|p| p.1)
        } else {
            dec.track_data(id)
        };
        match data {
            Ok(bytes) => {
                std::ptr::copy_nonoverlapping(bytes.as_ptr(), buf, bytes.len());
                STLR_OK
            }
            Err(e) => d.fail(&e),
        }
    })
}

#[no_mangle]
pub unsafe extern "C" fn stlr_get_track(d: *const StlrDecoder, index: u32, out: *mut StlrTrack) -> c_int {
    let (Some(d), Some(out)) = (d.as_ref(), out.as_mut()) else {
        return STLR_ERR_ARGUMENT;
    };
    guard(|| {
        let dec = d.dec.borrow();
        let (Some(t), Some(s)) = (dec.tracks().get(index as usize), d.tracks.get(index as usize)) else {
            return STLR_ERR_NOT_FOUND;
        };
        *out = StlrTrack {
            id: t.id,
            kind: s[0].as_ptr(),
            mime: s[1].as_ptr(),
            lang: s[2].as_ptr(),
            title: s[3].as_ptr(),
            role: s[4].as_ptr(),
            start: t.start,
            is_default: t.default.into(),
        };
        STLR_OK
    })
}

#[no_mangle]
pub unsafe extern "C" fn stlr_frame_at(
    d: *const StlrDecoder,
    t: f64,
    frame: *mut StlrFrame,
    draws: *mut StlrDraw,
    cap: usize,
) -> c_int {
    let (Some(d), Some(frame)) = (d.as_ref(), frame.as_mut()) else {
        return STLR_ERR_ARGUMENT;
    };
    if draws.is_null() && cap > 0 || !t.is_finite() {
        return STLR_ERR_ARGUMENT;
    }
    guard(|| {
        let f = d.dec.borrow().frame_at(t);
        let (base, base_at, bg) = match f.base {
            Base::Background(c) => (0, 0.0, c),
            Base::PreviousFrame { at } => (1, at, [0, 0, 0]),
        };
        let bg = match f.base {
            Base::Background(_) => bg,
            _ => stlr_format::parse_color(&d.dec.borrow().timeline().visual.bg).unwrap_or([0, 0, 0]),
        };
        *frame = StlrFrame {
            scene: f.scene.map_or(-1, |i| i as i32),
            base,
            base_at,
            background: [bg[0], bg[1], bg[2], 255],
            draw_count: f.draws.len() as u32,
        };
        for (i, dr) in f.draws.iter().take(cap).enumerate() {
            *draws.add(i) = match *dr {
                Draw::Picture {
                    id,
                    layer,
                    src,
                    dst,
                    opacity,
                } => StlrDraw {
                    kind: 0,
                    id,
                    layer: layer as u32,
                    src,
                    dst,
                    opacity,
                    ..Default::default()
                },
                Draw::Rect {
                    layer,
                    dst,
                    color,
                    stroke,
                } => StlrDraw {
                    kind: 1,
                    layer: layer as u32,
                    dst,
                    stroke,
                    color: [color[0], color[1], color[2], 255],
                    opacity: 1.0,
                    ..Default::default()
                },
            };
        }
        STLR_OK
    })
}

#[no_mangle]
pub unsafe extern "C" fn stlr_next_change(d: *const StlrDecoder, t: f64, next: *mut f64) -> c_int {
    let (Some(d), Some(next)) = (d.as_ref(), next.as_mut()) else {
        return 0;
    };
    guard(|| match d.dec.borrow().next_change(t) {
        Some(n) => {
            *next = n;
            1
        }
        None => 0,
    })
}

#[no_mangle]
pub unsafe extern "C" fn stlr_runs(d: *const StlrDecoder, runs: *mut StlrRun, cap: usize, count: *mut usize) -> c_int {
    let (Some(d), Some(count)) = (d.as_ref(), count.as_mut()) else {
        return STLR_ERR_ARGUMENT;
    };
    if runs.is_null() && cap > 0 {
        return STLR_ERR_ARGUMENT;
    }
    guard(|| {
        let all = d.runs.get_or_init(|| d.dec.borrow().runs());
        *count = all.len();
        for (i, r) in all.iter().take(cap).enumerate() {
            *runs.add(i) = StlrRun {
                first: r.first,
                count: r.count,
            };
        }
        STLR_OK
    })
}

/// Threads `stlr_render` uses to resize pictures (0 = half the cores, the default). API version 4.
#[no_mangle]
pub unsafe extern "C" fn stlr_render_threads(d: *mut StlrDecoder, threads: u32) -> c_int {
    let Some(d) = d.as_ref() else { return STLR_ERR_ARGUMENT };
    guard(|| {
        d.renderer.borrow_mut().set_threads(threads as usize);
        STLR_OK
    })
}

#[no_mangle]
pub unsafe extern "C" fn stlr_render(d: *mut StlrDecoder, t: f64, rgba: *mut u8, stride: usize) -> c_int {
    let Some(d) = d.as_ref() else { return STLR_ERR_ARGUMENT };
    if rgba.is_null() || !t.is_finite() {
        return STLR_ERR_ARGUMENT;
    }
    guard(|| {
        let mut dec = d.dec.borrow_mut();
        let [w, h] = dec.timeline().visual.canvas;
        if stride < w as usize * 4 {
            return STLR_ERR_ARGUMENT;
        }
        match d.renderer.borrow_mut().render(&mut dec, t) {
            Ok(img) => {
                for (y, row) in img.pixels.chunks_exact(w as usize * 3).take(h as usize).enumerate() {
                    let out = std::slice::from_raw_parts_mut(rgba.add(y * stride), w as usize * 4);
                    for (o, i) in out.chunks_exact_mut(4).zip(row.chunks_exact(3)) {
                        o.copy_from_slice(&[i[0], i[1], i[2], 255]);
                    }
                }
                STLR_OK
            }
            Err(e) => d.fail(&e),
        }
    })
}
