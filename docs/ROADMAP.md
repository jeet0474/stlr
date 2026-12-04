# Roadmap

The format and its reference implementation are built in phases. Each phase ends with a test that proves it works; how each was checked is recorded in [DEVELOPMENT.md](DEVELOPMENT.md).

| Phase | Work | Done when | Status |
|---|---|---|---|
| 0 | Spec, architecture, roadmap | The spec is reviewed | Done (spec still a draft) |
| 1 | `stlr-format`: container and timeline | It rewrites every prototype file byte for byte and rejects damaged ones | Done |
| 2 | `stlr-decode` L1 and L2, the C library, the Python package | Draw lists match the prototype on every frame | Done |
| 3 | `stlr-decode` L3, `stlr to-mp4` | Frames match the prototype at 45 dB or better | Done |
| 4 | `stlr-encode`, project JSON, `stlr build` | The benchmark files come out the same as the prototype's | Done |
| 5 | `stlr-wasm` and the web player | The web player's tests pass | Done |
| 6 | Conformance files, fuzzing, Android | Fuzzers run clean; plays on an Android 6 emulator | Done except Android |
| 7 | Integrations | `vlc file.stlr` plays; `ffplay file.stlr` plays | VLC and FFmpeg done on Windows (ffmpeg and ffprobe; ffplay not built, it needs SDL2) |

## Next

In rough order of priority:

| Item | What it needs |
|---|---|
| First release (0.1.0) | A date in [CHANGELOG.md](../CHANGELOG.md), then the tag `v0.1.0`. The release workflow has not run yet. |
| Freeze the spec at version 2 | A last review. The reference implementation passes all conformance files. |
| Android (phase 6) | `stlr-jni` with a Kotlin API, tested on an Android 6 emulator. Needs the Android SDK, NDK and emulator. |
| FFmpeg upstream | The [demuxer](../integrations/ffmpeg/README.md) works in a custom FFmpeg build. For stock FFmpeg, and through it mpv, Kodi and OBS, it has to be sent to the FFmpeg project. Also: ffplay (needs SDL2), Linux and macOS builds, a CI job, chapters. |
| VLC on Linux and macOS | The same plugin source built against `libvlccore-dev`; a CI job. |
| Other players | A Media3/ExoPlayer extension (after Android), a GStreamer plugin, a Swift package, a `<stlr-video>` web element. |
| Web player audio streaming | Over HTTP the audio track is downloaded whole before sound starts. Media Source Extensions would let it stream like the pictures. |
| Track choice | The web player plays one audio and one subtitle track; a menu or API to pick another language. |
| VLC tracks in pieces | The plugin reads each track into memory whole; a stream that reads it from the file on demand. |
| Better near-duplicate choice | When two pictures are near-duplicates, the first one added is kept. Keeping the better one (larger, or lossless) would not depend on order. |
| More CI | Browser tests in CI (Playwright with Chromium), a VLC build and test job, and release checks that install the built wheel, CLI archive and npm package in a clean environment. |
| Broader benchmarks | More real material (decks, screenshots, photos), x264 at several quality settings, comparisons at equal quality, SSIM next to PSNR, samples at transitions, and slower machines and phones. |

## Not planned

- A player app. STLR ships as libraries and plugins for players that already exist.
- Processing audio or subtitles. They are stored and returned unchanged.
- Camera footage or continuous animation. A video codec is the right tool for those.
