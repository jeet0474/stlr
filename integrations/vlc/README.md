# VLC plugin

A demuxer plugin for VLC 3.0 that opens `.stlr` files like any other video: play, pause, seek, the audio track, and the captions.

## How it works

- **Pictures:** each frame is drawn with the C library's `stlr_render` and handed to VLC as raw RGBA video. A frame is sent when the picture changes, every frame during a fade or a move, and once a second during a still, so a picture VLC drops comes back soon.
- **Audio and subtitles** are stored unchanged inside the file, so the plugin opens each one with VLC's own demuxer (mp4, WebVTT, ...) on an in-memory copy. It holds back their clock so it never runs ahead of the next video frame, and after a seek it drops what they send from before the seek point.
- **Reading:** the file is read through VLC's stream, not opened as a local file, so other sources VLC can read (such as HTTP) should work too. Only local files have been tested.

## Build (Windows)

Needs mingw-w64 gcc with `gendef` and `dlltool` (the toolchain VLC itself is built with), Rust with the `x86_64-pc-windows-gnu` target, and the `include/` folder of the VLC source matching your VLC version. The Windows installer has no SDK, so fetch only that folder:

```sh
git clone --depth 1 --branch 3.0.24 --filter=blob:none --sparse https://code.videolan.org/videolan/vlc.git vlc-src
git -C vlc-src sparse-checkout set include
VLC_INCLUDE=$PWD/vlc-src/include sh integrations/vlc/build.sh
```

The result is `target/vlc/libstlr_plugin.dll`, one file with the STLR library linked in.

## Use

- **Without installing:** set `VLC_PLUGIN_PATH` to the full path of `target/vlc` and start VLC, for example in PowerShell: `$env:VLC_PLUGIN_PATH = "D:\...\stlr\target\vlc"; & "C:\Program Files\VideoLAN\VLC\vlc.exe" lecture.stlr`. The path must be absolute.
- **Installed:** copy the DLL into VLC's `plugins\demux` folder and run `vlc-cache-gen.exe "C:\Program Files\VideoLAN\VLC\plugins"` once (both need administrator rights).

## Test

`python integrations/vlc/test_vlc.py file.stlr ...` plays each file from three points (the start, about a third in, and near the end) in the installed VLC, several at a time, and checks that VLC used the plugin and that the first picture it displayed is exactly the frame `stlr_render` draws at that time.

Checked on 4 December 2026 with VLC 3.0.24 on Windows 11: 24 of 24 passed (8 files from 12 seconds to 30 minutes, including a 1080×1920 zoom, photos, fast cuts and a seek to 29:52). In a full play of a 12-second zoom, every picture VLC displayed was an exact frame, in order. Converting through VLC (`--sout "#transcode..."`) gives the right audio, and the right pictures while they move, but VLC's converter squeezes the still stretches together; plain playback is not affected.

## Limits

- VLC 3.0 on Windows only, so far. Linux and macOS need the same file built with their compiler against the VLC development headers (`libvlccore-dev` on Debian and Ubuntu).
- The plugin draws frames on the CPU; a 1080p frame is 8 MB, sent only when something changes.
