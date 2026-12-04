//! Picture input, dedup signatures and output encoding (mozjpeg, libwebp).

use stlr_decode::{check_picture_size, decode_picture, resample, Filter, Picture};
use stlr_format::Kind;

use crate::{hash64, Error, Input, Result};

/// JPEG quality for pictures that are re-encoded.
pub const JPEG_QUALITY: f32 = 90.0;
/// Most differing dHash bits (of 64) for two pictures to be compared pixel by pixel.
pub(crate) const NEAR_HAMMING: u32 = 6;
/// Largest mean |difference| (0–255) allowed in any 8×8 block of the 256 px proxies. Strict on purpose: spread-out
/// compression noise passes, a local change (one label, one highlighted box) does not.
const NEAR_BLOCK_MAD: f64 = 6.0;
/// Re-encoded lossless-source pictures stay lossless WebP while that costs at most this times a JPEG.
const LOSSLESS_MAX_RATIO: f64 = 1.5;

fn sniff(b: &[u8]) -> Option<Kind> {
    if b.starts_with(&[0xFF, 0xD8, 0xFF]) {
        Some(Kind::JPG)
    } else if b.starts_with(b"\x89PNG\r\n\x1a\n") {
        Some(Kind::PNG)
    } else if b.len() >= 12 && &b[..4] == b"RIFF" && &b[8..12] == b"WEBP" {
        Some(Kind::WEBP)
    } else {
        None
    }
}

/// EXIF orientation (1–8) of a JPEG; 1 when absent or unreadable.
fn jpeg_orientation(b: &[u8]) -> u16 {
    let mut i = 2;
    while i + 4 <= b.len() && b[i] == 0xFF {
        let marker = b[i + 1];
        if marker == 0xDA || marker == 0xD9 {
            break;
        }
        let len = usize::from(u16::from_be_bytes([b[i + 2], b[i + 3]]));
        let Some(seg) = b.get(i + 4..i + 2 + len) else { break };
        if marker == 0xE1 && seg.starts_with(b"Exif\0\0") {
            return tiff_orientation(&seg[6..]).unwrap_or(1);
        }
        i += 2 + len;
    }
    1
}

fn tiff_orientation(t: &[u8]) -> Option<u16> {
    let le = t.starts_with(b"II");
    let r16 = |o: usize| {
        t.get(o..o + 2).map(|s| {
            if le {
                u16::from_le_bytes([s[0], s[1]])
            } else {
                u16::from_be_bytes([s[0], s[1]])
            }
        })
    };
    let r32 = |o: usize| {
        t.get(o..o + 4).map(|s| {
            if le {
                u32::from_le_bytes([s[0], s[1], s[2], s[3]])
            } else {
                u32::from_be_bytes([s[0], s[1], s[2], s[3]])
            }
        })
    };
    let ifd = r32(4)? as usize;
    (0..usize::from(r16(ifd)?))
        .map(|k| ifd + 2 + 12 * k)
        .find(|&e| r16(e) == Some(0x0112))
        .and_then(|e| r16(e + 8))
        .filter(|o| (1..=8).contains(o))
}

/// Apply an EXIF orientation so the pixels are upright.
pub(crate) fn orient(p: Picture, o: u16) -> Picture {
    if o <= 1 || o > 8 {
        return p;
    }
    let (w, h, ch) = (p.width as usize, p.height as usize, p.channels as usize);
    let (ow, oh) = if o >= 5 { (h, w) } else { (w, h) };
    let mut out = vec![0; p.pixels.len()];
    for y in 0..oh {
        for x in 0..ow {
            let (sx, sy) = match o {
                2 => (w - 1 - x, y),
                3 => (w - 1 - x, h - 1 - y),
                4 => (x, h - 1 - y),
                5 => (y, x),
                6 => (y, h - 1 - x),
                7 => (w - 1 - y, h - 1 - x),
                _ => (w - 1 - y, x),
            };
            let (s, d) = ((sy * w + sx) * ch, (y * ow + x) * ch);
            out[d..d + ch].copy_from_slice(&p.pixels[s..s + ch]);
        }
    }
    Picture {
        width: ow as u32,
        height: oh as u32,
        channels: p.channels,
        pixels: out,
    }
}

/// Upright pixels, the sniffed file kind (None for pixel input) and the EXIF orientation.
pub(crate) fn load(input: &Input) -> Result<(Picture, Option<Kind>, u16)> {
    match input {
        Input::Pixels(p) => {
            // the decoder's size limits first: after them width * height * channels cannot overflow
            check_picture_size(p.width, p.height).map_err(Error::Picture)?;
            let n = p.width as usize * p.height as usize * usize::from(p.channels);
            if !matches!(p.channels, 3 | 4) || p.pixels.len() != n {
                return Err(Error::Picture(
                    "pixels must be RGB or RGBA, width * height * channels bytes".into(),
                ));
            }
            Ok((p.clone(), None, 1))
        }
        Input::Bytes(b) => {
            let kind = sniff(b).ok_or_else(|| Error::Picture("not a JPEG, PNG or WebP file".into()))?;
            let pic = decode_picture(kind, b).map_err(Error::Picture)?;
            let o = if kind == Kind::JPG { jpeg_orientation(b) } else { 1 };
            Ok((orient(pic, o), Some(kind), o))
        }
    }
}

pub(crate) fn pixel_hash(p: &Picture) -> u64 {
    hash64(&[&[p.channels], &p.pixels])
}

fn rgba(p: &Picture) -> Picture {
    if p.channels == 4 {
        return p.clone();
    }
    let pixels = p.pixels.chunks_exact(3).flat_map(|c| [c[0], c[1], c[2], 255]).collect();
    Picture {
        channels: 4,
        pixels,
        ..*p
    }
}

/// dHash of the 9×8 grey thumbnail, and an RGBA proxy at most 256 px on its long side.
pub(crate) fn signature(p: &Picture) -> (u64, Picture) {
    let ch = p.channels as usize;
    let grey = Picture {
        width: p.width,
        height: p.height,
        channels: 1,
        pixels: p
            .pixels
            .chunks_exact(ch)
            .map(|c| {
                ((u32::from(c[0]) * 19595 + u32::from(c[1]) * 38470 + u32::from(c[2]) * 7471 + 0x8000) >> 16) as u8
            })
            .collect(),
    };
    let full = |q: &Picture| [0.0, 0.0, f64::from(q.width), f64::from(q.height)];
    let g = resample(&grey, full(&grey), 9, 8, Filter::Bilinear).pixels;
    let dhash = (0..8)
        .flat_map(|y| (0..8).map(move |x| (y, x)))
        .fold(0u64, |h, (y, x)| (h << 1) | u64::from(g[y * 9 + x + 1] > g[y * 9 + x]));
    let (w, h) = (f64::from(p.width), f64::from(p.height));
    let s = (256.0 / w.max(h)).min(1.0);
    let (pw, ph) = (((w * s).round() as usize).max(1), ((h * s).round() as usize).max(1));
    // Shrink first, then add alpha: the same pixels as shrinking an RGBA copy, without copying the full picture.
    let proxy = if s < 1.0 {
        rgba(&resample(p, full(p), pw, ph, Filter::Bilinear))
    } else {
        rgba(p)
    };
    (dhash, proxy)
}

/// True when two proxies differ by at most `NEAR_BLOCK_MAD` in every 8×8 block. Blocks at the right and bottom
/// edges may be smaller; every pixel is in one block, so a small proxy is compared too.
pub(crate) fn near_same(a: &Picture, b: &Picture) -> bool {
    if (a.width, a.height) != (b.width, b.height) {
        return false;
    }
    let (w, h) = (a.width as usize, a.height as usize);
    let d: Vec<f64> = a
        .pixels
        .chunks_exact(4)
        .zip(b.pixels.chunks_exact(4))
        .map(|(x, y)| x.iter().zip(y).map(|(p, q)| f64::from(p.abs_diff(*q))).sum::<f64>() / 4.0)
        .collect();
    (0..h.div_ceil(8)).all(|by| {
        (0..w.div_ceil(8)).all(|bx| {
            let (ys, xs) = (by * 8..(by * 8 + 8).min(h), bx * 8..(bx * 8 + 8).min(w));
            let n = (ys.len() * xs.len()) as f64;
            let sum: f64 = ys.flat_map(|y| d[y * w + xs.start..y * w + xs.end].iter()).sum();
            sum / n <= NEAR_BLOCK_MAD
        })
    })
}

fn webp_lossless(p: &Picture, method: i32) -> Result<Vec<u8>> {
    use libwebp_sys as w;
    let fail = |what: &str| Error::Picture(format!("libwebp: {what} failed"));
    // SAFETY: plain libwebp calls on buffers we own; the picture and the writer are freed on every path.
    unsafe {
        let mut cfg = w::WebPConfig::new().map_err(|_| fail("config"))?;
        cfg.lossless = 1;
        cfg.quality = 100.0;
        cfg.method = method;
        let mut pic = w::WebPPicture::new().map_err(|_| fail("picture"))?;
        pic.use_argb = 1;
        pic.width = p.width as i32;
        pic.height = p.height as i32;
        let stride = (p.width * u32::from(p.channels)) as i32;
        let imported = if p.channels == 4 {
            w::WebPPictureImportRGBA(&mut pic, p.pixels.as_ptr(), stride)
        } else {
            w::WebPPictureImportRGB(&mut pic, p.pixels.as_ptr(), stride)
        };
        if imported == 0 {
            w::WebPPictureFree(&mut pic);
            return Err(fail("import"));
        }
        let mut wr = std::mem::zeroed::<w::WebPMemoryWriter>();
        w::WebPMemoryWriterInit(&mut wr);
        pic.writer = Some(w::WebPMemoryWrite);
        pic.custom_ptr = (&mut wr as *mut w::WebPMemoryWriter).cast();
        let ok = w::WebPEncode(&cfg, &mut pic) != 0;
        let out = if ok && !wr.mem.is_null() {
            std::slice::from_raw_parts(wr.mem, wr.size).to_vec()
        } else {
            Vec::new()
        };
        w::WebPMemoryWriterClear(&mut wr);
        w::WebPPictureFree(&mut pic);
        if out.is_empty() {
            return Err(fail("encode"));
        }
        Ok(out)
    }
}

fn jpeg(p: &Picture) -> Result<Vec<u8>> {
    // ponytail: baseline mozjpeg (Huffman-optimised; same bytes as libjpeg-turbo at the same quality). mozjpeg's
    // trellis/progressive mode crashed on grainy 1080p pictures (mozjpeg 0.10.13), so it stays off.
    let mut c = mozjpeg::Compress::new(mozjpeg::ColorSpace::JCS_RGB);
    c.set_fastest_defaults();
    c.set_optimize_coding(true);
    c.set_size(p.width as usize, p.height as usize);
    c.set_quality(JPEG_QUALITY);
    let mut s = c.start_compress(Vec::new())?;
    s.write_scanlines(&p.pixels)?;
    Ok(s.finish()?)
}

/// Whether lossless WebP is clearly far over `LOSSLESS_MAX_RATIO` x the JPEG, judged on 8 strips of 16 rows spread
/// down the picture. Photos and grain take seconds to encode losslessly only to lose; this costs about an eighth.
/// Near the threshold (within 2x) the full trial still decides.
fn lossless_hopeless(p: &Picture) -> Result<bool> {
    const STRIPS: usize = 8;
    const ROWS: usize = 16;
    let h = p.height as usize;
    if h < STRIPS * ROWS * 2 {
        return Ok(false);
    }
    let row = p.width as usize * usize::from(p.channels);
    let mut pixels = Vec::with_capacity(STRIPS * ROWS * row);
    for k in 0..STRIPS {
        let y = (h - ROWS) * k / (STRIPS - 1);
        pixels.extend_from_slice(&p.pixels[y * row..(y + ROWS) * row]);
    }
    let sample = Picture {
        height: (STRIPS * ROWS) as u32,
        pixels,
        ..*p
    };
    let ratio = webp_lossless(&sample, 4)?.len() as f64 / jpeg(&sample)?.len() as f64;
    Ok(ratio > 2.0 * LOSSLESS_MAX_RATIO)
}

/// Resize (if `target`) and encode: alpha or `lossless` -> lossless WebP; otherwise JPEG, except that a picture
/// from a lossless source (PNG, WebP, pixels) stays lossless WebP when that costs at most 1.5x the JPEG.
pub(crate) fn encode(input: &Input, target: Option<(u32, u32)>, lossless: bool) -> Result<(Kind, Vec<u8>)> {
    let (mut pic, kind, _) = load(input)?;
    if let Some((tw, th)) = target {
        let (w, h) = (f64::from(pic.width), f64::from(pic.height));
        let s = (f64::from(tw) / w).min(f64::from(th) / h);
        let (nw, nh) = (((w * s).round() as usize).max(1), ((h * s).round() as usize).max(1));
        pic = resample(&pic, [0.0, 0.0, w, h], nw, nh, Filter::Lanczos);
    }
    if pic.channels == 4 || lossless {
        return Ok((Kind::WEBP, webp_lossless(&pic, 6)?));
    }
    let jpg = jpeg(&pic)?;
    if kind != Some(Kind::JPG) && !lossless_hopeless(&pic)? {
        let wl = webp_lossless(&pic, 4)?;
        if wl.len() as f64 <= LOSSLESS_MAX_RATIO * jpg.len() as f64 {
            return Ok((Kind::WEBP, wl));
        }
    }
    Ok((Kind::JPG, jpg))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn orientation_maps_corners() {
        // 2x1: red, green
        let p = Picture {
            width: 2,
            height: 1,
            channels: 3,
            pixels: vec![255, 0, 0, 0, 255, 0],
        };
        let r = orient(p.clone(), 6); // rotate 90 cw: 1x2, red on top
        assert_eq!((r.width, r.height, &r.pixels[..3]), (1, 2, &[255, 0, 0][..]));
        let r = orient(p.clone(), 8); // rotate 90 ccw: green on top
        assert_eq!(&r.pixels[..3], &[0, 255, 0]);
        assert_eq!(&orient(p, 2).pixels[..3], &[0, 255, 0]);
    }

    #[test]
    fn reads_exif_orientation() {
        let mut j = vec![0xFF, 0xD8, 0xFF, 0xE1, 0x00, 0x22];
        j.extend(b"Exif\0\0MM\0\x2a\0\0\0\x08\0\x01\x01\x12\0\x03\0\0\0\x01\0\x06\0\0\0\0\0\0");
        j.extend([0xFF, 0xDA]);
        assert_eq!(jpeg_orientation(&j), 6);
        assert_eq!(jpeg_orientation(&[0xFF, 0xD8, 0xFF, 0xDA]), 1);
    }
}
