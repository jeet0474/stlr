# How it works

STLR is for videos made of still pictures: lectures, tutorials, explainers, slideshows, podcasts with artwork. It stores each picture once and keeps a small timeline that says when and where to draw it. Sound and subtitles are stored exactly as an MP4 stores them.

## Why ordinary video wastes space here

A lecture shows a few slides for minutes at a time, goes back to earlier ones, and sometimes zooms into a detail. A video codec such as H.264 only sees a stream of frames, so:

- **A slide that comes back is encoded again.** H.264 keeps at most 16 recent frames to refer to, so a slide from a minute ago is gone and has to be sent again.
- **Every frame of a pan or zoom is encoded.** A 10-second zoom across one diagram is 300 frames at 30 fps.
- **Small text gets soft.** Lossy video compression blurs sharp edges and fine print.

## What STLR stores instead

Each picture is an ordinary JPEG, PNG or WebP file, stored once. The timeline points at the pictures:

```
pictures (stored once)          timeline (a few KB)
┌──────────┐                    scene 0  0.0 – 12.4 s   draw picture 1, full screen
│ slide 1  │◄───────────────────scene 1 12.4 – 30.1 s   draw picture 2, fade in over 0.3 s
├──────────┤                    scene 2 30.1 – 41.0 s   draw picture 1 again        ← costs nothing
│ slide 2  │◄───────────────────scene 3 41.0 – 55.8 s   draw picture 3, zooming in 2× over the scene
├──────────┤                                            ← the zoom is 4 numbers, not 444 frames
│ diagram  │◄──┘
└──────────┘
```

A player draws each frame from pictures it already has. A still scene is drawn once and then held.

## Inside a file

One file, laid out so it can play while it downloads:

| Part | What it holds |
|---|---|
| Header | `STLR`, the format version, the tier, flags |
| Index | Where each picture and track starts, so a player can read only what it needs |
| Timeline | Compressed JSON: scenes, layers, fades, pan and zoom, the track list, chapters |
| Pictures | JPEG, PNG or WebP files, each stored once, in the order they are first shown |
| Tracks | Audio, subtitles, fonts, cover art: ordinary files, stored byte for byte |

In the usual layout ("fast start") the index and timeline come first. A player can start after reading a few kilobytes and fetch each picture shortly before its scene. The exact layout is in [SPEC.md](../SPEC.md).

## Only the pictures are handled differently

| Part of the video | In STLR |
|---|---|
| Pictures | Stored once, at the size the screen needs |
| Motion: pan, zoom, fades | A few numbers in the timeline |
| Audio | Any codec (AAC, MP3, Opus, FLAC and others), stored unchanged, as in MP4 or MKV |
| Subtitles | WebVTT, SubRip or ASS files, stored unchanged |
| Chapters, metadata, cover art | As in other containers |

A player hands the audio and subtitle tracks to the decoders it already has.

## How the encoder keeps files small

1. **Each picture once.** The same picture is stored once, even when it arrives once as PNG and once as JPEG. A picture with one changed label counts as a different picture and is kept.
2. **No more pixels than needed.** Each picture is stored at the size of its largest use on screen, including the deepest zoom, and never larger than the source.
3. **A format per picture.** Slides, screenshots and diagrams stay lossless when that costs little; photos are JPEG. JPEG and WebP files that need no resizing are copied unchanged.
4. **Tiers.** The same project can be written for 720p-class phones (tier 0), 1080p screens (tier 1) or 4K screens (tier 2).

## How a player draws the frame at time t

1. Find the scene that covers `t`.
2. Take the layers visible at `t`: pictures and rectangles, each with its opacity.
3. If a layer is fading in, start from the last frame of the scene before (a cross-fade). Otherwise start from the background colour.
4. Draw the layers in order, using each layer's crop and position for pan and zoom.

A player can use the library at three levels: get the pictures and draw them itself, get a list of draw commands per frame, or get finished pixels. [Architecture](ARCHITECTURE.md) describes them.

## Playing it anywhere

- JPEG, PNG and WebP decode on Android 6 and later, in every current browser, and on every desktop system. This is about the picture formats: an Android player for STLR files is not built yet ([ROADMAP.md](ROADMAP.md)).
- For apps that only play MP4, `stlr to-mp4` makes an MP4 from the same frames, with the same audio bytes.

## Making STLR files

An STLR file is made from the original pictures and a description of when and where to show them: a [project JSON](PROJECT.md) for `stlr build`, or calls to the encoder from code. The conversion only goes one way. `stlr to-mp4` turns an STLR file into an MP4, but no tool turns an MP4 back into the original: an MP4 no longer holds the original pictures, only compressed frames, so the tool that made the video (a slide deck, an editor, a script) has to write the STLR file. A slide screencast can be rebuilt approximately from its frames ([benchmarks, section 11](BENCHMARKS.md#11-real-lectures)), keeping the MP4's quality loss.
