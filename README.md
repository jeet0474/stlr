# STLR

**A video format for image-based video: every picture is stored once, and a small timeline says when and where to draw it.**

Lectures, tutorials, explainers, slideshows and podcasts with artwork are mostly still pictures. MP4 re-encodes those
pictures over and over, at every cut and every frame of a pan or zoom. STLR stores each picture once and describes the
motion, so the visual part of the file gets much smaller while looking as good or better.
Audio and subtitles are stored exactly as in MP4 or MKV.

![The same video as STLR and as MP4](docs/images/1_same_video_stlr_vs_mp4.png)

## Results at a glance

Same frames, same audio in both files. Measured with the prototype encoder ([details](docs/BENCHMARKS.md)).

| Video | STLR | Best-tuned MP4 | Picture data |
|---|---|---|---|
| Explainer, 3.3 min, diagrams with zoom/pan | **2.5 MB** | 20.0 MB | 31× smaller |
| Recorded lecture, 5.7 min, 20 slides | **3.7 MB** | 5.3 MB | 5.8× smaller |
| Software tutorial, 5.7 min, 10 screenshots | **3.6 MB** | 4.8 MB | 5.6× smaller |
| Photo slideshow, 2.9 min, 18 photos | **30.6 MB** | 58.1 MB | 1.9× smaller |
| Video podcast, 10.7 min, cover + chapters | **7.0 MB** | 7.5 MB | 1.6× smaller |

STLR's pictures are pixel-identical to the source for slides, screenshots and diagrams, and closer to the source
than MP4 for photos.

## Status

In development. The Rust decoder (draw lists, finished frames, C interface, Python binding, WebAssembly for
browsers) and encoder (`stlr build` from a [project JSON](docs/PROJECT.md), or from code in Rust, C and Python) are done, plus `stlr to-mp4` and a [web player](player/README.md) that plays STLR and ordinary video files. See [Usage](docs/USAGE.md) to build and try it.
Build and test with `cargo test` (Rust 1.75 or newer).

| Document | What it covers |
|---|---|
| [Usage](docs/USAGE.md) | Build, command line, Rust, C and Python examples |
| [Web player](player/README.md) | A ready-to-use player page for `.stlr` and other video files |
| [Project JSON](docs/PROJECT.md) | Describe a video by picture paths and build it with `stlr build` |
| [How it works](docs/HOW-IT-WORKS.md) | The idea, what a file contains, how a player draws a frame |
| [Benchmarks](docs/BENCHMARKS.md) | All measurements with charts, method, where STLR wins and where it does not |
| [Use cases](docs/USE-CASES.md) | Which videos fit, which do not |
| [Versioning](docs/VERSIONING.md), [Changelog](CHANGELOG.md) | How versions are numbered, what changed in each release |
| [Architecture](docs/ARCHITECTURE.md) | Rust core, decoder levels, encoder, C API, integrations |
| [Roadmap](docs/ROADMAP.md) | Phases and status |
| [Format specification](SPEC.md) | The file format, version 2 (draft) |

## Licence

MIT, see [LICENSE](LICENSE). The format is free to implement.
