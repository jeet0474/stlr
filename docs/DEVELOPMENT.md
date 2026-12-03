# Development record

What was built in each phase, and how it was checked. Dates are when the check ran. The Python prototype the checks compare against is kept outside this repository; it served as the reference until the Rust code replaced it.

## Prototype files (format version 1)

The prototype wrote version 1 files. The decoder still reads them, converting the timeline on the way in. Version 2 changed:

- Audio, subtitles and attachments became general `trak` entries listed in `tracks`, in any codec. Version 1 had one soundtrack (`"audio": {"a", "t"}`) and its own caption list (`"subs"`).
- Picture fields moved under `"visual"`; `bg`, `meta` and `chapters` are new.
- A fade-in is timed from when the layer becomes visible. Version 1 timed it from the scene start, which differs only for layers with both a window (`t`) and a fade (`fi`).
- The header's version byte is 2.

## Phase 1: container and timeline (2 December 2026)

- `stlr-format` reads any seekable source, writes the fast-start layout, and checks the timeline. A complete fast-start file opens even without its footer, so a file that is still downloading can be opened.
- Checked by: 12 container tests (round trip, every truncation, every single-byte change, header, footer and index errors, a zlib bomb, timeline rules, unknown fields). All 26 prototype files were read and rewritten byte for byte.

## Phase 2: draw lists, C library, Python (2 December 2026)

- `stlr-decode` L1 (stored bytes, tracks unchanged) and L2 (`frame_at`, `next_change`, `runs`). Files that need features the decoder lacks (`req`) are refused.
- The C library never lets a panic cross into C. Struct sizes are checked from both Rust and C.
- The Python package is a ctypes wrapper, so it needs no build tools.
- Checked by: all 26 prototype files gave identical frame runs (40,665 runs, 190,484 frames) and identical draw lists at every run.

## Phase 3: finished frames and MP4 export (2 December 2026)

- The renderer decodes JPEG, PNG and WebP in Rust, checks picture sizes before decoding, and resizes the way PIL does (Lanczos when shrinking, bicubic when enlarging 2× or more).
- `stlr to-mp4` draws each different frame once on all cores and pipes them to ffmpeg. Audio is copied unchanged; subtitle tracks become MP4 text tracks.
- Checked by: frames from all 26 prototype files matched the prototype at 54.7 dB or better (median 65 dB); slides, screenshots and cards were pixel-identical. The exported audio was byte-identical to the stored track.

## Phase 4: encoder (2 December 2026)

- `stlr-encode`: exact and perceptual dedup, sizing per tier including the deepest zoom, the format choice per picture, EXIF orientation, first-use order, encoding on all cores. libwebp for lossless WebP; mozjpeg in baseline mode (its trellis mode crashed on grainy 1080p pictures).
- Checked by: on all five benchmark videos the Rust encoder stored the same pictures as the prototype, of the same kinds, in the same order, with picture bytes within 0.2%.

## Phase 5: WebAssembly and the web player (2 December 2026)

- `stlr-wasm` is the decoder without picture decoders (browsers decode pictures and audio themselves), exported as plain functions. `bindings/js` embeds it into one script.
- The web player switched to it and dropped its own JavaScript decoder.
- Checked by: the web player's tests, and version 2 files from `stlr build` played with their audio and subtitles.

## Phase 6: conformance and fuzzing (2 December 2026)

- `conformance/`: 11 valid files with expected timelines, draw lists and reference frames, and 28 files that must be rejected. A separate generator writes them byte by byte from the spec, independently of the reference writer.
- Checked by: the Rust decoder and the WebAssembly decoder (163 checks) pass every file. A million damaged files ran without a crash or hang. CI runs three fuzz targets on every push.
- Bugs found and fixed: a huge duration made `runs()` run practically forever (durations are now capped at 24 hours); a huge layer ran out of memory (only the visible part is resized now); thousands of chained cross-fades could overflow the stack (now a loop).
- Android was postponed: the Android SDK, NDK and emulator are not installed.

## Web player streaming and memory limits (3 December 2026)

- The WebAssembly decoder opens from byte ranges and asks for what it is missing. The web player reads local files in slices and remote files with HTTP Range requests, and keeps pictures decoded only from 2 s behind to 10 s ahead of the playing position.
- Decoder memory limits: `Decoder::open_with`, `stlr_limits` (C API 2), `limits=` in Python.
- Checked in Edge on a 118 MB video of 120 different 1080p photos: opening over HTTP fetched 8% of the file (header, index, timeline, first pictures, the audio track); opening the local file read 64 KB; at most 7 pictures (58 MB) were decoded at once while seeking through the whole video, against 1 GB for all of them.

## Encoder in C and Python, speed, packaging (3 December 2026)

- The encoder through the C library (`stlr_builder_*`, `stlr_build_project`, C API 3) and in Python (`stlr.Builder`).
- Speed, measured on a 16-core desktop. Every output stayed the same: files byte for byte, rendered frames by a hash of all their pixels.
  - Encoder: the podcast video went from 6.1 to 0.5 s and the photo slideshow from 2.8 to 1.1 s. Lossless WebP had been tried in full on grainy pictures, taking 3 to 6 s each only to lose to JPEG; a trial on a sample of rows now skips it. Pictures are now decoded and compared once per file, on all cores.
  - Renderer, one 1080p frame: pan and zoom 50 → 12 ms, photos 234 → 20 ms, a repeated still frame 26 → 2 ms. It had copied the whole source picture every frame; it now reads only the rows it needs and splits them over the cores.
  - Web player, browser CPU while playing (share of one core), against the same video as MP4: explainer 24% (MP4 27%), photos 27% (MP4 30%), lecture 11% (MP4 20%). Before, it asked for each draw list twice per screen refresh and redrew pans 60 times a second. Seeks took 11 to 96 ms (MP4: 210 to 244 ms).
- Bug found by these runs: the web player's cross-fade canvas kept the size of the first file that faded, so a landscape video opened after a portrait one drew its fades wrong. Fixed, and the test fixtures now mix both shapes.
- Packaging prepared: crates.io metadata, a Python wheel with the library inside, the npm package, and a release workflow. Versions follow [VERSIONING.md](VERSIONING.md).

## Benchmarks re-measured with the Rust code (3 December 2026)

- Every benchmark case was rebuilt with `stlr build` and exported with `stlr to-mp4`, replacing the prototype's numbers. The method is described in [BENCHMARKS.md](BENCHMARKS.md). The results agree with the prototype's within rounding.
- A mistake in the first run was caught before publishing: two narration files with the same name ("lecture.wav" for a short demo and for the long lecture) shared one cache entry, so three long videos were measured with a few seconds of audio. The cache now keys by the whole path, and every case checks that the audio in the STLR file and in its MP4 match.
- The charts now compute every caption from the data. Claims that had no measurement behind them were removed.
