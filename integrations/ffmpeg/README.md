# FFmpeg demuxer

A demuxer for FFmpeg 8.1 that opens `.stlr` files like any other video. Programs built on FFmpeg's libraries (ffmpeg, ffprobe, and players and tools such as mpv, Kodi, OBS or HandBrake) can then read them. It is not part of FFmpeg itself: you build FFmpeg with it, from the FFmpeg source and the files here.

## How it works

- **Pictures:** one raw RGBA video stream, drawn by the C library's `stlr_render`. One packet is sent per change in the picture and lasts until the next change, so a still slide is a single long frame, and every frame is sent while something fades or moves.
- **Audio and subtitles** are stored unchanged inside the file, so each one is opened with FFmpeg's own demuxer (mp4, mp3, WebVTT, SubRip, ...) and its packets are passed through unchanged, shifted by the track's `start`. Language, title and the default flag become stream metadata.
- **Seeking** moves the pictures to the frame showing at that time and each track to the time minus its `start`.
- **Reading** goes through FFmpeg's own input, so local files and anything else FFmpeg can seek in work the same way. Over HTTP with range requests, `ffprobe` and a seek were checked; how many bytes that reads was not measured.

| File | What it is |
|---|---|
| `libstlr.c` | The demuxer, in FFmpeg's style (MIT licensed) |
| `ffmpeg-8.1.patch` | Six lines for FFmpeg's `configure`, `libavformat/Makefile` and `allformats.c`: the `--enable-libstlr` option |
| `build.sh` | Builds the C library, adds the demuxer to an FFmpeg source checkout, configures and builds into `target/ffmpeg` |
| `test_ffmpeg.py` | Checks the built ffmpeg against our renderer |

## Build

Needs Rust (for the C library), an FFmpeg n8.1 source checkout with Unix line endings, and a C toolchain with `make`, `nasm` and `pkg-config`. x264 is used when installed, so the build can also write H.264; the result is then under the GPL.

```sh
git clone -c core.autocrlf=false --depth 1 --branch n8.1.4 https://git.ffmpeg.org/ffmpeg.git ffmpeg-src
FFMPEG_SRC=$PWD/ffmpeg-src sh integrations/ffmpeg/build.sh
```

On Windows, run `build.sh` in an MSYS2 UCRT64 shell with `make`, `nasm`, `pkgconf` and (optionally) `mingw-w64-ucrt-x86_64-x264` installed through `pacman`, and with cargo's folder added to `PATH`. The build links everything statically: `ffmpeg.exe` and `ffprobe.exe` need only the DLLs that come with Windows 10 and 11.

`--disable-autodetect` keeps other libraries out, so the build is the same on every machine; add `--enable-...` options in `build.sh` for more codecs.

## Use

```sh
ffprobe lecture.stlr                                   # duration, video size, audio and subtitle tracks
ffmpeg -i lecture.stlr -c:v libx264 -c:a copy lecture.mp4
ffmpeg -ss 120 -i lecture.stlr -frames:v 1 slide.png   # one frame
ffmpeg -i lecture.stlr -map 0:s captions.srt           # the subtitles, at their times
```

`-ss` counts from the file's start time, as for any input. With AAC audio that is a few hundredths of a second before 0: AAC begins with a priming packet, as it does in an MP4.

## Test

`python integrations/ffmpeg/test_ffmpeg.py file.stlr ...` checks each file, several at a time:

- `ffprobe` reports the duration, the canvas size, and a stream with its language for every audio and subtitle track;
- `ffmpeg -ss` from three points (the start, about a third in, near the end) gives exactly the frame our renderer draws there;
- the whole video converted losslessly (FFV1) holds exactly our frames at 10 moments.

It also builds a file whose audio starts 2 s in and whose subtitles start 1 s in, and checks the times of the first audio packet (from 0 s, and after seeking to 1 s and 3 s) and of the subtitle cues.

Checked on 4 December 2026 with FFmpeg n8.1.4 built on Windows 11: 49 of 49 passed, on 7 benchmark files (a 5.7-minute lecture, a tutorial, a 1080×1920 zoom explainer, photos with pan and zoom, a 10.7-minute podcast, an animatic and fast cuts) and two player fixtures (`fades`, a fade on every frame; `basic`, audio that starts 1 s in).

`ffmpeg -i lecture.stlr -c:v libx264 -c:a copy` made a 5.28 MB MP4 in 3.5 s, the same size as `stlr to-mp4 --vfr` (5.28 MB): because a still is one long frame, the H.264 stream has 247 frames for 5.7 minutes without any option.

## Limits

- **Not in stock FFmpeg.** Programs only gain STLR support when they use an FFmpeg built this way. Getting the demuxer into FFmpeg itself means sending it to the FFmpeg project, which usually takes formats that are already in use.
- Each audio and subtitle track is read into memory whole when the file opens, as in the VLC plugin.
- Chapters and attachments are not passed on yet; `stlr to-mp4` does not carry chapters either.
- Built and tested on Windows only. Linux and macOS use the same steps with their own toolchain (`build.sh` handles both), untested so far.
