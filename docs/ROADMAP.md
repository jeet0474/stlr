# Roadmap

The Python prototype (kept outside this repository) is the test oracle until the Rust core replaces it.

| Phase | Work | Done when | Status |
|---|---|---|---|
| 0 | Spec (`SPEC.md`), architecture, roadmap | Spec reviewed | **done** (draft) |
| 1 | `stlr-format`: container read/write, timeline types, validation | Round-trips prototype files; rejects every damaged file the prototype rejects | **done** |
| 2 | `stlr-decode` L1 + L2, `stlr-capi`, `stlr-py` | Prototype tests pass against the Rust core; draw lists and frame runs match | **done** |
| 3 | `stlr-decode` L3 (pure-Rust JPEG/PNG/WebP), `stlr to-mp4` | Frames match the prototype at 45 dB PSNR or better | **done** |
| 4 | `stlr-encode`, project JSON, `stlr build` | Same pictures stored as the prototype; benchmark sizes reproduce | **done** |
| 5 | `stlr-wasm`, web player switched to it | Web player test suite passes | **done** |
| 6 | `stlr-jni` (Android, API 23), `conformance/`, fuzzing in CI | Plays on an Android 6 emulator; fuzzers run clean | conformance and fuzzing **done**; Android postponed |
| 7 | Integrations, ffmpeg first | `ffplay file.stlr` plays | |

## Differences from the prototype (format version 1 → 2)

- Audio, subtitles and attachments become generic `trak` entries described in `tracks`, stored unchanged in any codec.
  The prototype kept one soundtrack (`"audio": {"a", "t"}`) and its own caption list (`"subs"`).
- Visual fields move under `"visual"`; `bg`, `meta` and `chapters` are new.
- Fade-in is measured from when a layer becomes visible (the prototype measured from the scene start; they differ
  only for layers that have both a window `t` and a fade `fi`).
- Header version byte is 2.

## Not planned

- A player app. STLR ships as libraries and plugins for existing players.
- Audio or subtitle processing beyond storing and returning tracks.

## Phase 1 notes

- `crates/stlr-format`: `Reader` (any `Read + Seek`, or a host `Source`), `Writer` (fast-start layout), typed `Timeline`
  with validation, version 1 files converted on read (`Timeline::legacy` keeps their inline captions).
- Tests: `cargo test`. 12 container tests: round trip, layout, every truncation, every single-byte corruption
  (no panics), header/footer/index errors, zlib bomb, timeline rules, unknown fields and layers.
- Prototype cross-check: `STLR_PROTO_DIR=<folder> cargo test --test prototype` opens every prototype `.stlr` file
  and rewrites it byte for byte (26 files on 2026-12-02).
- A complete fast-start file opens even without its footer, so players can open files that are still downloading.
- Inspect a file: `cargo run -p stlr-format --example info -- FILE.stlr`.

## Phase 2 notes

- `crates/stlr-decode`: L1 (picture bytes, tracks returned unchanged) and L2 (`frame_at`, `next_change`, `runs`).
  Refuses files whose `req` lists unknown features. Version 1 files keep the prototype's fade timing.
- `crates/stlr-capi`: C interface, header `include/stlr.h`; panics never cross into C; struct sizes are checked
  on both sides (`tests/abi.rs`, `tests/c/smoke.c`).
- `bindings/python`: ctypes wrapper over the C interface (no build tools needed). A pyo3 wheel can replace it for
  packaging later; the Python API stays the same.
- Tests: `cargo test` (24 tests), `python bindings/python/test_stlr.py` (writes a file by hand from SPEC.md and reads
  it back through C), C smoke test (see the comment in `tests/c/smoke.c`).
- Prototype cross-check (outside the repository): all 26 prototype files give identical frame runs (40,665 runs,
  190,484 frames) and identical draw lists at every run.

## Phase 3 notes

- `stlr-decode` feature `render` (on by default): `Renderer` decodes pictures (jpeg-decoder, png, image-webp; sizes
  checked before decoding), resamples like PIL (Lanczos when shrinking, bicubic when enlarging 2x or more, fractional
  source windows, premultiplied alpha) and composites per SPEC 3.3. Static resized pictures and the cross-fade base are
  cached within a byte budget.
- `stlr_render` in the C interface, `Decoder.render()` in Python.
- `stlr-cli`: `info`, `frame` (PNG), `to-mp4` (frames drawn on all cores and piped to ffmpeg; audio copied unchanged;
  subtitle tracks and prototype captions become MP4 text tracks with ISO 639-2 languages).
- Tests: 7 renderer tests (every picture kind, size limits, rects, exact paste, fades over the previous scene, crops,
  downscaling identical to PIL, alpha), Python render checks.
- Prototype cross-check (outside the repository): frames from all 26 prototype files, worst 54.7 dB, median 65 dB;
  slides, screenshots and cards are pixel-identical. MP4 export: audio byte-identical to the stored track; a 3.3-minute
  animated 1080p explainer exports in 71 s on 16 threads (5,937 distinct frames).

## Phase 4 notes

- `stlr-encode`: `Builder` (`picture`, `layer`, `rect`, `scene`, `add_track`, `chapter`, `write_file`). Exact dedup on
  decoded pixels, perceptual dedup (dHash + 8x8 block check), tier sizing including the deepest zoom, JPEG/WebP
  pass-through, lossless WebP vs JPEG choice, EXIF orientation applied, first-use order, pictures encoded on all cores.
- Encoders: libwebp (lossless) and mozjpeg in baseline mode, which gives the same bytes as libjpeg-turbo. mozjpeg's
  trellis mode crashed on grainy 1080p pictures, so it is off.
- Project JSON ([PROJECT.md](PROJECT.md)) and `stlr build`.
- Tests: 7 encoder tests (storage choice, sizing per tier and zoom, dedup, timeline and tracks, project JSON).
- Prototype cross-check (outside the repository) on all five benchmark videos: the same pictures, the same kinds and
  the same order; picture bytes within 0.2%; frames identical (photos 46 dB, from re-encoding downscaled photos).
- Not yet: the encoder in the C interface and Python binding (they use the project JSON and CLI for now).

## Phase 5 notes

- `stlr-wasm`: the decoder without the picture decoders (browsers decode JPEG, PNG, WebP and audio themselves), as
  plain exported functions with no wasm-bindgen: open, info (timeline, entries, prototype captions), entry bytes,
  draw list, next change. The module is 245 KB with `--profile wasm`.
- `bindings/js`: `stlr-decoder.js` (the `STLR.Decoder` wrapper) and `build.js`, which embeds the module into one
  script, `dist/stlr.js`.
- The reference web player now uses it for reading, timing and draw lists. Its own JavaScript decoder (container
  parser, scene rules, fades) is gone; it keeps canvas drawing, Web Audio playback and captions, now also from WebVTT
  and SubRip tracks.
- Tests: the native export test; the web player suite (27 checks on prototype files) passes; version 2 files from
  `stlr build` play with their audio and WebVTT tracks.

## Phase 6 notes

- `conformance/`: 11 valid files (backgrounds, rectangles and windows, every picture kind with alpha and crops,
  fades and cross-fades, chains of cross-fades, pan, zoom and easing, a layer far larger than the canvas, tracks and
  chapters, unknown fields, layers, tracks and chunks, the footer layout, a version 1 file), each with its expected
  timeline, runs, draw lists and reference frames; 28 files that must be rejected, from short files and index damage
  to zlib bombs and pictures too large to decode. Built by a generator that writes containers byte by byte from
  SPEC 1, independently of the reference writer.
- Checked against: the Rust decoder (`cargo test`) and the WebAssembly decoder (`bindings/js/conformance.js`,
  163 checks).
- Robustness: a mutation test on stable Rust (a million damaged files ran clean; about 168,000 still opened and were
  drawn) and libFuzzer targets `open`, `timeline` and `picture` in `fuzz/`. GitHub Actions runs them for 5 minutes on
  every push and 30 minutes nightly; libFuzzer does not build on Windows/MinGW, so they have not run locally.
- Fixed while writing them: durations are capped at 24 hours (a huge `dur` made `runs()` loop practically forever);
  the renderer resamples only the part of a layer that lands on the canvas (a huge layer ran out of memory; pixels
  are unchanged); cross-fade chains are followed in a loop instead of by recursion (thousands of fading scenes
  could overflow the stack).
- CI (`.github/workflows/ci.yml`): format, lint, tests on Linux, Windows and macOS, the Python binding, the C smoke
  test, the WebAssembly build with its conformance check, and the fuzzers.
- Android (`stlr-jni`) is postponed: it needs the Android SDK, NDK and an emulator, which are not installed.
