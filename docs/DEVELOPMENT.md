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

## Quality figures corrected, demos on the Rust encoder (5 December 2026)

- PSNR over several frames was the mean of each frame's PSNR, with a pixel-exact frame counted as 99 dB. In the photo slideshow 3 of the 10 compared frames are exact and the other 7 are 39 to 42 dB, which gave 58.1 dB. All benchmarks now work it out from the mean error over the frames (42.0 dB for the photos). Every size stayed the same; only STLR's photo slideshow and the real lectures changed by more than 0.2 dB. SSIM is reported next to PSNR.
- The six short demos are now built with `stlr build` from project JSON files with relative paths, and exported with `stlr to-mp4`; they no longer use the prototype. Two of them ignored the narration's timing: the product ad now cuts inside each spoken line and ends on one card, and the pacing video's last cut lasts until the voice ends, where the last words used to run on after the last picture.
- `stlr build --threads N` and, in the C library (API version 4), `stlr_builder_threads` and `stlr_build_project_ex`. Checked by: the photo slideshow and the lecture built on 1, 3 and all 16 threads gave byte-identical files (photos 4.4 s on 1 thread, 0.8 s on all); a Rust test each for the encoder and the C library; the C smoke test compiled with `-Wall -Werror` and calls the new function.
- Everything that runs on several cores now uses half of them by default (`stlr_decode::default_threads()`, at least 1), and every place can be set: `to-mp4 --threads` (now also given to x264), `Renderer::set_threads`, `stlr_render_threads`, and `threads=` in Python. Checked by: the photos built on 8 and 10 threads gave the same file; Python `build_project` and `Decoder` with `threads=10` matched the default. x264's output depends on its thread count: the 12-second explainer demo is 1,351 KB on 8 threads, 1,411 KB on 10 and 1,546 KB on 16, all at 41.4 dB. The benchmarks use the default, 8 threads.
- The old "Make STLR" times (1.8 to 9.8 s) included converting the narration to AAC, which the benchmark script now keeps from the first run. `stlr build` alone takes 0.03 to 1.25 s for the five videos (median of 3 runs) and 3.2 s for the 30-minute lecture, with byte-identical files on every run.
- `to-mp4 --preset`, `--scale WxH` and `--from S --to S`. `--from` draws only the frames from that point on. The audio is cut with an input seek and stays in sync (cross-correlation against the full export: 0 ms lag). ffmpeg cannot cut subtitles the same way: an input seek and a negative `-itsoffset` both move the whole subtitle track so its first cue starts at 0, which put the captions up to 0.9 s late. `to-mp4` therefore moves the cue times in the WebVTT or SRT text itself, dropping cues that end before `--from`. Checked on the lecture demo from 3 to 8 s: video 5.0 s, captions at 0 to 2.029 s and 2.479 to 5.073 s as in the full export, a frame at 1.5 s matching the STLR frame at 4.5 s (43.7 dB, the H.264 loss), and a unit test for the cue shift and the size check.

## VLC plugin, newer codecs, slow connections (4 December 2026)

- VLC plugin (`integrations/vlc`), checked with VLC 3.0.24 on Windows 11: VLC chose the plugin for every file, and the first picture it displayed after opening or seeking was pixel for pixel the frame `stlr_render` draws (24 of 24 cases, 8 files run in parallel). In a full play of a 12-second zoom, all pictures VLC displayed were exact frames, in order. Bugs found on the way: a buffer freed across two C runtimes (the plugin's and VLC's), and stored-track blocks from before a seek point after seeking.
- HEVC and AV1 (`experiments/bench_codecs.py`): see [BENCHMARKS.md, section 9](BENCHMARKS.md#9-against-hevc-and-av1).
- Slow connections (`player/tests/first_frame.py`): the web player waited for the first frame's pictures, the next 10 seconds of pictures and the whole audio track before showing anything (12 to 35 seconds on 3G). It now shows the first frame as soon as its own pictures arrive and loads the rest after; playback waits for the audio. See [BENCHMARKS.md, section 10](BENCHMARKS.md#10-starting-over-a-slow-connection).
- Other formats for timed pictures ([BENCHMARKS.md, section 12](BENCHMARKS.md#12-other-formats-for-timed-pictures)): a ZIP of the originals, animated WebP, AVIF sequences and VP9 (`experiments/bench_formats.py`). FFmpeg cannot decode animated WebP, so its frames are read with Pillow. An AVIF sequence file also holds a still image as its first stream, which FFmpeg decodes by default; the first run measured that still (15 to 23 dB) until the sequence stream was selected.
- FFmpeg demuxer (`integrations/ffmpeg`): built into FFmpeg n8.1.4 in MSYS2 UCRT64, statically, with x264. 49 of 49 checks passed (`test_ffmpeg.py`, 9 files): ffprobe details, exact frames after `-ss` from three points, exact frames in a lossless conversion, audio and subtitle start times. Two things the test first got wrong, not the demuxer: `-ss` counts from the file's start time, which AAC's priming packet puts a few hundredths of a second before 0, and FFmpeg returns the first frame starting at or after that point. `ffmpeg -i lecture.stlr -c:v libx264` gave the same size as `stlr to-mp4 --vfr` (5.28 MB). Over HTTP, ffprobe and a seek worked.
- An outside code review (static, not run) was checked line by line against the code. Fixed with a regression test each, every test shown failing on the old code where it could be run: raw pixel length and size checks (Python and encoder), near-duplicate comparison of small pictures and edges, chapter order, the player's fade chains deeper than 3 (`player/tests/fixtures/fades.stlr`, 9 deep), VLC track start times. Also: a canvas size limit in the renderer, `runs_iter`, reused WebAssembly handles, a retryable `STLR.load()`, the MP4 export's H.264 level and track metadata, and SPEC rules for unknown header bits. Left for later, in [ROADMAP.md](ROADMAP.md): audio streaming in the web player, track choice, quality-aware near-duplicates, more CI and broader benchmarks.
- Real lectures: three MIT OpenCourseWare segments (RES.6-012, CC BY-NC-SA) rebuilt from their MP4s, see [BENCHMARKS.md, section 11](BENCHMARKS.md#11-real-lectures). The downloads stay outside the repository.
- The browser decoder's output buffer is now per thread, so its native tests run in parallel without a lock.
- Pictures that come back (`player/tests/reuse_cost.py`, playing each file through at 1-second steps over HTTP): the web player fetched a picture again whenever it returned after more than about 20 seconds. The tutorial's 10 screenshots were decoded 36 times and its file read as 4.12 MB in 30 requests (the file is 3.61 MB). The player now keeps the compressed bytes it has read (up to 64 MB, the picture used furthest in the future dropped first): 3.64 MB in 12 requests, with no more memory. Keeping the decoded pictures as well was tried and removed: it saved 26 decodes of a few milliseconds each but raised the most decoded memory held at once from 25 MB to 83 MB. The Rust renderer was measured the same way (`cache_bench` in `crates/stlr-decode/tests/render.rs`) and decodes each picture once even with a 64 MiB budget, so it was left as it is.
