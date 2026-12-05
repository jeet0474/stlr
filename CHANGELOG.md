# Changelog

All notable changes to this project. The format follows [Keep a Changelog](https://keepachangelog.com/en/1.1.0/), and versions follow [docs/VERSIONING.md](docs/VERSIONING.md) (Semantic Versioning). The file format has its own version (2) and the C interface its own number (`STLR_API_VERSION`, 4); see that page.

## [0.1.0] - unreleased

The first release: the format, the reference decoder and encoder, and ways to use them from other software.

### Added

- File format version 2 ([SPEC.md](SPEC.md)): pictures stored once, a timeline of scenes and layers (fades, windows, pan, zoom, moves, rectangles), audio, subtitle and attachment tracks stored unchanged, chapters, fast-start layout.
- Decoder (`stlr-decode`): stored bytes (L1), per-frame draw lists (L2) and finished frames (L3); reads prototype (version 1) files; memory limits for untrusted files.
- Encoder (`stlr-encode`): exact and perceptual dedup, pictures stored at the size their largest use needs, format choice per picture (pass-through, lossless WebP or JPEG), tiers, encoding on several cores.
- `stlr` command: `build` (from a project JSON, `-v` logs each step), `info`, `frame`, `to-mp4`.
- C library (`stlr.h`, API version 4): decoder, memory limits, encoder (`stlr_builder_*`, `stlr_build_project`), thread counts.
- Python package `stlr`: `Decoder`, `Builder`, `build_project`.
- WebAssembly decoder and the npm package `stlr`, with streaming opens over HTTP Range requests and local files.
- Web player (`player/`): plays `.stlr` and ordinary video files, decodes pictures only around the playing position.
- Conformance files, a mutation test and three fuzz targets; CI on Linux, Windows and macOS; release packages.
- VLC 3.0 plugin (`integrations/vlc`, Windows): plays `.stlr` files in VLC with their audio and subtitles, and seeks.
- FFmpeg demuxer (`integrations/ffmpeg`, FFmpeg 8.1, built on Windows): `ffmpeg` and `ffprobe` built with `--enable-libstlr` open `.stlr` files, with one video frame per change and the audio and subtitle tracks passed through at their start times.
- Web player: shows the first frame as soon as its own pictures arrive, then loads the rest; keeps the pictures it has read (up to 64 MB), so a picture that comes back is not fetched again.
- `Renderer::stats()`: how many pictures were decoded and resized, to see what a cache budget costs.
- `Decoder::runs_iter()`: the runs one at a time, without keeping them; `stlr info` uses it.
- `stlr to-mp4 --profile high|main|baseline`; tracks keep their title and default flag in the MP4.
- `stlr to-mp4 --preset NAME` (x264 preset, default `medium`), `--scale WxH` (output size) and `--from S --to S` (export part of a video, drawing only those frames).
- A renderer limit on canvas size (`MAX_CANVAS_BYTES`, 256 MiB as RGB, error `TooLarge`), and `check_picture_size`.
- Thread counts everywhere work runs in parallel: `stlr build --threads N` (and `to-mp4 --threads`, now also passed to x264), `project::load_with_threads`, `Renderer::set_threads`, in the C library (API version 4) `stlr_builder_threads`, `stlr_build_project_ex` and `stlr_render_threads`, and `threads=` on the Python `Builder`, `Decoder` and `build_project`. The default is half the cores, at least 1 (`stlr_decode::default_threads()`), so builds and exports leave room for other work. STLR output is the same with any thread count; x264 makes a slightly smaller MP4 with fewer threads, at the same quality.

### Changed

- `stlr to-mp4` no longer fixes the H.264 level at 4.1: x264 picks it from the size and frame rate (4K30 needs 5.1).
- SPEC: readers ignore unknown header flag bits, the reserved byte and unknown tier values.

### Fixed

- A PNG whose palette is not whole RGB entries made the decoder panic (inside png 0.18.1, found by fuzzing); it is now refused with an error.
- A rectangle with a huge outline width (for example 5.6e89) made the renderer's edge arithmetic overflow (found by fuzzing); it now clips like any rectangle reaching past the canvas.
- Benchmark quality figures: PSNR was averaged frame by frame, so each pixel-exact frame counted as 99 dB. It is now worked out from the average error over all compared frames. STLR's photo slideshow is 42.0 dB, not 58.1 dB, and the real lectures' figure against the MP4 is 38.2 to 43.6 dB, not 42.7 to 45.7 dB; other figures moved by 0.2 dB at most. SSIM is now given next to PSNR ([docs/BENCHMARKS.md](docs/BENCHMARKS.md)).
- Python `Builder.picture` with raw pixels did not check the buffer length, so a short buffer let the C library read past its end.
- Raw pixel input skipped the decoder's size limits, and `width * height * channels` could overflow.
- Near-duplicate detection ignored pictures under 8 pixels on a side and the right and bottom edges, so different pictures could be stored as one.
- Chapters are stored sorted by time, as SPEC requires, whatever order they were added in.
- Web player: cross-fade chains deeper than 3 were drawn from the background; they now match the Rust renderer.
- WebAssembly: closed decoder handles are reused; a failed `STLR.load()` can be retried.
- VLC plugin: tracks now play at their `start` time; more than 8 tracks are no longer dropped; after `--start-time`, no audio from before the start point gets through.

[0.1.0]: https://github.com/jeet0474/stlr/releases/tag/v0.1.0
