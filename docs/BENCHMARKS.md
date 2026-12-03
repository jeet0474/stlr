# Benchmarks

Measured on 3 December 2026 with the code in this repository: the Rust encoder (`stlr build`) and the MP4 exporter (`stlr to-mp4`). [All charts on one sheet](images/stlr_results_sheet.png).

## How the numbers were made

**The videos.** Five kinds of video that STLR is meant for, each 3 to 11 minutes long: a recorded lecture (20 slides), a software tutorial (10 screenshots), an explainer (4 diagrams with zoom and pan), a photo slideshow (18 photos of 2 to 3 MB each, with slow pans and zooms and cross-fades) and a video podcast (a cover and 4 chapter cards). The pictures are drawn by a script, so anyone can make them again and no licences are involved. Each video has a narration made with the computer's text-to-speech voice, and the scenes change where the narration moves to its next line of two or three sentences. Captions follow the same lines (the photo slideshow has none).

**The STLR file.** The script describes each video as a [project JSON](PROJECT.md): which picture to show, when, and where. `stlr build` turns it into an STLR file at tier 1 (1080p class). The narration is encoded once to AAC at 128 kbit/s and stored in the file unchanged, and the captions are stored as a WebVTT track.

**The MP4 files.** `stlr to-mp4` draws every frame of the STLR file and gives them to ffmpeg, which encodes H.264 with x264 at CRF 23, a common default. It copies the same AAC bytes into the MP4 and turns the captions into an MP4 text track. So both files show the same frames and carry the same audio; only the way the pictures are stored differs. Two MP4s are made from each video:

- **Typical**: a constant 30 frames per second, as most editors export.
- **Best tuned**: a variable frame rate, where a still scene is one long frame. This is the smallest H.264 file for this kind of video, and the fairest comparison.

**Sizes.** The STLR picture size is the sum of the stored pictures. The MP4 video size is the sum of the video packets, read with ffprobe. The audio is counted separately, and a check stops the run if the audio in the two files differs by more than a few percent (it is the same bytes; only container overhead differs).

**Quality.** A reference copy of each video is built from the original pictures, kept lossless and at up to twice the screen size (tier 2, never larger than the source), and drawn by the Rust renderer. Up to 10 frames, from the middle of scenes spread over the video, are compared with the same frames from the STLR file and from each MP4 (decoded by ffmpeg). The score is PSNR in decibels: higher is closer to the original, about 37 dB and above looks the same to the eye, and "exact" means every pixel is identical.

**The other tests.** The same steps are used for a lecture with 48 scenes and 4 to 48 different slides, for the photo slideshow at each tier, and for six short demos of about 10 seconds each.

**Where it runs.** The script that makes the pictures, the narration and the measurements is in the project's `experiments` folder, outside this repository, together with its result files. It needs the Python prototype only to describe the videos, not to encode or measure them.

## 1. File size

![The same video as STLR and as MP4](images/1_same_video_stlr_vs_mp4.png)

| Video | STLR | Best-tuned MP4 | Typical MP4 | STLR pictures | Best-tuned MP4 video | Audio (same in both) |
|---|---|---|---|---|---|---|
| Recorded lecture, 5.7 min, 20 slides | **3.7 MB** | 5.3 MB (1.4×) | 8.2 MB (2.2×) | 0.34 MB | 1.9 MB (5.8×) | 3.3 MB |
| Software tutorial, 5.7 min, 10 screenshots | **3.6 MB** | 4.8 MB (1.3×) | 8.7 MB (2.4×) | 0.27 MB | 1.5 MB (5.5×) | 3.3 MB |
| Explainer, 3.3 min, 4 diagrams with zoom and pan | **2.5 MB** | 20.0 MB (8.0×) | 20.0 MB (8.0×) | 0.58 MB | 17.9 MB (31×) | 1.9 MB |
| Photo slideshow, 2.9 min, 18 photos | **30.6 MB** | 58.1 MB (1.9×) | 58.1 MB (1.9×) | 28.9 MB | 56.3 MB (1.9×) | 1.7 MB |
| Video podcast, 10.7 min, a cover and 4 chapter cards | **7.0 MB** | 7.5 MB (1.1×) | 23.8 MB (3.4×) | 0.85 MB | 1.3 MB (1.6×) | 6.2 MB |

The numbers in brackets say how many times larger the MP4 is than the STLR file.

- **The pictures always take less space in STLR**: 1.6 to 31 times less than the best-tuned MP4's video stream.
- **How much the whole file shrinks depends on the audio.** In the narrated lecture, tutorial and podcast, the voice is most of the file, so against a best-tuned MP4 the whole file is only 1.1 to 1.4 times smaller. Against a typical 30 fps export it is 2.2 to 3.4 times smaller.
- **Motion over a reused picture gives the largest gain.** The explainer zooms and pans across 4 diagrams for 3.3 minutes. The MP4 encodes every one of those moving frames; STLR stores the 4 pictures and a few numbers per scene.

## 2. Quality

![Picture quality: STLR vs MP4](images/3_quality_vs_original.png)

| Video | STLR | Best-tuned MP4 | Typical MP4 |
|---|---|---|---|
| Recorded lecture | **exact** | 41.2 dB | 42.9 dB |
| Software tutorial | **exact** | 43.8 dB | 43.4 dB |
| Explainer | **exact** | 41.5 dB | 41.5 dB |
| Photo slideshow | **58.1 dB** | 37.1 dB | 37.1 dB |
| Video podcast | **42.6 dB** | 40.0 dB | 40.5 dB |

In every video the STLR file is both smaller and closer to the original pictures. Slides, screenshots and diagrams are stored losslessly, so their frames are pixel for pixel the same as the source. Photos and the grainy podcast cards are stored as JPEG at quality 90, which is why those two are not exact.

## 3. More slides, same number of scenes

![STLR grows with the number of different slides](images/2_size_vs_unique_pictures.png)

A narrated lecture of 7.7 minutes with 48 scenes, showing between 4 and 48 different slides:

| Different slides | STLR | Best-tuned MP4 | Typical MP4 |
|---|---|---|---|
| 4 | 4.54 MB | 5.23 MB | 9.72 MB |
| 8 | 4.61 MB | 5.82 MB | 9.64 MB |
| 16 | 4.74 MB | 5.82 MB | 9.66 MB |
| 32 | 5.03 MB | 5.85 MB | 9.74 MB |
| 48 | 5.32 MB | 5.88 MB | 9.83 MB |

Each extra slide adds about 18 KB to the STLR file. The MP4 hardly changes, because H.264 encodes every one of the 48 scenes again whether its slide is new or not. The narration is 4.5 MB in every file.

## 4. Short demos

![Short demos](images/4_short_demos.png)

Six clips of 10 to 16 seconds, each with narration, compared with the best-tuned MP4:

| Demo | Picture uses / stored | STLR | Best-tuned MP4 | Pictures smaller by | Whole file smaller by |
|---|---|---|---|---|---|
| Explainer zoom: 1 diagram, 5 scenes | 5 / 1 | 199 KB | 1,730 KB | 13.8× | 8.7× |
| Storyboard animatic: 5 panels with pans | 5 / 5 | 837 KB | 1,657 KB | 2.1× | 2.0× |
| Product ad: fast cuts between 3 cards | 8 / 3 | 272 KB | 432 KB | 1.8× | 1.6× |
| Lecture slides: the overview slide comes back | 5 / 4 | 275 KB | 369 KB | 1.6× | 1.3× |
| Pace cuts: a cut every second | 10 / 4 | 639 KB | 948 KB | 1.5× | 1.5× |
| Photo slideshow: 4 photos, none reused | 4 / 4 | 2,665 KB | 3,307 KB | 1.2× | 1.2× |

## 5. Photos at each tier

![Photos: what each tier stores](images/5_photo_tiers.png)

The photo slideshow (18 photos, 40.0 MB of source files, none reused) written at each tier:

| Tier | Screens | Picture data |
|---|---|---|
| 0 | 720p class | 12.0 MB |
| 1 | 1080p class | 28.9 MB |
| 2 | 4K class | 40.0 MB (the photos, unchanged) |

The best-tuned 1080p MP4 needs 56.3 MB of video for the same slideshow. At tier 1 each photo is kept larger than a 1080p screen (about 1.6 MB per photo), because the slow zooms need the extra pixels.

## Where STLR helps little

- **Narrated still slides against a carefully tuned MP4.** The pictures shrink 5 to 6 times, but the voice is most of the file.
- **Photos shown once each.** The only saving is storing each photo at the size it is shown: about half in the 3-minute slideshow, a fifth in the short photo demo.
- **Camera footage or continuous animation.** That is not what the format is for; use a video codec.

## Limits of these numbers

- The pictures and narration are generated (drawn by a script, spoken by text-to-speech), chosen to look like each kind of video. Real videos will vary.
- The MP4s use one encoder (x264) at one quality setting (CRF 23). Newer codecs such as HEVC and AV1 make the MP4 side smaller.
- Captions add a few KB to each file (WebVTT in STLR, a text track in the MP4) and do not change the comparison.
