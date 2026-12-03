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

## 6. Longer videos

![File size by video length](images/6_size_vs_length.png)

The videos above are 3 to 11 minutes long, so the files are only a few MB. Longer videos were worked out from the costs already measured, not encoded one by one:

- An MP4 grows in step with length: every minute adds the same amount of video and audio.
- An STLR file adds the same audio per minute, plus the size of each new picture. Moving or showing a picture again adds only a few bytes to the timeline.

That gives two bounds, and a real video sits between them:

- **New pictures keep coming at the measured rate** (solid lines). STLR grows in step with the MP4, so the ratio stays where it was measured. A 60-minute lecture is about 39 MB as STLR and 56 MB as a best-tuned MP4.
- **No new pictures, the video cuts back to the same ones** (dashed lines). The picture cost stays fixed while the MP4 keeps growing, so the ratio rises towards a ceiling. The ceiling is the MP4's size per minute divided by the audio's: about 10.4× for the explainer and 1.6× for the lecture.

| Video | Ratio as measured | Ceiling with full reuse | Saved at 60 min | Saved at 120 min |
|---|---|---|---|---|
| Explainer, zoom and pan | 8.0× | 10.4× | 317 MB | 634 MB |
| Recorded lecture | 1.4× | 1.6× | 17 MB | 34 MB |
| Software tutorial | 1.3× | 1.4× | 13 MB | 25 MB |
| Video podcast | 1.1× | about 1.0× (measured at 30 min) | (not worked out) | (not worked out) |
| Photo slideshow, each photo once | 1.9× | (does not apply) | 567 MB | 1,134 MB |

The "saved" columns use the smaller bound, where new pictures keep coming.

What this means:

- **STLR is smaller from the start.** Even the 10-second demos are 1.2 to 8.7 times smaller. There is no length at which it begins to pay off.
- **Length alone does not raise the ratio; reuse does.** The space saved grows in step with length, so a long video saves many more MB than a short one at the same ratio.
- **Narration sets the ceiling.** The audio is the same in both files, so the more of the file it fills, the closer both get to the audio's size. Without narration, the whole file shrinks as much as the pictures do (1.6 to 31 times, section 1).

Three long videos were then encoded to check the model:

| Check | STLR, predicted / measured | Best-tuned MP4, predicted / measured | Ratio, predicted / measured |
|---|---|---|---|
| Recorded lecture, 30 min, new slides keep coming | 19.8 / 19.9 MB | 28.6 / 29.1 MB | 1.44× / 1.46× |
| Explainer, 20 min, new diagrams keep coming | 14.8 / 15.1 MB | 117.9 / 117.9 MB | 7.97× / 7.79× |
| Video podcast, 30 min, the same 5 cards | 18.2 / 18.3 MB | 21.1 / 18.5 MB | 1.16× / 1.01× |

The lecture and explainer land within 2%. The podcast does not: when one card stays on screen for minutes with no cuts, a tuned MP4 with a variable frame rate also costs almost nothing per minute, so both files end up close to the size of the audio. The ceiling above therefore holds only for videos that keep cutting back to earlier pictures. The chart shows the podcast as measured points only.

## 7. Time to make and to play

![Time to make the file](images/7_time_to_make.png)

Time was recorded in the same runs, on one laptop (Intel Core i5-12500H, 16 threads, 16 GB). "Make STLR" is `stlr build`, from start to the finished file; it may also include converting the narration to AAC the first time, so it is if anything too high. "Export MP4" is `stlr to-mp4`, which draws every frame and encodes it with x264. Any MP4 export has to do that work; STLR compresses each picture once and writes the timeline.

| Video | Length | Make STLR | Export best-tuned MP4 | Export typical MP4 |
|---|---|---|---|---|
| Recorded lecture | 5.7 min | 3.4 s | 27 s (8×) | 47 s (14×) |
| Software tutorial | 5.7 min | 3.4 s | 25 s (7×) | 49 s (14×) |
| Explainer, zoom and pan | 3.3 min | 1.8 s | 101 s (56×) | 89 s (49×) |
| Photo slideshow | 2.9 min | 2.5 s | 217 s (87×) | 209 s (84×) |
| Video podcast | 10.7 min | 9.8 s | 103 s (11×) | 175 s (18×) |

- **Making the file is 7 to 87 times faster.** The gap is widest where the MP4 has many moving frames to encode (zoom, pan, photos) and narrowest for still slides.
- **The STLR time follows the pictures, not the length.** It grows with the number and size of the pictures. The MP4 time grows with every minute.
- **Playback costs the same or less.** In the web player in Edge, playing used 11 to 27% of one CPU core against 20 to 30% for the same video as MP4, and seeking took 11 to 96 ms against 210 to 244 ms ([development record](DEVELOPMENT.md)).

## 8. Storing STLR instead of MP4

An MP4 made from an STLR file with `stlr to-mp4` has the same frames every time. A video library can therefore keep only the STLR files and export an MP4 when a platform needs an upload, then delete it.

| Video | Stored as STLR | Best-tuned MP4 | Typical MP4 | Time to export the best-tuned MP4 |
|---|---|---|---|---|
| Recorded lecture | 3.7 MB | 5.3 MB (31% less) | 8.2 MB (55% less) | 27 s |
| Software tutorial | 3.6 MB | 4.8 MB (25% less) | 8.7 MB (58% less) | 25 s |
| Explainer, zoom and pan | 2.5 MB | 20.0 MB (87% less) | 20.0 MB (87% less) | 101 s |
| Photo slideshow | 30.6 MB | 58.1 MB (47% less) | 58.1 MB (47% less) | 217 s |
| Video podcast | 7.0 MB | 7.5 MB (7% less) | 23.8 MB (70% less) | 103 s |
| **All five** | **47.4 MB** | 95.7 MB (50% less) | 118.7 MB (60% less) | |

The percentages say how much less space the STLR file needs than that MP4.

- **The saving follows the kind of video.** It is largest for zoom and pan (the explainer) and smallest for narrated stills, where the audio is most of the file.
- **The cost is time.** Each upload needs an export first: 25 seconds to under 4 minutes for these videos on one laptop. Exporting grows with length, so a 60-minute zoom-heavy video takes tens of minutes. Keeping STLR pays off most for an archive where uploads are occasional.
- **Nothing is lost by converting later.** The MP4 is made from the same frames whenever it is exported. Only the MP4's own compression (H.264 at CRF 23 here) lowers its quality, as it would for any export.

## Where STLR helps little

- **Narrated still slides against a carefully tuned MP4.** The pictures shrink 5 to 6 times, but the voice is most of the file.
- **Photos shown once each.** The only saving is storing each photo at the size it is shown: about half in the 3-minute slideshow, a fifth in the short photo demo.
- **Camera footage or continuous animation.** That is not what the format is for; use a video codec.

## Limits of these numbers

- The pictures and narration are generated (drawn by a script, spoken by text-to-speech), chosen to look like each kind of video. Real videos will vary.
- The MP4s use one encoder (x264) at one quality setting (CRF 23). Newer codecs such as HEVC and AV1 make the MP4 side smaller.
- Captions add a few KB to each file (WebVTT in STLR, a text track in the MP4) and do not change the comparison.
