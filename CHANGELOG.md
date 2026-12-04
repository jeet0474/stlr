# Changelog

All notable changes to this project. The format follows [Keep a Changelog](https://keepachangelog.com/en/1.1.0/), and versions follow [docs/VERSIONING.md](docs/VERSIONING.md) (Semantic Versioning). The file format has its own version (2) and the C interface its own number (`STLR_API_VERSION`, 3); see that page.

## [0.1.0] - unreleased

The first release: the format, the reference decoder and encoder, and ways to use them from other software.

### Added

- File format version 2 ([SPEC.md](SPEC.md)): pictures stored once, a timeline of scenes and layers (fades, windows, pan, zoom, moves, rectangles), audio, subtitle and attachment tracks stored unchanged, chapters, fast-start layout.
- Decoder (`stlr-decode`): stored bytes (L1), per-frame draw lists (L2) and finished frames (L3); reads prototype (version 1) files; memory limits for untrusted files.
- Encoder (`stlr-encode`): exact and perceptual dedup, pictures stored at the size their largest use needs, format choice per picture (pass-through, lossless WebP or JPEG), tiers, encoding on all cores.
- `stlr` command: `build` (from a project JSON, `-v` logs each step), `info`, `frame`, `to-mp4`.
- C library (`stlr.h`, API version 3): decoder, memory limits, encoder (`stlr_builder_*`, `stlr_build_project`).
- Python package `stlr`: `Decoder`, `Builder`, `build_project`.
- WebAssembly decoder and the npm package `stlr`, with streaming opens over HTTP Range requests and local files.
- Web player (`player/`): plays `.stlr` and ordinary video files, decodes pictures only around the playing position.
- Conformance files, a mutation test and three fuzz targets; CI on Linux, Windows and macOS; release packages.
- VLC 3.0 plugin (`integrations/vlc`, Windows): plays `.stlr` files in VLC with their audio and subtitles, and seeks.
- Web player: shows the first frame as soon as its own pictures arrive, then loads the rest; keeps the pictures it has read (up to 64 MB), so a picture that comes back is not fetched again.
- `Renderer::stats()`: how many pictures were decoded and resized, to see what a cache budget costs.

### Fixed

- A PNG whose palette is not whole RGB entries made the decoder panic (inside png 0.18.1, found by fuzzing); it is now refused with an error.

[0.1.0]: https://github.com/jeet0474/stlr/releases/tag/v0.1.0
