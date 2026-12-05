//! The encoder through C: `stlr_builder_*` (see `include/stlr.h`). Same rules as the decoder calls: pointers are
//! checked, panics become `STLR_ERR_PANIC`, and the library never frees memory it did not allocate.

use std::ffi::{c_char, c_int, CStr, CString};

use stlr_encode::stlr_format::{Layer, Track};
use stlr_encode::{project, Builder, Input, LayerOpts, Picture};

use crate::{cstr, guard, STLR_ERR_ARGUMENT, STLR_ERR_FORMAT, STLR_ERR_IO, STLR_OK};

pub const STLR_EASE_INOUT: u32 = 1;
pub const STLR_LOSSLESS: u32 = 2;

/// One picture layer (`stlr_layer` in C). Zero fields mean "not used", so `{0}` plus a position is a still layer.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default)]
pub struct StlrLayer {
    pub x: f64,
    pub y: f64,
    pub w: f64,
    pub h: f64,
    pub fi: f64,
    pub t0: f64,
    pub t1: f64,
    pub crop: [f64; 4],
    pub crop1: [f64; 4],
    pub to: [f64; 4],
    pub flags: u32,
    pub reserved: u32,
}

/// Opaque handle (`stlr_builder` in C).
pub struct StlrBuilder {
    b: Option<Builder>,
    scene: Option<(f64, f64, Vec<Layer>)>,
    last_error: CString,
}

impl StlrBuilder {
    fn fail(&mut self, code: c_int, msg: impl ToString) -> c_int {
        self.last_error = cstr(&msg.to_string());
        code
    }

    fn flush(&mut self) {
        if let (Some(b), Some((t0, t1, layers))) = (self.b.as_mut(), self.scene.take()) {
            b.scene(t0, t1, layers);
        }
    }

    fn add_picture(&mut self, l: &StlrLayer, input: Input) -> c_int {
        let opt = |v: [f64; 4]| (v != [0.0; 4]).then_some(v);
        let opts = LayerOpts {
            fi: l.fi,
            t: (l.t1 > l.t0).then_some([l.t0, l.t1]),
            crop: opt(l.crop),
            crop1: opt(l.crop1),
            to: opt(l.to),
            ease: (l.flags & STLR_EASE_INOUT != 0).then(|| "inout".to_string()),
            lossless: l.flags & STLR_LOSSLESS != 0,
        };
        let (Some(b), Some(_)) = (self.b.as_mut(), self.scene.as_ref()) else {
            return self.fail(STLR_ERR_ARGUMENT, "start a scene first (or the builder is finished)");
        };
        match b.layer(input, l.x, l.y, l.w, l.h, opts) {
            Ok(layer) => {
                if let Some(s) = self.scene.as_mut() {
                    s.2.push(layer);
                }
                STLR_OK
            }
            Err(e) => self.fail(STLR_ERR_FORMAT, e),
        }
    }
}

unsafe fn text(p: *const c_char) -> Option<String> {
    (!p.is_null()).then(|| CStr::from_ptr(p).to_string_lossy().into_owned())
}

unsafe fn bytes<'a>(p: *const u8, len: usize) -> Option<&'a [u8]> {
    match (p.is_null(), len) {
        (_, 0) => Some(&[]),
        (true, _) => None,
        (false, _) => Some(std::slice::from_raw_parts(p, len)),
    }
}

fn color(rgb: u32) -> String {
    format!("#{:06x}", rgb & 0xff_ffff)
}

#[no_mangle]
pub extern "C" fn stlr_builder_new(width: u32, height: u32, fps: f64, tier: u32) -> *mut StlrBuilder {
    if width == 0 || height == 0 || !(fps > 0.0 && fps.is_finite()) || tier > 2 {
        return std::ptr::null_mut();
    }
    let b = Builder::new([width, height], fps, tier as u8);
    Box::into_raw(Box::new(StlrBuilder {
        b: Some(b),
        scene: None,
        last_error: CString::default(),
    }))
}

#[no_mangle]
pub unsafe extern "C" fn stlr_builder_free(b: *mut StlrBuilder) {
    if !b.is_null() {
        drop(Box::from_raw(b));
    }
}

#[no_mangle]
pub unsafe extern "C" fn stlr_builder_error(b: *const StlrBuilder) -> *const c_char {
    match b.as_ref() {
        Some(b) => b.last_error.as_ptr(),
        None => b"\0".as_ptr().cast(),
    }
}

#[no_mangle]
pub unsafe extern "C" fn stlr_builder_background(b: *mut StlrBuilder, rgb: u32) -> c_int {
    let Some(sb) = b.as_mut() else { return STLR_ERR_ARGUMENT };
    guard(|| match sb.b.as_mut() {
        Some(b) => {
            b.bg = color(rgb);
            STLR_OK
        }
        None => sb.fail(STLR_ERR_ARGUMENT, "the builder is finished"),
    })
}

/// Threads used to read and encode the pictures (0 = half the cores, the default). API version 4.
#[no_mangle]
pub unsafe extern "C" fn stlr_builder_threads(b: *mut StlrBuilder, threads: u32) -> c_int {
    let Some(sb) = b.as_mut() else { return STLR_ERR_ARGUMENT };
    guard(|| match sb.b.as_mut() {
        Some(b) => {
            b.threads = threads as usize;
            STLR_OK
        }
        None => sb.fail(STLR_ERR_ARGUMENT, "the builder is finished"),
    })
}

#[no_mangle]
pub unsafe extern "C" fn stlr_builder_scene(b: *mut StlrBuilder, t0: f64, t1: f64) -> c_int {
    let Some(sb) = b.as_mut() else { return STLR_ERR_ARGUMENT };
    guard(|| {
        if sb.b.is_none() {
            return sb.fail(STLR_ERR_ARGUMENT, "the builder is finished");
        }
        if !(t0.is_finite() && t1.is_finite() && t1 > t0) {
            return sb.fail(STLR_ERR_ARGUMENT, "a scene needs t1 > t0");
        }
        sb.flush();
        sb.scene = Some((t0, t1, Vec::new()));
        STLR_OK
    })
}

/// `data`: a JPEG, PNG or WebP file.
#[no_mangle]
pub unsafe extern "C" fn stlr_builder_picture(
    b: *mut StlrBuilder,
    layer: *const StlrLayer,
    data: *const u8,
    len: usize,
) -> c_int {
    let (Some(sb), Some(l), Some(d)) = (b.as_mut(), layer.as_ref(), bytes(data, len)) else {
        return STLR_ERR_ARGUMENT;
    };
    guard(|| sb.add_picture(l, Input::Bytes(d.to_vec())))
}

/// `pixels`: `height` rows of `width * channels` bytes, `channels` 3 (RGB) or 4 (RGBA, straight alpha).
#[no_mangle]
pub unsafe extern "C" fn stlr_builder_pixels(
    b: *mut StlrBuilder,
    layer: *const StlrLayer,
    pixels: *const u8,
    width: u32,
    height: u32,
    channels: u32,
) -> c_int {
    let n = (width as usize)
        .checked_mul(height as usize)
        .and_then(|v| v.checked_mul(channels as usize));
    let (Some(sb), Some(l), Some(n)) = (b.as_mut(), layer.as_ref(), n) else {
        return STLR_ERR_ARGUMENT;
    };
    if !(channels == 3 || channels == 4) || n == 0 {
        return sb.fail(STLR_ERR_ARGUMENT, "pixels need width, height and 3 or 4 channels");
    }
    let Some(px) = bytes(pixels, n) else {
        return STLR_ERR_ARGUMENT;
    };
    guard(|| {
        let pic = Picture {
            width,
            height,
            channels: channels as u8,
            pixels: px.to_vec(),
        };
        sb.add_picture(l, Input::Pixels(pic))
    })
}

/// A rectangle; `stroke` 0 = filled; `t1 <= t0` = the whole scene.
#[no_mangle]
pub unsafe extern "C" fn stlr_builder_rect(
    b: *mut StlrBuilder,
    x: f64,
    y: f64,
    w: f64,
    h: f64,
    rgb: u32,
    stroke: f64,
    t0: f64,
    t1: f64,
) -> c_int {
    let Some(sb) = b.as_mut() else { return STLR_ERR_ARGUMENT };
    guard(|| match sb.scene.as_mut() {
        Some(s) => {
            s.2.push(Builder::rect(
                [x, y, w, h],
                &color(rgb),
                stroke,
                (t1 > t0).then_some([t0, t1]),
            ));
            STLR_OK
        }
        None => sb.fail(STLR_ERR_ARGUMENT, "start a scene first"),
    })
}

/// A track stored unchanged. `mime` is required; its type (audio, subtitles, attachment) follows from it.
#[no_mangle]
pub unsafe extern "C" fn stlr_builder_track(
    b: *mut StlrBuilder,
    mime: *const c_char,
    lang: *const c_char,
    title: *const c_char,
    start: f64,
    is_default: c_int,
    data: *const u8,
    len: usize,
    id: *mut u32,
) -> c_int {
    let (Some(sb), Some(mime), Some(d)) = (b.as_mut(), text(mime), bytes(data, len)) else {
        return STLR_ERR_ARGUMENT;
    };
    let (lang, title) = (text(lang), text(title));
    guard(|| {
        let Some(bl) = sb.b.as_mut() else {
            return sb.fail(STLR_ERR_ARGUMENT, "the builder is finished");
        };
        let track = Track {
            id: 0,
            kind: project::kind_for(&mime).into(),
            mime,
            start: if start.is_finite() { start } else { 0.0 },
            lang,
            title,
            default: is_default != 0,
            role: None,
        };
        let new = bl.add_track(track, d.to_vec());
        if let Some(id) = id.as_mut() {
            *id = new;
        }
        STLR_OK
    })
}

#[no_mangle]
pub unsafe extern "C" fn stlr_builder_chapter(b: *mut StlrBuilder, t: f64, title: *const c_char) -> c_int {
    let (Some(sb), Some(title)) = (b.as_mut(), text(title)) else {
        return STLR_ERR_ARGUMENT;
    };
    guard(|| match sb.b.as_mut() {
        Some(bl) => {
            bl.chapter(t, &title);
            STLR_OK
        }
        None => sb.fail(STLR_ERR_ARGUMENT, "the builder is finished"),
    })
}

/// Encode the pictures (on all cores) and hand back the file. Free `*data` with `stlr_bytes_free(*data, *len)`.
/// The builder is spent afterwards; only `stlr_builder_error` and `stlr_builder_free` remain useful.
#[no_mangle]
pub unsafe extern "C" fn stlr_builder_finish(b: *mut StlrBuilder, data: *mut *mut u8, len: *mut usize) -> c_int {
    let (Some(sb), Some(data), Some(len)) = (b.as_mut(), data.as_mut(), len.as_mut()) else {
        return STLR_ERR_ARGUMENT;
    };
    guard(|| {
        sb.flush();
        let Some(bl) = sb.b.take() else {
            return sb.fail(STLR_ERR_ARGUMENT, "the builder is finished");
        };
        match bl.to_bytes() {
            Ok(v) => {
                let v = v.into_boxed_slice();
                *len = v.len();
                *data = Box::into_raw(v).cast();
                STLR_OK
            }
            Err(e) => sb.fail(STLR_ERR_FORMAT, e),
        }
    })
}

#[no_mangle]
pub unsafe extern "C" fn stlr_bytes_free(data: *mut u8, len: usize) {
    if !data.is_null() {
        drop(Box::from_raw(std::ptr::slice_from_raw_parts_mut(data, len)));
    }
}

/// Build `out` from a project file (docs/PROJECT.md), as `stlr build`. On failure the message goes to `err`
/// (`err_len` bytes, NUL-terminated; may be NULL).
#[no_mangle]
pub unsafe extern "C" fn stlr_build_project(
    project_path: *const c_char,
    out_path: *const c_char,
    err: *mut c_char,
    err_len: usize,
) -> c_int {
    stlr_build_project_ex(project_path, out_path, 0, err, err_len)
}

/// [`stlr_build_project`] on `threads` threads (0 = half the cores), as `stlr build --threads`. API version 4.
#[no_mangle]
pub unsafe extern "C" fn stlr_build_project_ex(
    project_path: *const c_char,
    out_path: *const c_char,
    threads: u32,
    err: *mut c_char,
    err_len: usize,
) -> c_int {
    let (Some(p), Some(o)) = (text(project_path), text(out_path)) else {
        return STLR_ERR_ARGUMENT;
    };
    let mut code = STLR_OK;
    let mut msg = String::new();
    let r = guard(|| {
        match project::load_with_threads(&p, threads as usize).and_then(|b| b.write_file(&o)) {
            Ok(_) => {}
            Err(e) => {
                code = if matches!(e, stlr_encode::Error::Io(_)) {
                    STLR_ERR_IO
                } else {
                    STLR_ERR_FORMAT
                };
                msg = e.to_string();
            }
        }
        code
    });
    if r != STLR_OK && !err.is_null() && err_len > 0 {
        let m = if msg.is_empty() {
            "internal error".to_string()
        } else {
            msg
        };
        let n = m.len().min(err_len - 1);
        std::ptr::copy_nonoverlapping(m.as_ptr(), err.cast::<u8>(), n);
        *err.add(n) = 0;
    }
    r
}
