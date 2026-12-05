# Usage

The library reads and writes STLR files at three levels: L1 gives the stored pictures and tracks, L2 gives the list of things to draw at a time, and L3 gives finished pixels ([Architecture](ARCHITECTURE.md)).

## Install

Each [GitHub release](https://github.com/jeet0474/stlr/releases) has the C library (shared and static, with `stlr.h` and a pkg-config file) and the `stlr` command for Linux, Windows and macOS, the web player, and:

```sh
pip install stlr            # Python: decoder and encoder, the library inside the wheel
npm install stlr            # JavaScript: the WebAssembly decoder
cargo install stlr-cli      # the stlr command; Rust crates stlr-format, stlr-decode, stlr-encode
```

Versions follow [VERSIONING.md](VERSIONING.md); changes are in [CHANGELOG.md](../CHANGELOG.md).

## Build

Needs Rust 1.75 or newer.

```sh
cargo build --release          # library, C interface (target/release/stlr.dll | libstlr.so | libstlr.dylib), CLI
cargo test                     # all tests
```

The encoder uses libwebp and mozjpeg, which cargo compiles from source, so a C compiler is needed. `stlr to-mp4` also needs [ffmpeg](https://ffmpeg.org): on the `PATH`, in `FFMPEG_PATH`, or given with `--ffmpeg`.

## Command line

```sh
stlr build  project.json video.stlr       # make a file (format: PROJECT.md)
stlr build  project.json video.stlr -v    # the same, logging what each picture costs
stlr build  project.json video.stlr --threads 3   # use 3 cores (default: half of them)
stlr info   video.stlr                    # what the file contains
stlr frame  video.stlr 12.5 frame.png     # one finished frame as PNG
stlr to-mp4 video.stlr video.mp4          # H.264 MP4, CRF 23, 30 fps grid
stlr to-mp4 video.stlr video.mp4 --vfr    # variable frame rate: smallest MP4 for still-heavy video
stlr to-mp4 video.stlr small.mp4 --preset slow --scale 1280x720   # slower export, smaller file, 720p
stlr to-mp4 video.stlr part.mp4 --from 60 --to 90                 # only 1:00 to 1:30
```

Everything that works on several cores uses half of them unless told otherwise (at least 1), so a build or export leaves room for other work. `--threads N` sets the number: lower when several jobs run side by side, higher (up to the number of cores) for one job on an idle machine. STLR files and frames are the same with any thread count. The MP4 from `to-mp4` is not: x264 compresses a little less well the more threads it splits the work over, so fewer threads give a smaller MP4 at the same quality (a 12-second clip: 1.35 MB on 8 threads, 1.55 MB on 16, both 41.4 dB).

`to-mp4` draws each different frame once, with x264 on the same number of threads, and copies the audio into the MP4 unchanged. Subtitle tracks become MP4 text tracks. Each track keeps its language, title and default flag. Options:

- `--crf N`: quality, default 23. Lower is better and bigger.
- `--vfr`: drop repeated frames.
- `--profile high|main|baseline`: H.264 profile, default `high`.
- `--preset NAME`: x264 speed against size, default `medium`. `slow` and `slower` make a smaller file at the same CRF and take longer; `fast` and `faster` the other way. On the 3.3-minute explainer from the benchmarks, `slow` made the video 8% smaller (16.4 against 17.9 MB) and took 14% longer (90 against 79 s).
- `--scale WxH`: output size in even numbers, like `1280x720` (Lanczos). Without it the MP4 has the video's own size.
- `--from S`, `--to S`: export only that part, in seconds. Only those frames are drawn, and audio and subtitles are cut to match.
- `--threads N`, `--ffmpeg PATH`.

The H.264 level follows from the size and frame rate (4.0 for 1080p30, 5.1 for 4K30). Android lists only Baseline and Main as required decoders, so use `--profile main` for the widest playback on older phones.

## Rust

Encoding:

```rust
use stlr_encode::{Builder, Input, LayerOpts};

let mut b = Builder::new([1920, 1080], 30.0, 1);                 // canvas, fps, tier
let slide = b.layer(Input::file("slide1.png")?, 0.0, 0.0, 1920.0, 1080.0, LayerOpts::default())?;
b.scene(0.0, 12.5, vec![slide]);
b.write_file("talk.stlr")?;
```

Decoding:

```rust
use std::fs::File;
use stlr_decode::{Decoder, Draw, Renderer};

let mut d = Decoder::open(File::open("video.stlr")?)?;

// L1: stored bytes
let (kind, bytes) = d.picture(1)?;                  // JPEG / PNG / WebP file, unchanged
for t in d.tracks() { println!("{} {}", t.kind, t.mime); }

// L2: what to draw (no pixels)
let frame = d.frame_at(12.5);
for draw in &frame.draws {
    if let Draw::Picture { id, src, dst, opacity, .. } = draw { /* draw with your GPU or canvas */ }
}
let next = d.next_change(12.5);                     // redraw only then

// L3: finished pixels (feature "render", on by default)
let rgb = Renderer::new().render(&mut d, 12.5)?;    // width * height * 3 bytes
```

A `Renderer` resizes pictures on half the cores (`stlr_decode::default_threads()`); `set_threads(n)` changes it. If you render several frames at once on your own threads, call `set_threads(1)` on each renderer. Asking again for an unchanged frame returns it from the renderer's cache.

Build without L3 (no image decoders) with `default-features = false` on `stlr-decode`.

## C

Header: [`crates/stlr-capi/include/stlr.h`](../crates/stlr-capi/include/stlr.h). Reading a file:

```c
#include "stlr.h"

int err;
stlr_limits limits = {0};                                  /* optional; 0 = default for each field */
limits.cache_bytes = 128u << 20;                           /* stlr_render's picture cache */
stlr_decoder *d = stlr_open_memory_ex(data, size, &limits, &err);   /* or stlr_open_callback_ex(read, ctx, size, ...) */
if (!d) { puts(stlr_error_string(err)); return; }

stlr_info info;
stlr_get_info(d, &info);

stlr_frame frame;
stlr_draw draws[64];
stlr_frame_at(d, 12.5, &frame, draws, 64);                 /* L2 */

uint8_t *rgba = malloc(info.canvas_w * info.canvas_h * 4);
stlr_render(d, 12.5, rgba, info.canvas_w * 4);             /* L3 */

stlr_close(d);
```

Making a file (API version 3; thread counts need version 4):

```c
stlr_builder *b = stlr_builder_new(1920, 1080, 30, 1);    /* width, height, fps, tier */
stlr_builder_threads(b, 3);                               /* optional: at most 3 cores (0 = all, the default) */
stlr_layer still = {0};                                   /* zero fields = not used */
still.w = 1920; still.h = 1080;
stlr_builder_scene(b, 0, 5);
stlr_builder_picture(b, &still, png_bytes, png_len);      /* JPEG, PNG or WebP bytes; or stlr_builder_pixels */
stlr_layer zoom = still;
zoom.fi = 0.5;                                            /* fade in */
zoom.crop1[0] = 0.2; zoom.crop1[1] = 0.2; zoom.crop1[2] = 0.6; zoom.crop1[3] = 0.6;   /* zoom in by the end */
zoom.flags = STLR_EASE_INOUT;
stlr_builder_scene(b, 5, 9);
stlr_builder_picture(b, &zoom, jpg_bytes, jpg_len);
stlr_builder_track(b, "audio/mp4", "en", NULL, 0, 1, m4a_bytes, m4a_len, NULL);
uint8_t *file; size_t len;
if (stlr_builder_finish(b, &file, &len)) puts(stlr_builder_error(b));
/* ... write file ... */
stlr_bytes_free(file, len);
stlr_builder_free(b);

char msg[256];                                            /* or build straight from a project file */
if (stlr_build_project("project.json", "out.stlr", msg, sizeof msg)) puts(msg);
/* stlr_build_project_ex("project.json", "out.stlr", 3, msg, sizeof msg) does the same on at most 3 cores */
```

Link with `-lstlr`. A complete example is [`crates/stlr-capi/tests/c/smoke.c`](../crates/stlr-capi/tests/c/smoke.c).

## JavaScript (browsers, Node)

The decoder compiled to WebAssembly, in one script file that also works when a page is opened from `file://`:

```sh
rustup target add wasm32-unknown-unknown
cargo build --profile wasm --target wasm32-unknown-unknown -p stlr-wasm
node bindings/js/build.js                 # writes bindings/js/dist/stlr.js (module embedded, about 340 KB)
```

```html
<script src="stlr.js"></script>
<script type="module">
  // Streaming: only the header, index and timeline are read to open (a few KB), whatever the file size.
  const d = await STLR.Decoder.openReader(STLR.blobReader(file));               // a local File or Blob
  // const d = await STLR.Decoder.openReader(await STLR.urlReader(url));        // HTTP, with Range requests
  // const d = await STLR.Decoder.open(arrayBuffer);                             // or the whole file in memory
  const v = d.timeline.visual;                                   // canvas, fps, dur, scenes
  const pic = await createImageBitmap(await d.blob(1));          // read when needed; the browser decodes it
  const f = d.frame(12.5);    // {scene, base: {bg: [r, g, b]} | {prev: t}, draws: [{type: "picture", id, src, dst, opacity} | {type: "rect", dst, color, stroke}]}
  d.nextChange(12.5);         // redraw only then
</script>
```

`d.read(id)` returns a stored picture or track as bytes, and `d.blob(id, type)` as a Blob (for a local file, a slice of it, not a copy). `src` is the part of the picture to draw, as fractions of its width and height: pass `src[0] * pic.width` and so on to `drawImage`. A `prev` base means a cross-fade: draw `d.frame(prev)` first. In Node, use `const STLR = require('stlr')`. The [web player](../player/README.md) is a complete example.

## Python

After `pip install stlr` (or, in this repository, with `bindings/python` on `sys.path`):

```python
import stlr

with stlr.Decoder("video.stlr", limits={"cache_bytes": 128 << 20}) as d:   # limits are optional
    print(d.info, d.tracks)
    kind, data = d.picture(1)
    frame = d.frame_at(12.5)          # {"scene", "base", "draws"}
    rgba = d.render(12.5)             # bytes, width * height * 4

b = stlr.Builder(1920, 1080, fps=30)
b.scene(0, 5)
b.picture("slide1.png", 0, 0, 1920, 1080)          # a path, file bytes, or (w, h, channels, pixels)
b.scene(5, 9)
b.picture("photo.jpg", 0, 0, 1920, 1080, fi=0.5, crop1=(0.2, 0.2, 0.6, 0.6), ease="inout")
b.rect(100, 80, 400, 120, "#e8453c", stroke=6, t=(1, 4))
b.track("voice.m4a", lang="en", default=True)
b.chapter(5, "Photos")
b.write("out.stlr")

stlr.build_project("project.json", "out.stlr")
```

The package loads the C library from `STLR_LIB` if set, then from inside the package, then from this repository's `target/release` or `target/debug`.
