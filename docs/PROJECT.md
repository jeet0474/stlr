# Project JSON

A project file is a JSON description of a video: which pictures to show, when, and where. `stlr build project.json out.stlr` turns it into an STLR file, so an editor or a script can make STLR files without linking the library.

Paths are relative to the project file. Times are in seconds, coordinates in canvas pixels.

```json
{
  "canvas": [1920, 1080],
  "fps": 30,
  "tier": 1,
  "bg": "#000000",
  "meta": {"title": "Week 3: Sorting"},
  "scenes": [
    {"t0": 0, "t1": 12.5, "layers": [
      {"picture": "slides/01.png", "x": 0, "y": 0, "w": 1920, "h": 1080}
    ]},
    {"t0": 12.5, "t1": 30, "layers": [
      {"picture": "slides/02.png", "x": 0, "y": 0, "w": 1920, "h": 1080, "fi": 0.3},
      {"r": [120, 80, 420, 120], "c": "#e8453c", "s": 6, "t": [2, 9]}
    ]},
    {"t0": 30, "t1": 38, "layers": [
      {"picture": "photos/river.jpg", "x": 0, "y": 0, "w": 1920, "h": 1080,
       "crop": [0, 0, 1, 1], "crop1": [0.2, 0.1, 0.6, 0.6], "ease": "inout"}
    ]}
  ],
  "tracks": [
    {"file": "voice.m4a", "lang": "en", "default": true},
    {"file": "subs/en.vtt", "lang": "en", "title": "English"}
  ],
  "chapters": [{"t": 0, "title": "Intro"}, {"t": 12.5, "title": "Merge sort"}]
}
```

## Top level

| Field | Required | Meaning |
|---|---|---|
| `canvas` | yes | `[width, height]` of the video |
| `fps` | no (30) | Frame rate: players and MP4 export step through time at this rate |
| `tier` | no (1) | Picture tier: 0 stores pictures at 2/3 of their shown size, 1 at 1×, 2 at 2× ([SPEC 4](../SPEC.md#4-tiers)) |
| `bg` | no (`#000000`) | Background colour |
| `meta` | no | Free metadata stored in the file |
| `scenes` | yes | Scenes, as below |
| `tracks` | no | Audio, subtitle and attachment files |
| `chapters` | no | `{"t", "title"}` marks |

## Layers

Layers are drawn in order, later on top.

**Picture**: `picture` (path to a JPEG, PNG or WebP file), `x`, `y`, `w`, `h`, plus optionally:

| Field | Meaning |
|---|---|
| `fi` | Fade-in seconds |
| `t` | `[from, to]`: visible only in this window, seconds from the scene start |
| `crop` | `[sx, sy, sw, sh]`: part of the picture shown, as fractions |
| `crop1` | The part shown at the end (pan and zoom) |
| `to` | `[x, y, w, h]` at the end (move and scale) |
| `ease` | `"inout"` for smooth start and stop; default linear |
| `lossless` | `true` keeps the picture exact (for small text) |

**Rectangle**: `r` (`[x, y, w, h]`), `c` (colour), optionally `s` (outline width; 0 or absent = filled) and `t`.

## Tracks

| Field | Meaning |
|---|---|
| `file` | Path; stored unchanged |
| `mime` | Media type; worked out from the extension when absent (`.m4a`, `.mp3`, `.aac`, `.ogg`, `.opus`, `.flac`, `.wav`, `.vtt`, `.srt`, `.ass`, `.ttf`, `.otf`, `.jpg`, `.png`) |
| `type` | `audio`, `subtitles` or `attachment`; worked out from `mime` when absent |
| `start` | Time in the video where the track begins, default 0 |
| `lang`, `title`, `default`, `role` | As in [SPEC 5](../SPEC.md#5-non-visual-tracks) |

## What the encoder does with the pictures

- The same picture used many times is stored once, including the same picture saved as both PNG and JPEG.
- Each picture is stored at the size its largest use needs (including the deepest zoom) and never enlarged.
- JPEG and WebP files that need no resizing are stored byte for byte. Other pictures become lossless WebP when that costs at most 1.5× a JPEG (slides, screenshots, diagrams), otherwise JPEG at quality 90 (photos). Pictures with transparency, and pictures marked `lossless`, stay lossless.
- An unknown field is an error, so a misspelled field is caught instead of being ignored.
