# Architecture

STLR is a **library**, not an app. Video players embed the **decoder**; editors and generators embed the **encoder**.
The two ship separately so a player never carries encoder code.

Only the visual track is new (see `../SPEC.md`). Audio, subtitles and attachments are plain container tracks:
stored unchanged, handed to the host's own decoders.

## Language

Rust for the core, exposed through a stable C interface. Reasons, in short:

- The decoder parses untrusted files; memory safety removes the bug class behind most media-library exploits
  (for example libwebp CVE-2023-4863).
- Speed is in the same range as C (Rust ports of dav1d and libpng are within a few percent).
- One codebase builds for Android (NDK, API 23+), iOS, desktop, and WebAssembly, and exposes a plain C ABI.
- Used this way already: Chromium's PNG decoder, Android's AVIF parser (CrabbyAvif), Firefox's mobile components.

## Crates

```
crates/
  stlr-format   container read/write, timeline types, validation        no unsafe; deps: miniz_oxide (zlib), serde_json
  stlr-decode   the decoder (levels L1-L3 below)                          depends on stlr-format
  stlr-encode   the encoder                                               depends on stlr-format
  stlr-capi     C interface, stlr.h, pkg-config file                      C, C++, Swift, C#, Go, ffmpeg, VLC, GStreamer
  stlr-jni      Android library (AAR) with a Kotlin API, minSdk 23
  stlr-wasm     browsers and Node
  stlr-py       Python package (decode + encode)
  stlr-cli      `stlr build | info | verify | to-mp4 | extract`
integrations/   thin plugins for existing players (after the core is done)
conformance/    test files + expected results for any implementation
```

## Decoder

### Three integration levels

Hosts use as much as they need. Each level builds on the one before.

| Level | API | Host |
|---|---|---|
| **L1 Demux** | open; timeline; picture bytes by id; tracks (bytes + mime + start) | Hosts with their own image/audio decoders: Android, browsers, Apple platforms |
| **L2 Draw list** | `frame_at(t)` → ordered draw commands; `next_change(t)` → time the frame next changes | Hosts that draw with GPU or canvas; redraw only on change |
| **L3 Pixels** | `render(t, rgba_buffer)` with built-in pure-Rust JPEG/PNG/WebP decoders and a picture cache | ffmpeg, VLC, GStreamer, thumbnailers, servers |

A draw command is one of:
`Picture { id, src: [x,y,w,h] in picture px, dst: [x,y,w,h] in canvas px, opacity }`,
`Rect { dst, color, stroke }`, or `PreviousSceneFrame` (the cross-fade base, SPEC 3.3).

The decoder never decodes audio or subtitles. L1 returns those tracks as stored files with their media type.

### Rules

- **No file access of its own.** The host supplies `read_at(offset, buf)` (and optionally the total size).
  The same code then works for local files, HTTP ranges, Android content URIs and browser `fetch`.
- **Streaming.** With the fast-start flag the decoder can start after reading header + index + timeline; pictures
  are requested as their scenes approach.
- **No threads, no global state, no allocation surprises.** Memory limits are configurable; the picture cache in L3
  has a byte budget.
- **Safety.** No `unsafe` in `stlr-format` or `stlr-decode`; every offset and size is validated (SPEC 1.5);
  continuous fuzzing of the parser and the timeline.
- **Size.** Builds with L1+L2 only (feature flags) for the smallest footprint; L3 adds the image decoders.

### C API sketch (stlr-capi)

```c
typedef struct stlr_decoder stlr_decoder;
typedef int64_t (*stlr_read_fn)(void *ctx, uint64_t offset, uint8_t *buf, size_t len);

stlr_decoder *stlr_open(stlr_read_fn read, void *ctx, uint64_t size, stlr_error *err);
const char   *stlr_timeline_json(stlr_decoder *d);                 /* L1 */
int           stlr_picture(stlr_decoder *d, uint32_t id, const uint8_t **data, size_t *len, char kind[5]);
size_t        stlr_track_count(stlr_decoder *d);
int           stlr_track(stlr_decoder *d, size_t i, stlr_track_info *info, const uint8_t **data, size_t *len);
size_t        stlr_frame_at(stlr_decoder *d, double t, stlr_draw *out, size_t cap);   /* L2 */
double        stlr_next_change(stlr_decoder *d, double t);
int           stlr_render(stlr_decoder *d, double t, uint8_t *rgba, uint32_t stride); /* L3 */
void          stlr_close(stlr_decoder *d);
uint32_t      stlr_version(void);
```

Opaque handles, plain structs, explicit error codes: stable across releases (semantic versioning).

## Encoder

The encoder does the work that makes files small, all of it on the visual side:

- **Dedup:** exact (pixel hash) and perceptual (dHash candidates confirmed by a block-wise pixel check), so the same
  picture saved as PNG and JPEG is stored once, while a picture with one changed label is kept.
- **Sizing:** each picture is stored at the size the tier needs for its largest use, including the deepest zoom,
  never upscaled.
- **Storage choice:** JPEG and WebP inputs pass through unchanged; other inputs become lossless WebP when that costs
  at most 1.5× a JPEG, else JPEG. Alpha and "keep exact" pictures stay lossless.
- **Order:** entries are written in first-use order behind the index (fast start).

Tracks are added as given (`add_track(bytes, mime, start, lang, …)`), never re-encoded. Converting audio to
something else is the job of the caller or the CLI (which uses ffmpeg when asked).

### Ways in

| Host | Interface |
|---|---|
| Rust | `stlr_encode::Builder` (`picture`, `layer`, `rect`, `scene`, `add_track`, `chapter`, `write`) |
| Any language | the same through `stlr-capi` |
| Python, Node | `stlr-py`, `stlr-wasm` |
| Editors, generators, no code | a documented **project JSON** (pictures by path, scenes, layers, tracks) → `stlr build project.json out.stlr` |
| Anything that only plays MP4 | `stlr to-mp4` (renders through L3 and pipes frames to ffmpeg; tracks are copied unchanged) |

Image encoding uses mature libraries (libwebp, mozjpeg) in the encoder only; the decoder stays pure Rust.

## Integrations (after the core)

Thin layers over the C API, in order of reach:

1. **ffmpeg** (`--enable-libstlr`, the pattern ffmpeg uses for libdav1d): mpv, ffplay, OBS, Kodi, HandBrake and many
   Android players.
2. **Android Media3 / ExoPlayer** extension: custom extractor + renderer.
3. **GStreamer** plugin (Rust).
4. **VLC** module.
5. **Web**: WebAssembly + a `<stlr-video>` element.
6. **Apple**: Swift package rendering into a view or layer (AVFoundation does not take custom containers).

Every host can also fall back to `stlr to-mp4`.

## Licence

MIT for all code (see `LICENSE`). The format is free to implement, with no royalties.
