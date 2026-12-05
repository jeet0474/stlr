//! L3: finished RGB frames. Pure-Rust JPEG/PNG/WebP decoding, a PIL-compatible resampler (Lanczos when shrinking,
//! bicubic when enlarging 2x or more, fractional source windows) and the compositing rules of SPEC 3.3.

use std::collections::HashMap;
use std::io::Cursor;
use std::sync::Arc;

use stlr_format::{Kind, Layer, Source};

use crate::{Base, Decoder, Draw, Error, Frame, Result};

/// Largest picture side accepted (SPEC 1.5).
pub const MAX_PICTURE_SIDE: u32 = 16384;
/// Largest decoded picture accepted, in RGBA bytes (SPEC 1.5).
pub const MAX_PICTURE_BYTES: u64 = 64 << 20;
/// Largest canvas the renderer draws, as RGB bytes: 256 MiB, room for 8K (7680×4320 is 95 MiB). The format allows
/// 16384×16384 (768 MiB), and the renderer holds up to three frames, so a larger canvas is refused rather than drawn.
// ponytail: one fixed limit; make it a Renderer setting when a host needs larger canvases.
pub const MAX_CANVAS_BYTES: u64 = 256 << 20;

/// A decoded picture: 3 (RGB) or 4 (RGBA, straight alpha) bytes per pixel, rows top to bottom.
#[derive(Clone, Debug, PartialEq)]
pub struct Picture {
    /// Width in pixels.
    pub width: u32,
    /// Height in pixels.
    pub height: u32,
    /// 3 or 4.
    pub channels: u8,
    /// Pixel bytes.
    pub pixels: Vec<u8>,
}

/// Whether a picture of this size may be decoded: both sides 1 to `MAX_PICTURE_SIDE`, and at most
/// `MAX_PICTURE_BYTES` as RGBA. The encoder applies the same check to pixels it is given.
pub fn check_picture_size(w: u32, h: u32) -> std::result::Result<(), String> {
    if w == 0
        || h == 0
        || w > MAX_PICTURE_SIDE
        || h > MAX_PICTURE_SIDE
        || u64::from(w) * u64::from(h) * 4 > MAX_PICTURE_BYTES
    {
        return Err(format!("picture size {w}x{h} out of range"));
    }
    Ok(())
}

fn gray_to_rgb(px: &[u8], alpha: bool) -> Vec<u8> {
    let step = if alpha { 2 } else { 1 };
    let mut out = Vec::with_capacity(px.len() / step * if alpha { 4 } else { 3 });
    for c in px.chunks_exact(step) {
        out.extend_from_slice(&[c[0], c[0], c[0]]);
        if alpha {
            out.push(c[1]);
        }
    }
    out
}

/// Decode a stored picture. Sizes are checked before any pixel memory is allocated.
pub fn decode_picture(kind: Kind, data: &[u8]) -> std::result::Result<Picture, String> {
    match kind {
        Kind::JPG => {
            let mut d = jpeg_decoder::Decoder::new(data);
            d.read_info().map_err(|e| e.to_string())?;
            let info = d.info().ok_or("jpeg without a frame header")?;
            let (w, h) = (u32::from(info.width), u32::from(info.height));
            check_picture_size(w, h)?;
            let px = d.decode().map_err(|e| e.to_string())?;
            let pixels = match info.pixel_format {
                jpeg_decoder::PixelFormat::RGB24 => px,
                jpeg_decoder::PixelFormat::L8 => gray_to_rgb(&px, false),
                jpeg_decoder::PixelFormat::L16 => px.chunks_exact(2).flat_map(|c| [c[0]; 3]).collect(),
                jpeg_decoder::PixelFormat::CMYK32 => px
                    .chunks_exact(4)
                    .flat_map(|c| {
                        let k = u32::from(c[3]);
                        [0, 1, 2].map(|i| (u32::from(c[i]) * k / 255) as u8)
                    })
                    .collect(),
            };
            Ok(Picture {
                width: w,
                height: h,
                channels: 3,
                pixels,
            })
        }
        Kind::PNG => {
            let mut d = png::Decoder::new(Cursor::new(data));
            d.set_transformations(png::Transformations::EXPAND | png::Transformations::STRIP_16);
            let mut r = d.read_info().map_err(|e| e.to_string())?;
            let (w, h) = (r.info().width, r.info().height);
            check_picture_size(w, h)?;
            // png 0.18.1 panics while expanding a palette that is not whole RGB entries (found by fuzzing). Fixed
            // upstream in image-rs/image-png#682, not released yet (#721); remove this once a png release has the fix.
            if r.info()
                .palette
                .as_ref()
                .is_some_and(|p| p.len() % 3 != 0 || p.len() > 768)
            {
                return Err("png palette is not 1 to 256 RGB entries".into());
            }
            let mut buf = vec![0; r.output_buffer_size().ok_or("png too large")?];
            let out = r.next_frame(&mut buf).map_err(|e| e.to_string())?;
            buf.truncate(out.buffer_size());
            let (channels, pixels) = match out.color_type {
                png::ColorType::Rgb => (3, buf),
                png::ColorType::Rgba => (4, buf),
                png::ColorType::Grayscale => (3, gray_to_rgb(&buf, false)),
                png::ColorType::GrayscaleAlpha => (4, gray_to_rgb(&buf, true)),
                png::ColorType::Indexed => return Err("unexpanded palette png".into()),
            };
            Ok(Picture {
                width: w,
                height: h,
                channels,
                pixels,
            })
        }
        Kind::WEBP => {
            let mut d = image_webp::WebPDecoder::new(Cursor::new(data)).map_err(|e| e.to_string())?;
            let (w, h) = d.dimensions();
            check_picture_size(w, h)?;
            let channels = if d.has_alpha() { 4 } else { 3 };
            let mut buf = vec![0; d.output_buffer_size().ok_or("webp too large")?];
            d.read_image(&mut buf).map_err(|e| e.to_string())?;
            Ok(Picture {
                width: w,
                height: h,
                channels,
                pixels: buf,
            })
        }
        _ => Err(format!("{kind} is not a picture kind")),
    }
}

// ------------------------------------------------------------------ resampling (PIL's two-pass convolution)

fn lanczos(x: f64) -> f64 {
    let sinc = |x: f64| {
        if x == 0.0 {
            1.0
        } else {
            (std::f64::consts::PI * x).sin() / (std::f64::consts::PI * x)
        }
    };
    if x.abs() < 3.0 {
        sinc(x) * sinc(x / 3.0)
    } else {
        0.0
    }
}

fn bilinear(x: f64) -> f64 {
    let x = x.abs();
    if x < 1.0 {
        1.0 - x
    } else {
        0.0
    }
}

fn bicubic(x: f64) -> f64 {
    const A: f64 = -0.5;
    let x = x.abs();
    if x < 1.0 {
        ((A + 2.0) * x - (A + 3.0)) * x * x + 1.0
    } else if x < 2.0 {
        (((x - 5.0) * x + 8.0) * x - 4.0) * A
    } else {
        0.0
    }
}

/// Resampling filter (the same kernels as PIL).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Filter {
    /// Triangle, support 1.
    Bilinear,
    /// Cubic, a = -0.5, support 2.
    Bicubic,
    /// Lanczos-3.
    Lanczos,
}

/// Per output pixel: first input index and normalised weights.
fn coefficients(in_size: usize, in0: f64, in1: f64, out_size: usize, filter: Filter) -> Vec<(usize, Vec<f64>)> {
    let (filter, support): (fn(f64) -> f64, f64) = match filter {
        Filter::Bilinear => (bilinear, 1.0),
        Filter::Bicubic => (bicubic, 2.0),
        Filter::Lanczos => (lanczos, 3.0),
    };
    let scale = (in1 - in0) / out_size as f64;
    let fscale = scale.max(1.0);
    let support = support * fscale;
    (0..out_size)
        .map(|o| {
            let center = in0 + (o as f64 + 0.5) * scale;
            let lo = ((center - support + 0.5) as i64).max(0) as usize;
            let hi = ((center + support + 0.5) as i64).clamp(0, in_size as i64) as usize;
            let mut w: Vec<f64> = (lo..hi.max(lo))
                .map(|x| filter((x as f64 - center + 0.5) / fscale))
                .collect();
            let sum: f64 = w.iter().sum();
            if sum != 0.0 {
                w.iter_mut().for_each(|v| *v /= sum);
            }
            (lo, w)
        })
        .collect()
}

fn clip8(v: f64) -> u8 {
    (v + 0.5).floor().clamp(0.0, 255.0) as u8
}

/// Resize the source window `bx = [x0, y0, x1, y1]` (picture pixels) of `p` to `w x h` the way players do:
/// Lanczos when shrinking or mildly enlarging, bicubic when enlarging 2x or more.
fn resize(p: &Picture, bx: [f64; 4], w: usize, h: usize, threads: usize) -> Picture {
    let enlarge = w as f64 / (bx[2] - bx[0]) >= 2.0 || h as f64 / (bx[3] - bx[1]) >= 2.0;
    resample_on(
        p,
        bx,
        w,
        h,
        if enlarge { Filter::Bicubic } else { Filter::Lanczos },
        threads,
    )
}

/// Resize the source window `bx = [x0, y0, x1, y1]` (picture pixels, fractional allowed) of `p` to `w x h`
/// with `filter`. Two separable passes rounded to 8 bits in between, alpha premultiplied while filtering (as PIL).
pub fn resample(p: &Picture, bx: [f64; 4], w: usize, h: usize, filter: Filter) -> Picture {
    resample_on(p, bx, w, h, filter, 1)
}

/// Run `f(first_row, rows)` over blocks of the `row_len`-byte rows of `buf`, on up to `threads` threads. Small
/// buffers stay on the calling thread.
fn par_rows(buf: &mut [u8], row_len: usize, threads: usize, f: impl Fn(usize, &mut [u8]) + Sync) {
    let rows = buf.len() / row_len.max(1);
    let threads = threads.min(rows).max(1);
    if threads == 1 || buf.len() < (256 << 10) {
        f(0, buf);
        return;
    }
    let per = rows.div_ceil(threads);
    std::thread::scope(|sc| {
        for (i, block) in buf.chunks_mut(per * row_len).enumerate() {
            let f = &f;
            sc.spawn(move || f(i * per, block));
        }
    });
}

fn resample_on(p: &Picture, bx: [f64; 4], w: usize, h: usize, filter: Filter, threads: usize) -> Picture {
    let ch = p.channels as usize;
    let (iw, ih) = (p.width as usize, p.height as usize);
    let hc = coefficients(iw, bx[0], bx[2], w, filter);
    let vc = coefficients(ih, bx[1], bx[3], h, filter);
    let need_h = w != iw || bx[0] != 0.0 || bx[2] != iw as f64;
    let need_v = h != ih || bx[1] != 0.0 || bx[3] != ih as f64;
    let (y_first, y_last) = if need_v {
        (
            vc.iter().map(|c| c.0).min().unwrap_or(0),
            vc.iter().map(|c| c.0 + c.1.len()).max().unwrap_or(0),
        )
    } else {
        (0, ih)
    };
    let stride = iw * ch;
    // Only the rows the vertical pass needs; straight alpha -> premultiplied for filtering, as PIL does.
    let rows_in = &p.pixels[y_first * stride..y_last * stride];
    let premultiplied: Vec<u8>;
    let src: &[u8] = if ch == 4 {
        premultiplied = rows_in
            .chunks_exact(4)
            .flat_map(|c| {
                let a = u32::from(c[3]);
                let m = |v: u8| {
                    let t = u32::from(v) * a + 128;
                    ((t + (t >> 8)) >> 8) as u8
                };
                [m(c[0]), m(c[1]), m(c[2]), c[3]]
            })
            .collect();
        &premultiplied
    } else {
        rows_in
    };

    // horizontal pass over the rows the vertical pass needs (sums in tap order, so results match the reference)
    let rows = y_last - y_first;
    let tw = if need_h { w } else { iw };
    let mut tmp = vec![0u8; tw * rows * ch];
    par_rows(&mut tmp, tw * ch, threads, |first, block| {
        for (r, drow) in block.chunks_exact_mut(tw * ch).enumerate() {
            let srow = &src[(first + r) * stride..(first + r + 1) * stride];
            if !need_h {
                drow.copy_from_slice(srow);
                continue;
            }
            for ((lo, wts), px) in hc.iter().zip(drow.chunks_exact_mut(ch)) {
                let mut acc = [0f64; 4];
                for (wt, sp) in wts.iter().zip(srow[lo * ch..].chunks_exact(ch)) {
                    for c in 0..ch {
                        acc[c] += wt * f64::from(sp[c]);
                    }
                }
                for c in 0..ch {
                    px[c] = clip8(acc[c]);
                }
            }
        }
    });

    // vertical pass, a whole output row at a time
    let row = tw * ch;
    let out = if need_v {
        let mut out = vec![0u8; row * h];
        par_rows(&mut out, row, threads, |first, block| {
            let mut acc = vec![0f64; row];
            for ((lo, wts), orow) in vc[first..].iter().zip(block.chunks_exact_mut(row)) {
                acc.fill(0.0);
                for (k, wt) in wts.iter().enumerate() {
                    let start = (lo - y_first + k) * row;
                    for (a, &v) in acc.iter_mut().zip(&tmp[start..start + row]) {
                        *a += wt * f64::from(v);
                    }
                }
                for (d, &a) in orow.iter_mut().zip(&acc) {
                    *d = clip8(a);
                }
            }
        });
        out
    } else {
        tmp
    };
    let mut out = out;

    if ch == 4 {
        for c in out.chunks_exact_mut(4) {
            let a = u32::from(c[3]);
            for v in &mut c[..3] {
                *v = (u32::from(*v) * 255 + a / 2)
                    .checked_div(a)
                    .map_or(0, |x| x.min(255) as u8);
            }
        }
    }
    Picture {
        width: tw as u32,
        height: h as u32,
        channels: p.channels,
        pixels: out,
    }
}

// ------------------------------------------------------------------ compositing

fn div255(v: u32) -> u8 {
    let t = v + 128;
    ((t + (t >> 8)) >> 8) as u8
}

/// A finished frame: RGB, `width * height * 3` bytes.
#[derive(Clone, Debug, PartialEq)]
pub struct Rgb {
    /// Width.
    pub width: u32,
    /// Height.
    pub height: u32,
    /// Pixels.
    pub pixels: Vec<u8>,
}

impl Rgb {
    fn new(w: u32, h: u32, c: [u8; 3]) -> Self {
        Rgb {
            width: w,
            height: h,
            pixels: if c[0] == c[1] && c[1] == c[2] {
                vec![c[0]; (w * h * 3) as usize]
            } else {
                c.repeat((w * h) as usize)
            },
        }
    }

    fn paste(&mut self, p: &Picture, x: i64, y: i64, opacity: f64) {
        let (cw, chh) = (i64::from(self.width), i64::from(self.height));
        let ch = p.channels as usize;
        if ch == 3 && opacity >= 1.0 {
            // opaque: copy the visible part of each row
            let (px0, px1) = ((-x).max(0), i64::from(p.width).min(cw - x));
            if px1 <= px0 {
                return;
            }
            for py in (-y).max(0)..i64::from(p.height).min(chh - y) {
                let s = ((py * i64::from(p.width) + px0) * 3) as usize;
                let d = (((y + py) * cw + x + px0) * 3) as usize;
                let n = ((px1 - px0) * 3) as usize;
                self.pixels[d..d + n].copy_from_slice(&p.pixels[s..s + n]);
            }
            return;
        }
        let const_mask = (255.0 * opacity) as u32; // PIL: int(255 * a)
        for py in 0..i64::from(p.height) {
            let cy = y + py;
            if cy < 0 || cy >= chh {
                continue;
            }
            for px in 0..i64::from(p.width) {
                let cx = x + px;
                if cx < 0 || cx >= cw {
                    continue;
                }
                let s = ((py * i64::from(p.width) + px) as usize) * ch;
                let d = ((cy * cw + cx) as usize) * 3;
                let m = match (ch, opacity >= 1.0) {
                    (3, true) => 255,
                    (3, false) => const_mask,
                    (_, true) => u32::from(p.pixels[s + 3]),
                    (_, false) => (f64::from(p.pixels[s + 3]) * opacity) as u32,
                };
                for c in 0..3 {
                    let (sv, dv) = (u32::from(p.pixels[s + c]), u32::from(self.pixels[d + c]));
                    self.pixels[d + c] = if m == 255 {
                        sv as u8
                    } else {
                        div255(dv * (255 - m) + sv * m)
                    };
                }
            }
        }
    }

    fn fill(&mut self, x0: i64, y0: i64, x1: i64, y1: i64, c: [u8; 3]) {
        let (w, h) = (i64::from(self.width), i64::from(self.height));
        for y in y0.max(0)..=y1.min(h - 1) {
            for x in x0.max(0)..=x1.min(w - 1) {
                let d = ((y * w + x) * 3) as usize;
                self.pixels[d..d + 3].copy_from_slice(&c);
            }
        }
    }

    fn rect(&mut self, dst: [f64; 4], c: [u8; 3], stroke: f64) {
        // PIL: rectangle([x, y, x + w - 1, y + h - 1]), outline drawn inside
        let (x0, y0) = (dst[0] as i64, dst[1] as i64);
        let (x1, y1) = ((dst[0] + dst[2] - 1.0) as i64, (dst[1] + dst[3] - 1.0) as i64);
        if x1 < x0 || y1 < y0 {
            return;
        }
        let s = stroke as i64;
        if s <= 0 {
            self.fill(x0, y0, x1, y1, c);
            return;
        }
        // saturating: a huge stroke or a rectangle far off the canvas (fuzzing found 5e89) only clips, never overflows
        self.fill(x0, y0, x1, y0.saturating_add(s - 1).min(y1), c);
        self.fill(x0, y1.saturating_sub(s - 1).max(y0), x1, y1, c);
        self.fill(x0, y0, x0.saturating_add(s - 1).min(x1), y1, c);
        self.fill(x1.saturating_sub(s - 1).max(x0), y0, x1, y1, c);
    }
}

// ------------------------------------------------------------------ renderer

type SizedKey = (u32, u32, u32, [u64; 4], [u32; 4]);

/// Draws finished frames. Keeps decoded and resized pictures in a cache with a byte budget.
pub struct Renderer {
    pictures: HashMap<u32, Arc<Picture>>,
    sized: HashMap<SizedKey, Arc<Picture>>,
    used: usize,
    budget: usize,
    previous: Option<(u64, Rgb)>,
    /// The last frame drawn: a still scene asks for the same draw list many times.
    last: Option<(Frame, Rgb)>,
    threads: usize,
    stats: RenderStats,
}

/// Work a renderer has done: pictures decoded and resized. More than once per picture means a cache dropped it.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct RenderStats {
    pub decodes: u64,
    pub resizes: u64,
}

impl Default for Renderer {
    fn default() -> Self {
        Self::with_budget(512 << 20)
    }
}

impl Renderer {
    /// A renderer with the default 512 MiB cache budget.
    pub fn new() -> Self {
        Self::default()
    }

    /// A renderer whose caches stay under `bytes` (the frame being drawn may exceed it briefly).
    pub fn with_budget(bytes: usize) -> Self {
        Renderer {
            pictures: HashMap::new(),
            sized: HashMap::new(),
            used: 0,
            budget: bytes,
            previous: None,
            last: None,
            threads: crate::default_threads(),
            stats: RenderStats::default(),
        }
    }

    /// Threads used to resize pictures within one frame (0 = [`default_threads`](crate::default_threads), half the
    /// cores). Set 1 when rendering several frames at once on separate threads.
    pub fn set_threads(&mut self, n: usize) {
        self.threads = if n == 0 { crate::default_threads() } else { n };
    }

    /// Pictures decoded and resized so far.
    pub fn stats(&self) -> RenderStats {
        self.stats
    }

    fn remember(&mut self, bytes: usize) {
        self.used += bytes;
        if self.used > self.budget {
            self.sized.clear();
            self.used = self.pictures.values().map(|p| p.pixels.len()).sum();
            if self.used > self.budget {
                self.pictures.clear();
                self.used = 0;
            }
        }
    }

    fn picture<S: Source>(&mut self, dec: &mut Decoder<S>, id: u32) -> Result<Arc<Picture>> {
        if let Some(p) = self.pictures.get(&id) {
            return Ok(p.clone());
        }
        let (kind, data) = dec.picture(id)?;
        let p = Arc::new(decode_picture(kind, &data).map_err(|e| Error::Picture(id, e))?);
        self.stats.decodes += 1;
        self.remember(p.pixels.len());
        self.pictures.insert(id, p.clone());
        Ok(p)
    }

    /// The finished RGB frame at time `t`.
    pub fn render<S: Source>(&mut self, dec: &mut Decoder<S>, t: f64) -> Result<Rgb> {
        let [w, h] = dec.timeline().visual.canvas;
        if u64::from(w) * u64::from(h) * 3 > MAX_CANVAS_BYTES {
            return Err(Error::TooLarge(format!(
                "canvas {w}x{h} is over the renderer's limit of {} MiB",
                MAX_CANVAS_BYTES >> 20
            )));
        }
        // A cross-fade starts from the previous scene's last frame, which may itself be mid-fade. Follow that chain
        // back to a frame drawn on the background (in a loop: a file can chain thousands of fades), then draw forward.
        let frame = dec.frame_at(t);
        if let Some((f, img)) = &self.last {
            if *f == frame {
                return Ok(img.clone());
            }
        }
        let mut chain = vec![frame.clone()];
        let mut canvas = loop {
            match chain[chain.len() - 1].base {
                Base::Background(c) => break Rgb::new(w, h, c),
                Base::PreviousFrame { at } => match &self.previous {
                    Some((k, img)) if *k == at.to_bits() => break img.clone(),
                    _ => chain.push(dec.frame_at(at)), // `at` is in an earlier scene, so this ends
                },
            }
        };
        for i in (0..chain.len()).rev() {
            self.draw(dec, &chain[i], &mut canvas)?;
            if i == 1 {
                if let Base::PreviousFrame { at } = chain[0].base {
                    self.previous = Some((at.to_bits(), canvas.clone()));
                }
            }
        }
        self.last = Some((frame, canvas.clone()));
        Ok(canvas)
    }

    fn draw<S: Source>(&mut self, dec: &mut Decoder<S>, frame: &Frame, canvas: &mut Rgb) -> Result<()> {
        let (cw, ch) = (f64::from(canvas.width), f64::from(canvas.height));
        for d in &frame.draws {
            match *d {
                Draw::Rect { dst, color, stroke, .. } => canvas.rect(dst, color, stroke),
                Draw::Picture {
                    id,
                    layer,
                    src,
                    dst,
                    opacity,
                } => {
                    // Placed at rounded coordinates and size; only the part that lands on the canvas is resampled.
                    // Each output pixel keeps its filter centre and scale, so clipping does not change any pixel,
                    // and a huge layer costs no more than the canvas.
                    let (x, y) = (dst[0].round(), dst[1].round());
                    let (dw, dh) = (dst[2].round().max(1.0), dst[3].round().max(1.0));
                    let (c0, c1) = ((-x).max(0.0), dw.min(cw - x));
                    let (r0, r1) = ((-y).max(0.0), dh.min(ch - y));
                    if c1 <= c0 || r1 <= r0 {
                        continue;
                    }
                    let moving = frame
                        .scene
                        .and_then(|s| dec.timeline().visual.scenes[s].layers.get(layer))
                        .is_some_and(|l| matches!(l, Layer::Picture(p) if p.to.is_some() || p.crop1.is_some()));
                    let clip = [c0, r0, c1, r1].map(|v| v as u32);
                    let key = (id, dw as u32, dh as u32, src.map(f64::to_bits), clip);
                    let sized = match self.sized.get(&key) {
                        Some(p) => p.clone(),
                        None => {
                            let pic = self.picture(dec, id)?;
                            let whole = c0 == 0.0 && r0 == 0.0 && c1 == dw && r1 == dh;
                            let sized = if whole
                                && src == [0.0, 0.0, 1.0, 1.0]
                                && f64::from(pic.width) == dw
                                && f64::from(pic.height) == dh
                            {
                                pic
                            } else {
                                let (pw, ph) = (f64::from(pic.width), f64::from(pic.height));
                                let (sx, sy) = (src[2] * pw / dw, src[3] * ph / dh); // source pixels per output pixel
                                let (bx0, by0) = (src[0] * pw, src[1] * ph);
                                let bx = [bx0 + c0 * sx, by0 + r0 * sy, bx0 + c1 * sx, by0 + r1 * sy];
                                Arc::new(resize(&pic, bx, (c1 - c0) as usize, (r1 - r0) as usize, self.threads))
                            };
                            if !moving {
                                self.stats.resizes += 1;
                                self.remember(sized.pixels.len());
                                self.sized.insert(key, sized.clone());
                            }
                            sized
                        }
                    };
                    canvas.paste(&sized, (x + c0) as i64, (y + r0) as i64, opacity);
                }
            }
        }
        Ok(())
    }
}
