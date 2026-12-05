# STLR

**A video format for videos made of still pictures: each picture is stored once, and a small timeline says when and where to show it.**

Lectures, tutorials, explainers, slideshows and podcasts with artwork are mostly still pictures. An MP4 encodes those pictures again and again: at every cut back to an earlier slide, and in every frame of a pan or zoom. STLR stores each picture once and describes the motion with a few numbers, so the pictures take far less space and stay sharp. Audio and subtitles are stored exactly as in an MP4.

![The same video as STLR and as MP4](docs/images/1_same_video_stlr_vs_mp4.png)

## Results

Each MP4 is made from the STLR file's frames and carries the same audio bytes, so only the way the pictures are stored differs. Measured on 5 December 2026 with the Rust encoder and `stlr to-mp4`, on 8 threads ([how, and all the numbers](docs/BENCHMARKS.md)).

| Video | STLR | Tuned MP4 | Pictures alone |
|---|---|---|---|
| Explainer, 3.3 min, diagrams with zoom and pan | **2.5 MB** | 20.0 MB | 31× smaller |
| Recorded lecture, 5.7 min, 20 slides | **3.7 MB** | 5.3 MB | 5.8× smaller |
| Software tutorial, 5.7 min, 10 screenshots | **3.6 MB** | 4.8 MB | 5.4× smaller |
| Photo slideshow, 2.9 min, 18 photos | **30.6 MB** | 58.2 MB | 1.9× smaller |
| Video podcast, 10.7 min, a cover and chapter cards | **7.0 MB** | 7.5 MB | 1.6× smaller |

Slides, screenshots and diagrams come out pixel for pixel the same as the source. Photos come out closer to the source than in the MP4. When narration is most of the file, the whole file shrinks less than the pictures do.

## Why use it

- **Smaller files.** See above. When a video keeps showing new pictures or cutting back to earlier ones, the space saved grows with length (with one still picture for minutes on end, both files end up close to the audio's size): worked out from the measured costs, a 60-minute zoom-and-pan explainer is about 45 MB as STLR against 362 MB as a tuned MP4 ([longer videos](docs/BENCHMARKS.md#6-longer-videos)).
- **Keep STLR, make MP4 when needed.** An MP4 made with `stlr to-mp4` has the same frames every time, so a library can store only the STLR files and export an MP4 for an upload, then delete it. The five videos above take 47 MB as STLR against 96 MB as tuned MP4s and 119 MB as typical exports. The cost is the export time: 26 seconds to just over 2 minutes per video here. ([storage](docs/BENCHMARKS.md#8-storing-stlr-instead-of-mp4))
- **Sharp text.** Slides and screenshots stay exact, so small text reads well on a phone.
- **Fast to make and to change.** Building the file took about a second or less, against 26 seconds to over 2 minutes to export the MP4, and fixing one slide changes one picture, not the whole video ([time](docs/BENCHMARKS.md#7-time-to-make-and-to-play)).
- **Fast seeking.** Any moment can be drawn on its own: 11 to 96 ms per seek in the web player, against 210 to 244 ms for the MP4.

## What it is for, and what not

It fits videos where pictures stay on screen for a while, come back, or move slowly ([use cases](docs/USE-CASES.md)). Where MP4 is still the better choice ([STLR and MP4 compared](docs/USE-CASES.md#compared-with-mp4)):

- **Reach.** MP4 plays on every device and video site. STLR needs the [web player](player/README.md), the [VLC plugin](integrations/vlc/README.md), an [FFmpeg built with its demuxer](integrations/ffmpeg/README.md) or the library; course platforms and video sites take MP4, so convert with `stlr to-mp4` to upload.
- **Content.** STLR is not for camera footage, screen recordings with constant motion, or games.
- **Photos and long stills with newer codecs.** AV1 and HEVC store a photo slideshow or a podcast's still cards in less space than STLR, at lower quality. Against AV1, STLR keeps its lead for zoom and pan (6 times smaller pictures) and for the lecture slides (4 times), with exact text; for the tutorial's screenshots AV1 comes close in size ([benchmarks](docs/BENCHMARKS.md#9-against-hevc-and-av1)).
- **Maturity.** The format is a draft, and video editors cannot export STLR yet.

An STLR file is made where the video is made, from the original pictures: by a script or tool through a [project JSON](docs/PROJECT.md), or through the encoder library. It converts to MP4 (`stlr to-mp4`). The other way does not give the same result: an MP4 no longer has the original pictures. A slide screencast can be rebuilt approximately from its video, keeping the MP4's quality loss ([real lectures](docs/BENCHMARKS.md#11-real-lectures)).

## Status

In development, version 0.1.0 not yet released. Done and tested:

- the decoder (stored pictures and tracks, draw lists, finished frames) for Rust, C, Python and WebAssembly;
- the encoder (`stlr build` from a project JSON, or from Rust, C and Python code);
- `stlr to-mp4`, a [web player](player/README.md) that plays STLR and ordinary video files, a [VLC plugin](integrations/vlc/README.md) (VLC 3.0 on Windows), and an [FFmpeg demuxer](integrations/ffmpeg/README.md) (FFmpeg 8.1, built on Windows).

Build and test with `cargo test` (Rust 1.75 or newer); [Usage](docs/USAGE.md) has the details.

| Document | What it covers |
|---|---|
| [How it works](docs/HOW-IT-WORKS.md) | The idea, what a file holds, how a player draws a frame |
| [Use cases](docs/USE-CASES.md) | Which videos fit and which do not |
| [Benchmarks](docs/BENCHMARKS.md) | How the numbers were made, all results with charts, the limits |
| [Usage](docs/USAGE.md) | Install, build, the command line, Rust, C, JavaScript and Python |
| [Project JSON](docs/PROJECT.md) | Describe a video by picture paths and build it with `stlr build` |
| [Web player](player/README.md) | A ready-to-use player page for `.stlr` and other video files |
| [VLC plugin](integrations/vlc/README.md) | Watch `.stlr` files in VLC too: add one plugin file and VLC opens them like any other video (VLC 3.0, Windows) |
| [FFmpeg demuxer](integrations/ffmpeg/README.md) | Build FFmpeg with STLR support: `ffmpeg` and `ffprobe` then open `.stlr` files, and convert them to any codec FFmpeg has |
| [Architecture](docs/ARCHITECTURE.md) | The crates, the three decoder levels, the encoder, the C library |
| [Format specification](SPEC.md) | The file format, version 2 (draft) |
| [Roadmap](docs/ROADMAP.md), [Development record](docs/DEVELOPMENT.md) | What is next; how each part was checked |
| [Versioning](docs/VERSIONING.md), [Changelog](CHANGELOG.md) | How versions are numbered; what changed in each release |

## Licence

MIT, see [LICENSE](LICENSE). Anyone may implement the format, with no royalties.

Codecs used next to it keep their own terms. `stlr to-mp4` runs your own ffmpeg to write H.264, and audio tracks are stored as they come (for example AAC); these codecs carry patent licences, as in any MP4. An FFmpeg built with x264 ([FFmpeg demuxer](integrations/ffmpeg/README.md)) is under the GPL.
