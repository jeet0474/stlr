# Architecture

STLR ships as libraries, not as an app. Video players use the **decoder**, and editors and generators use the **encoder**. The two are separate crates, so a player never carries encoder code.

Only the pictures are handled in a new way ([SPEC.md](../SPEC.md)). Audio, subtitles and attachments are ordinary container tracks: stored unchanged and handed to the host's own decoders.

## Why Rust with a C interface

- The decoder reads files from anywhere, so it must not have memory bugs. Image and media parsers written in C have a long record of them; libwebp's CVE-2023-4863 is a recent example. The parser and decoder crates forbid `unsafe`.
- One codebase builds for desktop, Android, iOS and WebAssembly.
- A plain C interface lets C, C++, Swift, C#, Go, Python and media frameworks call it.

## What is in the repository

```
crates/
  stlr-format   reads, writes and checks the container and the timeline     no unsafe code
  stlr-decode   the decoder, levels L1 to L3 below                           no unsafe code
  stlr-encode   the encoder                                                  uses libwebp and mozjpeg
  stlr-capi     the C library (stlr.h): decoder and encoder
  stlr-wasm     the decoder (L1 + L2) as a 249 KB WebAssembly module
  stlr-cli      the stlr command: build, info, frame, to-mp4
bindings/js     the WebAssembly module wrapped for browsers and Node (npm package "stlr")
bindings/python the Python package "stlr", over the C library
player/         a web page that plays STLR and ordinary video files
conformance/    test files with expected results, for any implementation; damaged-file tests
fuzz/           fuzz targets for the container, the timeline and the picture decoders
```

## Decoder

### Three levels

A host uses as much as it needs. Each level builds on the one before.

| Level | What it gives | Suits |
|---|---|---|
| **L1: stored data** | The timeline, each picture's file bytes, each track's bytes with its media type and start time | Hosts with their own image and audio decoders: Android, browsers, Apple platforms |
| **L2: draw list** | `frame_at(t)`: what to draw at time t, in order; `next_change(t)`: when that changes | Hosts that draw with a GPU or a canvas and redraw only on change |
| **L3: pixels** | `Renderer::render(t)`: the finished frame, using JPEG, PNG and WebP decoders written in Rust | ffmpeg, VLC, GStreamer, thumbnailers, servers |

A frame is a **base** plus draw commands, bottom first. The base is the background colour, or, during a cross-fade, "draw the frame at time `at` first" (SPEC 3.3). The commands are:

- `Picture { id, src, dst, opacity }`: `src` is the part of the picture to draw, as fractions (0 to 1) of its width and height, so the host does not need to know the picture's size. `dst` is in canvas pixels.
- `Rect { dst, color, stroke }`: filled when `stroke` is 0, otherwise an outline drawn inside `dst`.

`runs()` lists the whole video as runs of identical frames, so an exporter draws each different frame only once.

The decoder never decodes audio or subtitles. L1 returns those tracks as the files they were stored as.

### Rules the decoder follows

- **It never opens files itself.** The host supplies a function that reads bytes at an offset. The same code then reads local files, HTTP ranges, Android content URIs and browser blobs.
- **It can start before the whole file is there.** In the fast-start layout, opening reads only the header, index and timeline. The host then fetches each picture before its scene; the web player starts a 118 MB file after reading 64 KB.
- **Memory is bounded.** Limits on timeline size and entry count can be set (`Decoder::open_with`, `stlr_limits`). The L3 picture cache has a byte budget.
- **Threads only where they pay.** L1 and L2 use no threads. L3 spreads the resizing of each frame over the CPU cores; `Renderer::set_threads(1)` turns that off.
- **Damaged files fail cleanly.** Every offset and size is checked against the file (SPEC 1.5). The conformance tests feed thousands of damaged files through every entry point, and CI fuzzes the parser, the timeline and the picture decoders on every push and for 30 minutes each night.
- **Small builds are possible.** Without the `render` feature, the decoder has L1 and L2 only and no image decoders.

### Async hosts (browsers)

Browsers read files asynchronously. So `stlr-wasm` opens from the byte ranges the host has given it, and when it needs more it answers `need OFFSET LENGTH`. The host fetches that range and tries again. Pictures and tracks are then read by the host directly, using the offsets in the index.

### C library (stlr-capi)

The header is [`crates/stlr-capi/include/stlr.h`](../crates/stlr-capi/include/stlr.h). The library builds as `stlr.dll`, `libstlr.so` or `libstlr.dylib`, and as a static library.

| Call | Level | What it does |
|---|---|---|
| `stlr_open_memory`, `stlr_open_callback` | | Open from bytes, or through the host's `read(ctx, offset, buf, len)` |
| `stlr_open_memory_ex`, `stlr_open_callback_ex` | | The same with `stlr_limits` (API 2) |
| `stlr_get_info`, `stlr_timeline_json` | L1 | Canvas, fps, duration and counts; the timeline as JSON |
| `stlr_entry_read` | L1 | The stored bytes of a picture or track (pass `buf = NULL` to get the size) |
| `stlr_get_track` | L1 | Track type, media type, language, title, start |
| `stlr_frame_at` | L2 | The base and draw commands at a time |
| `stlr_next_change` | L2 | When the frame changes next |
| `stlr_runs` | L2 | Runs of identical frames |
| `stlr_render` | L3 | The finished frame as RGBA |
| `stlr_close`, `stlr_last_error`, `stlr_error_string` | | Cleanup and error messages |
| `stlr_builder_new`, `_scene`, `_picture`, `_pixels`, `_rect`, `_track`, `_chapter`, `_background` | Encoder | Describe a video (API 3) |
| `stlr_builder_finish`, `stlr_bytes_free`, `stlr_builder_error`, `stlr_builder_free` | Encoder | Encode it to bytes; messages; cleanup |
| `stlr_build_project` | Encoder | Turn a project file into an `.stlr` file, like `stlr build` |

Handles are opaque, structs are plain, and every call returns an error code. Calls and structs are only ever added, never changed; `stlr_api_version()` says which are there ([VERSIONING.md](VERSIONING.md)).

## Encoder

All the encoder's work is on the pictures:

- **Each picture once.** Pictures are matched by their pixels, and also by a perceptual check (a 64-bit image hash to find candidates, then a block-by-block pixel comparison). The same picture saved as PNG and as JPEG is stored once; a picture with one changed label is kept.
- **The size it is shown at.** Each picture is stored at the size its largest use needs for the tier, including the deepest zoom, and never enlarged.
- **A format per picture.** JPEG and WebP files that need no resizing are copied unchanged. Other pictures become lossless WebP when that is at most 1.5 times the size of a JPEG, otherwise JPEG at quality 90. Pictures with transparency, and pictures marked lossless, stay lossless.
- **Fast-start order.** Pictures are written in the order they are first shown, after the index and timeline.
- **Speed.** Pictures are decoded and compared once per file, and encoded, on several threads: half the cores unless `--threads`, `stlr_builder_threads` or `threads=` in Python says otherwise. Photos skip the lossless WebP attempt when a sample of rows shows it cannot win. `stlr build -v` logs what each step costs.

Tracks are stored exactly as given (`add_track(track, bytes)`); the encoder never re-encodes audio. Convert audio before adding it if you need a different codec.

### Ways to make a file

| From | Use |
|---|---|
| Rust | `stlr_encode::Builder`: `layer`, `rect`, `scene`, `add_track`, `chapter`, then `write_file` or `to_bytes` |
| C and other languages | `stlr_builder_*` and `stlr_build_project` in the C library |
| Python | `stlr.Builder`, `stlr.build_project` |
| Editors, scripts, no code | A [project JSON](PROJECT.md) and `stlr build project.json out.stlr` |

Browsers and Node can play files but not make them; the WebAssembly build has no encoder.

## Integrations

| Host | Status |
|---|---|
| Web pages | Done: the npm package and the [web player](../player/README.md) |
| Any app that plays MP4 | Done: `stlr to-mp4` exports the same frames with the same audio |
| FFmpeg (and through it mpv, ffplay, OBS, Kodi, HandBrake) | Done for FFmpeg 8.1, built on Windows: a [demuxer](../integrations/ffmpeg/README.md) over the C library, built into FFmpeg with `--enable-libstlr`. Not yet part of FFmpeg itself, so other programs need an FFmpeg built this way |
| Android Media3 / ExoPlayer | Planned: an extension over a JNI build |
| VLC 3.0 | Done on Windows: a [demuxer plugin](../integrations/vlc/README.md) over the C library; play, seek, audio and captions |
| GStreamer | Planned: a plugin over the C library |
| Apple platforms | Planned: a Swift package that draws into a view |

## Licence

All code is MIT licensed ([LICENSE](../LICENSE)). Anyone may implement the format, with no royalties.
