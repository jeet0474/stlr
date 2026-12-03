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
  stlr-wasm     browsers and Node: L1 + L2 as a 245 KB WebAssembly module; bindings/js wraps it
  stlr-py       Python package (decode + encode); today: bindings/python, a ctypes wrapper over stlr-capi
  stlr-cli      `stlr build | info | frame | to-mp4`
integrations/   thin plugins for existing players (after the core is done)
conformance/    test files + expected results for any implementation; robustness tests
fuzz/           libFuzzer targets (Linux/macOS, nightly), run in CI
```

## Decoder

### Three integration levels

Hosts use as much as they need. Each level builds on the one before.

| Level | API | Host |
|---|---|---|
| **L1 Demux** | open; timeline; picture bytes by id; tracks (bytes + mime + start) | Hosts with their own image/audio decoders: Android, browsers, Apple platforms |
| **L2 Draw list** | `frame_at(t)` → ordered draw commands; `next_change(t)` → time the frame next changes | Hosts that draw with GPU or canvas; redraw only on change |
| **L3 Pixels** | `Renderer::render(t)` with pure-Rust JPEG/PNG/WebP decoders (jpeg-decoder, png, image-webp), a PIL-compatible resampler and a picture cache with a byte budget | ffmpeg, VLC, GStreamer, thumbnailers, servers |

A frame is a **base** (the background colour, or "draw the frame at time `at` first" during a cross-fade, SPEC 3.3)
plus draw commands, bottom first:

- `Picture { id, src, dst, opacity }`: `src` is the source window as fractions of the picture (0..1), so the host
  needs no picture header parsing; `dst` is in canvas pixels.
- `Rect { dst, color, stroke }`: filled when `stroke` is 0, else an outline drawn inside `dst`.

`runs()` lists the whole video as runs of identical frames on the `fps` grid, so exporters render each run once.

The decoder never decodes audio or subtitles. L1 returns those tracks as stored files with their media type.

### Rules

- **No file access of its own.** The host supplies `read_at(offset, buf)` (and optionally the total size).
  The same code then works for local files, HTTP ranges, Android content URIs and browser `fetch`.
- **Streaming.** With the fast-start flag the decoder can start after reading header + index + timeline; pictures
  are requested as their scenes approach.
- **No threads, no global state, no allocation surprises.** Memory limits are configurable (`Decoder::open_with`,
  `stlr_limits`); the picture cache in L3 has a byte budget.
- **Asynchronous hosts.** Browsers can only read asynchronously, so `stlr-wasm` opens from the byte ranges the host
  supplies and asks for missing ones (`need OFFSET LENGTH`); pictures and tracks are then read by the host from the
  index offsets. A 118 MB file opens after reading 64 KB.
- **Safety.** No `unsafe` in `stlr-format` or `stlr-decode`; every offset and size is validated (SPEC 1.5);
  continuous fuzzing of the parser and the timeline.
- **Size.** Builds with L1+L2 only (feature flags) for the smallest footprint; L3 adds the image decoders.

### C API (stlr-capi)

The header is [`crates/stlr-capi/include/stlr.h`](../crates/stlr-capi/include/stlr.h). The library builds as
`stlr.dll` / `libstlr.so` / `libstlr.dylib` and as a static library.

| Call | Level | What it does |
|---|---|---|
| `stlr_open_memory`, `stlr_open_callback` | | Open from bytes, or through the host's `read(ctx, offset, buf, len)` |
| `stlr_open_memory_ex`, `stlr_open_callback_ex` | | The same with `stlr_limits`: timeline size, entry count, render cache (API version 2) |
| `stlr_get_info`, `stlr_timeline_json` | L1 | Canvas, fps, duration, counts; the timeline JSON |
| `stlr_entry_read` | L1 | Stored bytes of a picture or track (call with `buf = NULL` for the size) |
| `stlr_get_track` | L1 | Track type, media type, language, title, start |
| `stlr_frame_at` | L2 | Base + draw commands at a time |
| `stlr_next_change` | L2 | When the frame changes next |
| `stlr_runs` | L2 | Runs of identical frames |
| `stlr_render` | L3 | The finished frame as RGBA |
| `stlr_close`, `stlr_last_error`, `stlr_error_string` | | Cleanup and messages |
| `stlr_builder_new`, `_scene`, `_picture`, `_pixels`, `_rect`, `_track`, `_chapter`, `_background` | Encoder | Describe a video (API version 3) |
| `stlr_builder_finish`, `stlr_bytes_free`, `stlr_builder_error`, `stlr_builder_free` | Encoder | Encode to bytes; messages; cleanup |
| `stlr_build_project` | Encoder | A project file to an `.stlr` file, like `stlr build` |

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
- **Speed:** pictures are analysed (decoded, hashed) in parallel ahead of time when the project lists them, and
  once per distinct file otherwise; encoding runs on all cores. A lossless trial on a sample of rows skips the
  full lossless WebP attempt for photos and grain, where it cannot win. `stlr build -v` logs each step.

Tracks are added as given (`add_track(bytes, mime, start, lang, …)`), never re-encoded. Converting audio to
something else is the job of the caller or the CLI (which uses ffmpeg when asked).

### Ways in

| Host | Interface |
|---|---|
| Rust | `stlr_encode::Builder` (`picture`, `layer`, `rect`, `scene`, `add_track`, `chapter`, `write`) |
| Any language | the same through `stlr-capi` (`stlr_builder_*`, `stlr_build_project`) |
| Python | `stlr.Builder`, `stlr.build_project` (through the C library) |
| Node, browsers | `stlr build` (encoding is not in `stlr-wasm`) |
| Editors, generators, no code | a documented **project JSON** (pictures by path, scenes, layers, tracks) → `stlr build project.json out.stlr` |
| Anything that only plays MP4 | `stlr to-mp4` (renders through L3 and pipes frames to ffmpeg; tracks are copied unchanged) |

Image encoding uses mature libraries (libwebp, mozjpeg in baseline mode) in the encoder only; the decoder stays pure
Rust. The project JSON format is in [PROJECT.md](PROJECT.md).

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
