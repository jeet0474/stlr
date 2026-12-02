# How it works

## The problem

A typical explainer or lecture shows a handful of pictures for minutes at a time, cuts back to earlier ones, and
slowly zooms or pans across them. A video codec like H.264 sees only frames:

- **Every cut costs a new keyframe.** H.264 remembers only a few recent frames, so a slide that comes back is sent
  again in full.
- **Every frame of a pan or zoom is encoded.** A 10-second zoom over one diagram becomes 300 encoded frames.
- **Fine detail is lost.** Small text and sharp edges are softened by lossy video compression.

## The idea

Store each picture **once**, as an ordinary JPEG, PNG or WebP, and add a small **timeline** that says what to draw:

```
pictures (stored once)          timeline (a few KB)
┌──────────┐                    scene 0  0.0 – 12.4 s   draw picture 1, full screen
│ slide 1  │◄───────────────────scene 1 12.4 – 30.1 s   draw picture 2, fade in 0.3 s
├──────────┤                    scene 2 30.1 – 41.0 s   draw picture 1 again        ← free
│ slide 2  │◄───────────────────scene 3 41.0 – 55.8 s   draw picture 3, zoom 100% → 50% over the scene
├──────────┤                                            ← motion is 4 numbers, not 450 frames
│ diagram  │◄──┘
└──────────┘
```

The player draws each frame from the pictures it already has. A still scene is drawn once and held.

## What a file contains

One file, laid out like MP4 so it can stream:

| Part | Contents |
|---|---|
| Header | `STLR`, version, tier, flags |
| Index | Where every entry starts, so a player can jump straight to what it needs |
| Timeline | Compressed JSON: scenes, layers, fades, pan and zoom, track list, chapters |
| Pictures | JPEG, PNG or WebP files, each stored once, in the order they are first needed |
| Tracks | Audio, subtitles, fonts, cover art: standard files stored byte-for-byte |

With **fast start**, the index and timeline come first. A player can begin after reading a few kilobytes, fetching
pictures just before their scenes.

## Only the visuals are new

| Part of the video | STLR |
|---|---|
| Pictures | Stored once, deduplicated, sized for the target screen |
| Motion (pan, zoom, fades) | Described by numbers in the timeline |
| Audio | Any codec (AAC, MP3, Opus, FLAC, …), stored unchanged, as in MP4/MKV |
| Subtitles | WebVTT, SubRip or ASS files, stored unchanged |
| Chapters, metadata, cover art | As in other containers |

Players hand audio and subtitle tracks to the decoders they already use.

## How the encoder makes it small

1. **Deduplication.** The same picture is stored once, even if it arrives as PNG once and JPEG later. A picture
   with one changed label is kept separately.
2. **Right-sized pictures.** Each picture is stored at the size its largest on-screen use needs, including the deepest
   zoom, never larger than the source.
3. **Right format per picture.** Flat graphics (slides, screenshots, diagrams) stay lossless when that is cheap;
   photos stay or become JPEG. JPEG and WebP inputs pass through untouched.
4. **Tiers.** One project can be written for 720p-class phones (tier 0, Android 6+), 1080p (tier 1) or 4K (tier 2).

## How a player draws a frame at time t

1. Find the scene that covers `t`.
2. Pick its active layers (pictures and rectangles) and their opacity.
3. If a layer is fading in, start from the previous scene's last frame (cross-fade); otherwise from the background.
4. Draw the layers in order, applying crop and position for pan and zoom.

Players can stop at any of three levels: read the pictures and draw them themselves, ask for a ready list of draw
commands, or ask for finished pixels. See [Architecture](ARCHITECTURE.md).

## Compatibility

- Pictures use JPEG, PNG and WebP, which every Android version from 6 on, every browser and every desktop can decode.
- Any app that only plays MP4 can use a converted copy: the encoder exports MP4 from the same frames.
