# Benchmarks

Measured with the Python prototype encoder and player, 2 December 2026.
[All charts on one sheet](images/stlr_results_sheet.png).

## Method

- **Five real-world kinds** of video, 3 to 11 minutes each, with **continuous narration** (system text-to-speech).
- Pictures are generated in code: slides, app screenshots, diagrams, 2–3 MB photos, podcast cards.
- Each video is built as STLR (tier 1, 1080p class) and exported to MP4 **from the same frames**.
- **The audio is byte-identical** in both files (the same AAC 128k track), so only the pictures differ.
- Two MP4 settings, both H.264 (x264) at CRF 23:
  - **Typical**: 30 fps, what normal tools export.
  - **Best tuned**: variable frame rate, repeated frames dropped. The smallest H.264 for still-heavy video.
- **Quality**: PSNR of each format against frames drawn straight from the original pictures.
  37 dB and above looks identical; "exact" means pixel-identical.

## 1. File size

![The same video as STLR and as MP4](images/1_same_video_stlr_vs_mp4.png)

| Video | STLR | Best-tuned MP4 | Typical MP4 | STLR pictures | MP4 video (best) | Same audio |
|---|---|---|---|---|---|---|
| Explainer, 3.3 min, 4 diagrams, zoom/pan | **2.5 MB** | 20.0 MB (8.0×) | 20.0 MB (8.0×) | 0.58 MB | 17.9 MB | 1.9 MB |
| Recorded lecture, 5.7 min, 20 slides | **3.7 MB** | 5.3 MB (1.4×) | 8.2 MB (2.2×) | 0.34 MB | 1.9 MB | 3.3 MB |
| Software tutorial, 5.7 min, 10 screenshots | **3.6 MB** | 4.8 MB (1.3×) | 8.7 MB (2.4×) | 0.26 MB | 1.5 MB | 3.3 MB |
| Photo slideshow, 2.9 min, 18 photos | **30.6 MB** | 58.1 MB (1.9×) | 58.1 MB (1.9×) | 28.9 MB | 56.3 MB | 1.7 MB |
| Video podcast, 10.7 min, cover + 4 chapters | **7.0 MB** | 7.5 MB (1.1×) | 23.7 MB (3.4×) | 0.85 MB | 1.3 MB | 6.2 MB |

**Reading it**

- STLR always stores the pictures more compactly: **1.6× to 31×** smaller than the best MP4's video stream.
- How much that changes the whole file depends on how much of the file is audio. In narrated slide videos the voice
  is most of the file, so the whole-file gain over a tuned MP4 is small (1.1–1.4×); over a typical export it is 2.2–3.4×.
- The big wins come from **motion over reused pictures**: MP4 encodes every moving frame, STLR stores the picture
  once plus a few numbers.

## 2. Quality

![Picture quality: STLR vs MP4](images/3_quality_vs_original.png)

| Video | STLR | Best-tuned MP4 | Typical MP4 |
|---|---|---|---|
| Recorded lecture | **exact** | 41.2 dB | 42.9 dB |
| Software tutorial | **exact** | 43.8 dB | 43.4 dB |
| Explainer | **exact** | 41.4 dB | 41.4 dB |
| Photo slideshow | **58.1 dB** | 37.1 dB | 37.1 dB |
| Video podcast | **42.6 dB** | 40.0 dB | 40.4 dB |

STLR is smaller **and** closer to the source in every case. Slides, screenshots and diagrams are kept lossless or
passed through untouched.

## 3. Scaling with unique pictures

![Size grows with unique pictures, not with scenes](images/2_size_vs_unique_pictures.png)

An 8-minute narrated lecture with 48 scenes, using 4 to 48 different slides:

| Unique slides | STLR | Best-tuned MP4 | Typical MP4 |
|---|---|---|---|
| 4 | 4.5 MB | 5.2 MB | 9.7 MB |
| 16 | 4.7 MB | 5.8 MB | 9.7 MB |
| 48 | 5.3 MB | 5.9 MB | 9.8 MB |

STLR pays about 17 KB per extra slide; MP4 pays for every scene whether or not the slide is new.
The narration (4.5 MB) is the same in all three.

## 4. Short demos

![Short real-world demos](images/4_short_demos.png)

Six clips of about 10 seconds, each with narration:

| Demo | Picture uses / stored | Pictures: STLR vs MP4 video | Whole file |
|---|---|---|---|
| Explainer zoom (1 diagram, 5 scenes) | 5 / 1 | 13.7× smaller | 8.6× smaller |
| Lecture slides (overview slide reused) | 5 / 4 | 2.1× | 1.7× |
| Storyboard animatic (pans) | 5 / 5 | 2.1× | 2.0× |
| Pace cuts (cut every second) | 10 / 4 | 2.1× | 2.0× |
| Product ad (fast cuts) | 8 / 3 | 2.0× | 1.8× |
| Photo slideshow (no reuse) | 4 / 4 | 1.2× | 1.2× |

## 5. Heavy photos and tiers

![Heavy photos: cost per quality tier](images/5_photo_tiers.png)

The photo slideshow (18 photos, 40 MB of source files, no reuse) at each tier:

| Tier | Target | Picture data |
|---|---|---|
| 0 | 720p class, Android 6+ | 12.0 MB |
| 1 | 1080p | 28.9 MB |
| 2 | 4K class | 40.0 MB (the source files, untouched) |

The best-tuned 1080p MP4 needs 56.3 MB of video for the same slideshow. Pan and zoom need more pixels than the screen,
so tier 1 keeps about 1.6 MB per photo.

## Where STLR does not help much

- **Narrated still slides against a carefully tuned MP4**: the pictures shrink 5–6×, but the audio dominates the file.
- **Photos shown once each**: about 2× on pictures, from right-sizing alone.
- **Camera footage or continuous animation**: not what the format is for. Use a video codec.

## Limits of these numbers

- Pictures and narration are synthetic (generated in code, text-to-speech), chosen to resemble each kind of video.
- One encoder (x264) and one quality point (CRF 23) for MP4. Other codecs (HEVC, AV1) shrink the MP4 side further.
- Measured with the Python prototype; the Rust implementation must reproduce them (see [Roadmap](ROADMAP.md)).
