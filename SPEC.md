# STLR format specification, version 2 (draft)

Status: **draft**. The reference implementation passes every conformance file; the spec will be frozen after a final review ([roadmap](docs/ROADMAP.md)). The key words MUST, SHOULD and MAY are used as in RFC 2119.

STLR (Stillreel, extension `.stlr`, media type `video/x-stlr` until registered) stores video made of still pictures: lectures, tutorials, explainers, slideshows, storyboards, podcasts with artwork.

The format does **one new thing**: the **visual track**. Each different picture is stored once, and a timeline says where and when it is drawn (scenes, layers, fades, pan and zoom). Everything else (audio, subtitles, chapters, attachments) is stored **as in other containers**: ordinary files in ordinary codecs, kept byte for byte.

Version 1 was used only by the pre-release Python prototype. Decoders are not required to read it.

---

## 1. Container

All integers are little-endian. A file is:

```
header   8 bytes
INDX     chunk   index of every entry
TIME     chunk   the timeline (id 0)
ASET*    chunks  pictures and tracks
footer   12 bytes
```

### 1.1 Header

| Offset | Size | Field | Value |
|---|---|---|---|
| 0 | 4 | magic | `STLR` (0x53 0x54 0x4C 0x52) |
| 4 | 1 | version | `2` |
| 5 | 1 | tier | picture tier, section 4 |
| 6 | 1 | flags | bit 0 = fast-start (INDX directly after the header, TIME first, entries in first-use order). Other bits 0. |
| 7 | 1 | reserved | 0 |

Writers MUST set the other flag bits and the reserved byte to 0. Readers MUST ignore them, so a later version can use them for hints that older readers may skip. A change that older readers cannot ignore needs a new version number.

### 1.2 Chunks

Every chunk is `type (4 bytes) | length (u64) | payload (length bytes)`.

| Type | Payload |
|---|---|
| `INDX` | `count (u32)`, then `count` entries of `id (u32) | offset (u64) | length (u64) | kind (4 bytes)` |
| `TIME` | the timeline: zlib-compressed UTF-8 JSON (section 2) |
| `ASET` | `id (u32) | kind (4 bytes) | data` |

Index `offset` and `length` point at the **data bytes** of an entry (for `ASET`, after its 8-byte id+kind prefix; for `TIME`, the compressed JSON). Entry id `0` is the timeline, kind `TIME`. Ids are unique.

Readers MUST NOT need any chunk other than the index to find data. Unknown chunk types MUST be skipped.

### 1.3 Footer

`index offset (u64) | STLR`. Readers MAY locate the index through the footer (works for any layout) or, when the fast-start flag is set, read it directly after the header (works for streaming before the file is complete).

### 1.4 Entry kinds

| Kind | Entry holds | Section |
|---|---|---|
| `TIME` | timeline | 2 |
| `jpg ` `png ` `webp` | a picture, complete standard file | 3 |
| `trak` | a complete standard media file for a non-visual track | 5 |

Future picture codecs (`avif`, `jxl `, `heic`) MUST be listed in the timeline's `req` (2.1) so older decoders refuse the file instead of drawing it wrong.

### 1.5 Validation (decoders MUST)

- Reject files shorter than 20 bytes, with a wrong magic, or an unknown version.
- Check every `offset + length` against the file size before reading; reject on overflow.
- Reject an index with `4 + count × 24 > chunk length`, or without id 0.
- Bound the decompressed timeline: reject above 16 MiB (zlib bombs).
- Reject a `visual.dur` above 86 400 s (24 hours), so frame counts stay bounded.
- Bound picture dimensions before decoding: reject above 16384 × 16384 or above 64 MiB of decoded RGBA per picture.
- Treat every string, number and reference in the timeline as untrusted (missing ids, negative sizes, NaN).

---

## 2. Timeline (entry 0)

```json
{
  "v": 2,
  "req": ["anim"],
  "meta": {"title": "Intro to caching", "author": "…", "lang": "en"},
  "visual": {
    "canvas": [1920, 1080],
    "fps": 30,
    "dur": 342.5,
    "bg": "#000000",
    "scenes": [ { "t0": 0, "t1": 12.4, "layers": [ … ] } ]
  },
  "tracks":   [ { "id": 7, "type": "audio", "mime": "audio/mp4", "start": 0, "lang": "en", "default": true } ],
  "chapters": [ { "t": 0, "title": "Introduction" } ]
}
```

### 2.1 Top level

| Field | Type | Required | Meaning |
|---|---|---|---|
| `v` | int | yes | `2` |
| `req` | string[] | no | Features a decoder MUST support to play the file. A decoder that does not know one MUST refuse the file. Defined: `"anim"` (section 3.4). |
| `meta` | object | no | Free-form strings (`title`, `author`, `lang`, `description`, …). |
| `visual` | object | yes | The visual track, section 3. |
| `tracks` | object[] | no | Non-visual tracks, section 5. |
| `chapters` | object[] | no | `{ "t": seconds, "title": string }`, sorted by `t`. |

Unknown fields MUST be ignored (forward compatibility). The presentation lasts `visual.dur` seconds.

---

## 3. The visual track

### 3.1 Fields

| Field | Type | Meaning |
|---|---|---|
| `canvas` | [w, h] | Logical canvas in pixels. All layer coordinates use this space; origin top-left. |
| `fps` | number | Nominal frame rate for export and frame stepping. Players MAY draw at any rate. |
| `dur` | number | Duration in seconds. |
| `bg` | "#RRGGBB" | Colour outside scenes and under the first scene. Default `#000000`. |
| `scenes` | object[] | Sorted by `t0`, non-overlapping, each covering `[t0, t1)` in seconds. |

### 3.2 Layers

A scene holds `layers`, drawn in array order (first = bottom).

**Picture layer**

| Field | Type | Meaning |
|---|---|---|
| `a` | int | Entry id of a picture (`jpg `, `png `, `webp`). |
| `x`,`y`,`w`,`h` | number | Destination rectangle on the canvas. The picture (or its crop) is scaled to fill it. |
| `fi` | number | Fade-in duration in seconds, from the moment the layer becomes visible. Default 0. |
| `t` | [w0, w1] | Visible window, seconds relative to the scene start. Default: the whole scene. |
| `crop` | [sx, sy, sw, sh] | Source window as fractions of the picture. Default `[0, 0, 1, 1]`. |
| `crop1`,`to`,`ease` | | Animation, section 3.4. |

**Rectangle layer**

| Field | Type | Meaning |
|---|---|---|
| `r` | [x, y, w, h] | Rectangle on the canvas. |
| `c` | "#RRGGBB" | Colour. |
| `s` | number | Stroke width in pixels, drawn inside the rectangle. `0` = filled. |
| `t` | [w0, w1] | Visible window, as for pictures. |

Layers with an unknown shape (neither `a` nor `r`) MUST be ignored.

### 3.3 Drawing a frame at time t

1. Find the scene with `t0 ≤ t < t1`. If none, the frame is `bg`.
2. `el = t − t0`. A layer is active when it has no `t`, or `w0 ≤ el < w1`.
3. Opacity of an active picture layer: `min(1, (el − start) / fi)` when `fi > 0`, where `start` is `w0` or 0; else 1.
4. Base canvas: if any active layer has opacity < 1 and this is not the first scene, the base is the **last frame of the previous scene** (a cross-fade); otherwise `bg`.
5. Draw active layers in order: pictures with their alpha channel multiplied by the opacity; rectangles opaque.

Scaling filters are implementation-defined. Conformance (section 6) compares draw lists exactly and pixels within a tolerance.

### 3.4 Animation (feature `"anim"`)

A picture layer MAY carry `crop1` (source window at the end) and/or `to` (destination rectangle at the end). Progress `p` runs from 0 to 1 over the layer's window `t`, or over the whole scene:

- `p = clamp((el − w0) / (w1 − w0), 0, 1)`
- `ease: "inout"` applies smoothstep `p² (3 − 2p)`; default linear.
- `crop(p) = lerp(crop, crop1, p)`, `rect(p) = lerp([x, y, w, h], to, p)`, rect rounded to whole pixels.

Pan, zoom and Ken Burns moves are all expressed this way. A file using them MUST list `"anim"` in `req`.

### 3.5 Pictures

- Stored as complete JPEG, PNG or WebP files (lossy or lossless, with or without alpha). Decoders MUST support all three.
- One stored picture MAY be used by any number of layers, scenes and animations. Reuse is the point of the format.
- Encoders SHOULD store each picture at the size the tier needs for its largest on-screen use (including the deepest zoom), never larger than the source.

---

## 4. Tiers

The header's tier tells players what picture sizes to expect relative to the canvas:

| Tier | Stored picture scale | Typical target |
|---|---|---|
| 0 | up to 2/3 of displayed size | 720p-class screens, Android 6+ |
| 1 | up to 1× | 1080p |
| 2 | up to 2× | 4K-class |

The tier is a hint for players and tools; drawing is the same for every tier. Readers MUST accept any tier value, including ones not in this table, and draw the file the same way.

---

## 5. Non-visual tracks

Audio, subtitles and attachments are stored **unchanged, as complete standard files**, one `trak` entry per track, and described in `tracks`:

| Field | Type | Meaning |
|---|---|---|
| `id` | int | Entry id (kind `trak`). |
| `type` | string | `audio`, `subtitles` or `attachment`. |
| `mime` | string | Media type of the stored file, with codecs where useful: `audio/mp4`, `audio/mpeg`, `audio/ogg; codecs=opus`, `audio/flac`, `text/vtt`, `application/x-subrip`, `text/x-ssa`, `font/ttf`, `image/jpeg`. |
| `start` | number | Presentation time (seconds) where the track's time 0 plays. Default 0. Content after `visual.dur` is not presented. |
| `lang` | string | BCP 47 language tag. |
| `title` | string | Human-readable name ("Commentary", "English (SDH)"). |
| `default` | bool | Selected by default within its type. |
| `role` | string | Optional: `cover` for an attachment that is cover art. |

Decoders do **not** decode these tracks. They hand the bytes and `mime` to the platform's own decoders, exactly as players do for MP4 and MKV. Any number of tracks per type is allowed.

Compatibility guidance (not a restriction): for the widest playback, use AAC in MP4 (`audio/mp4`) or MP3 for audio; both play on Android 6 and in every major browser. For subtitles, WebVTT is the format browsers show natively; SubRip is common in desktop and Android players.

---

## 6. Conformance

The [`conformance/`](conformance/README.md) folder holds `.stlr` files and, per file:
- the expected timeline after parsing;
- the expected draw list at listed times (picture ids, source and destination rectangles, opacities, rectangles);
- reference frames; a conforming renderer matches them at 45 dB PSNR or better;
- files a decoder MUST reject.

## 7. Versioning

- `version` in the header changes only for incompatible container changes.
- New drawing features are added as `req` names; new track kinds need no version change.
- Decoders MUST ignore unknown JSON fields, unknown chunk types and unknown track types.
