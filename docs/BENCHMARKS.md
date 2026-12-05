# Benchmarks

Measured on 5 December 2026 with the code in this repository, on one laptop (Intel Core i5-12500H, 16 threads, 16 GB) with the default of 8 threads: the Rust encoder (`stlr build`) and the MP4 exporter (`stlr to-mp4`). [All charts on one sheet](images/stlr_results_sheet.png).

## How the numbers were made

**The videos.** Five kinds of video that STLR is meant for, each 3 to 11 minutes long: a recorded lecture (20 slides), a software tutorial (10 screenshots), an explainer (4 diagrams with zoom and pan), a photo slideshow (18 photos of 2 to 3 MB each, with slow pans and zooms and cross-fades) and a video podcast (a cover and 4 chapter cards). The pictures are drawn by a script, so anyone can make them again and no licences are involved. Each video has a narration made with the computer's text-to-speech voice, and the scenes change where the narration moves to its next line of two or three sentences. Captions follow the same lines (the photo slideshow has none).

**The STLR file.** The script describes each video as a [project JSON](PROJECT.md): which picture to show, when, and where. `stlr build` turns it into an STLR file at tier 1 (1080p class). The narration is encoded once to AAC at 128 kbit/s and stored in the file unchanged, and the captions are stored as a WebVTT track.

**The MP4 files.** `stlr to-mp4` draws every frame of the STLR file and gives them to ffmpeg, which encodes H.264 with x264 at CRF 23, a common default, on the same 8 threads. It copies the same AAC bytes into the MP4 and turns the captions into an MP4 text track. So both files show the same frames and carry the same audio; only the way the pictures are stored differs. Two MP4s are made from each video:

- **Typical**: a constant 30 frames per second, as most editors export.
- **Tuned**: x264 at CRF 23 with a variable frame rate, where a still scene is one long frame. It is the smallest of the H.264 settings tried here, not the smallest MP4 possible: other quality settings trade size against quality, and newer codecs are smaller (section 9).

**Sizes.** The STLR picture size is the sum of the stored pictures. The MP4 video size is the sum of the video packets, read with ffprobe. The audio is counted separately, and a check stops the run if the audio in the two files differs by more than a few percent (it is the same bytes; only container overhead differs).

**Quality.** A reference copy of each video is built from the original pictures, kept lossless and at up to twice the screen size (tier 2, never larger than the source), and drawn by the Rust renderer. Up to 10 frames, from the middle of scenes spread over the video, are compared with the same frames from the STLR file and from each MP4 (decoded by ffmpeg). Two scores are given. PSNR, in decibels, is worked out from the average error over all the compared frames: higher is closer to the original, about 37 dB and above looks the same to the eye, and "exact" means every pixel of every frame is identical. SSIM compares local structure, closer to how the eye judges: 1 means identical, and it is averaged over the frames.

**The other tests.** The same steps are used for a lecture with 48 scenes and 4 to 48 different slides, for the photo slideshow at each tier, and for six short demos of about 10 seconds each.

**Where it runs.** The script that makes the pictures, the narration and the measurements is in the project's `experiments` folder, outside this repository, together with its result files. The five longer videos are still described through the Python prototype's interface; nothing is encoded or measured with it. The short demos are written as project JSON files and built with `stlr build`.

## 1. File size

![The same video as STLR and as MP4](images/1_same_video_stlr_vs_mp4.png)

| Video | STLR | Tuned MP4 | Typical MP4 | STLR pictures | Tuned MP4 video | Audio (same in both) |
|---|---|---|---|---|---|---|
| Recorded lecture, 5.7 min, 20 slides | **3.7 MB** | 5.3 MB (1.4×) | 8.2 MB (2.2×) | 0.34 MB | 2.0 MB (5.8×) | 3.3 MB |
| Software tutorial, 5.7 min, 10 screenshots | **3.6 MB** | 4.8 MB (1.3×) | 8.7 MB (2.4×) | 0.27 MB | 1.4 MB (5.4×) | 3.3 MB |
| Explainer, 3.3 min, 4 diagrams with zoom and pan | **2.5 MB** | 20.0 MB (8.0×) | 20.0 MB (8.0×) | 0.58 MB | 17.9 MB (31×) | 1.9 MB |
| Photo slideshow, 2.9 min, 18 photos | **30.6 MB** | 58.2 MB (1.9×) | 58.2 MB (1.9×) | 28.9 MB | 56.4 MB (1.9×) | 1.7 MB |
| Video podcast, 10.7 min, a cover and 4 chapter cards | **7.0 MB** | 7.5 MB (1.1×) | 23.8 MB (3.4×) | 0.85 MB | 1.3 MB (1.6×) | 6.2 MB |

The numbers in brackets say how many times larger the MP4 is than the STLR file.

- **The pictures always take less space in STLR**: 1.6 to 31 times less than the tuned MP4's video stream.
- **How much the whole file shrinks depends on the audio.** In the narrated lecture, tutorial and podcast, the voice is most of the file, so against a tuned MP4 the whole file is only 1.1 to 1.4 times smaller. Against a typical 30 fps export it is 2.2 to 3.4 times smaller.
- **Motion over a reused picture gives the largest gain.** The explainer zooms and pans across 4 diagrams for 3.3 minutes. The MP4 encodes every one of those moving frames; STLR stores the 4 pictures and a few numbers per scene.

## 2. Quality

![Picture quality: STLR vs MP4](images/3_quality_vs_original.png)

| Video | STLR (PSNR, SSIM) | Tuned MP4 | Typical MP4 |
|---|---|---|---|
| Recorded lecture | **exact** | 41.2 dB, 0.996 | 42.8 dB, 0.998 |
| Software tutorial | **exact** | 43.8 dB, 0.998 | 43.4 dB, 0.998 |
| Explainer | **exact** | 41.4 dB, 0.984 | 41.4 dB, 0.985 |
| Photo slideshow | **42.0 dB, 0.971** | 37.1 dB, 0.926 | 37.1 dB, 0.926 |
| Video podcast | **42.6 dB, 0.954** | 40.0 dB, 0.947 | 40.4 dB, 0.951 |

In every video the STLR file is both smaller and closer to the original pictures. Slides, screenshots and diagrams are stored losslessly, so their frames are pixel for pixel the same as the source. Photos and the grainy podcast cards are stored as JPEG at quality 90, which is why those two are not exact.

## 3. More slides, same number of scenes

![STLR grows with the number of different slides](images/2_size_vs_unique_pictures.png)

A narrated lecture of 7.7 minutes with 48 scenes, showing between 4 and 48 different slides:

| Different slides | STLR | Tuned MP4 | Typical MP4 |
|---|---|---|---|
| 4 | 4.54 MB | 5.21 MB | 9.69 MB |
| 8 | 4.61 MB | 5.81 MB | 9.67 MB |
| 16 | 4.74 MB | 5.82 MB | 9.66 MB |
| 32 | 5.03 MB | 5.84 MB | 9.71 MB |
| 48 | 5.32 MB | 5.87 MB | 9.82 MB |

Each extra slide adds about 18 KB to the STLR file. The MP4 hardly changes, because H.264 encodes every one of the 48 scenes again whether its slide is new or not. The narration is 4.5 MB in every file.

## 4. Short demos

![Short demos](images/4_short_demos.png)

Six clips of 9 to 16 seconds, each with narration, compared with the tuned MP4:

| Demo | Picture uses / stored | STLR | Tuned MP4 | Pictures smaller by | Whole file smaller by |
|---|---|---|---|---|---|
| Explainer zoom: 1 diagram, 5 scenes | 5 / 1 | 199 KB | 1,346 KB | 10.6× | 6.8× |
| Storyboard animatic: 5 panels with pans | 5 / 5 | 837 KB | 1,649 KB | 2.1× | 2.0× |
| Product ad: fast cuts between 3 cards | 7 / 3 | 272 KB | 428 KB | 1.7× | 1.6× |
| Lecture slides: the overview slide comes back | 5 / 4 | 275 KB | 369 KB | 1.6× | 1.3× |
| Pace cuts: a cut every second | 10 / 4 | 639 KB | 948 KB | 1.5× | 1.5× |
| Photo slideshow: 4 photos, none reused | 4 / 4 | 2,665 KB | 3,309 KB | 1.2× | 1.2× |

## 5. Photos at each tier

![Photos: what each tier stores](images/5_photo_tiers.png)

The photo slideshow (18 photos, 40.0 MB of source files, none reused) written at each tier:

| Tier | Screens | Picture data |
|---|---|---|
| 0 | 720p class | 12.0 MB |
| 1 | 1080p class | 28.9 MB |
| 2 | 4K class | 40.0 MB (the photos, unchanged) |

The tuned 1080p MP4 needs 56.4 MB of video for the same slideshow. At tier 1 each photo is kept larger than a 1080p screen (about 1.6 MB per photo), because the slow zooms need the extra pixels.

## 6. Longer videos

![File size by video length](images/6_size_vs_length.png)

The videos above are 3 to 11 minutes long, so the files are only a few MB. Longer videos were worked out from the costs already measured, not encoded one by one:

- An MP4 grows in step with length: every minute adds the same amount of video and audio.
- An STLR file adds the same audio per minute, plus the size of each new picture. Moving or showing a picture again adds only a few bytes to the timeline.

That gives two bounds, and a real video sits between them:

- **New pictures keep coming at the measured rate** (solid lines). STLR grows in step with the MP4, so the ratio stays where it was measured. A 60-minute lecture is about 39 MB as STLR and 56 MB as a tuned MP4.
- **No new pictures, the video cuts back to the same ones** (dashed lines). The picture cost stays fixed while the MP4 keeps growing, so the ratio rises towards a ceiling. The ceiling is the MP4's size per minute divided by the audio's: about 10.4× for the explainer and 1.6× for the lecture.

| Video | Ratio as measured | Ceiling with full reuse | Saved at 60 min | Saved at 120 min |
|---|---|---|---|---|
| Explainer, zoom and pan | 8.0× | 10.4× | 317 MB | 634 MB |
| Recorded lecture | 1.4× | 1.6× | 17 MB | 35 MB |
| Software tutorial | 1.3× | 1.4× | 12 MB | 25 MB |
| Video podcast | 1.1× | about 1.0× (measured at 30 min) | (not worked out) | (not worked out) |
| Photo slideshow, each photo once | 1.9× | (does not apply) | 568 MB | 1,136 MB |

The "saved" columns use the smaller bound, where new pictures keep coming. The right chart has both axes on a log scale, so a straight line means the same MB saved every minute. Each kind saves its own fixed amount per minute (5.3 MB for the explainer, 0.29 MB for the lecture), so the lines are parallel.

What this means:

- **STLR is smaller from the start.** Even the 10-second demos are 1.2 to 6.8 times smaller. There is no length at which it begins to pay off.
- **Length alone does not raise the ratio; reuse does.** The space saved grows in step with length, so a long video saves many more MB than a short one at the same ratio.
- **Narration sets the ceiling.** The audio is the same in both files, so the more of the file it fills, the closer both get to the audio's size. Without narration, the whole file shrinks as much as the pictures do (1.6 to 31 times, section 1).

Three long videos were then encoded to check the model:

| Check | STLR, predicted / measured | Tuned MP4, predicted / measured | Ratio, predicted / measured |
|---|---|---|---|
| Recorded lecture, 30 min, new slides keep coming | 19.8 / 19.9 MB | 28.6 / 29.1 MB | 1.44× / 1.46× |
| Explainer, 20 min, new diagrams keep coming | 14.8 / 15.1 MB | 117.9 / 117.9 MB | 7.97× / 7.79× |
| Video podcast, 30 min, the same 5 cards | 18.2 / 18.3 MB | 21.1 / 18.5 MB | 1.16× / 1.01× |

The lecture and explainer land within 2%. The podcast does not: when one card stays on screen for minutes with no cuts, a tuned MP4 with a variable frame rate also costs almost nothing per minute, so both files end up close to the size of the audio. The ceiling above therefore holds only for videos that keep cutting back to earlier pictures. The chart shows the podcast as measured points only.

## 7. Time to make and to play

![Time to make the file](images/7_time_to_make.png)

Time was recorded in the same runs, on the laptop above, with `stlr build` and `stlr to-mp4` on 8 threads. "Make STLR" is `stlr build`, from the project JSON to the finished file, with the narration already converted to AAC. "Export MP4" is `stlr to-mp4`, which draws every frame and encodes it with x264. Any MP4 export has to do that work; STLR compresses each picture once and writes the timeline.

| Video | Length | Make STLR | Export tuned MP4 | Export typical MP4 |
|---|---|---|---|---|
| Recorded lecture | 5.7 min | 0.6 s | 26 s | 52 s |
| Software tutorial | 5.7 min | 0.4 s | 34 s | 60 s |
| Explainer, zoom and pan | 3.3 min | 0.1 s | 85 s | 84 s |
| Photo slideshow | 2.9 min | 1.2 s | 133 s | 131 s |
| Video podcast | 10.7 min | 0.5 s | 47 s | 132 s |

- **Making the file takes about a second or less; exporting the MP4 takes 26 seconds to over 2 minutes.** The gap is widest where the MP4 has many moving frames to encode (zoom, pan, photos) and narrowest for still slides.
- **The STLR time follows the pictures, not the length.** It grows with the number and size of the pictures: the 30-minute lecture with 107 slides took 3.5 s, the 20-minute explainer with 25 diagrams 0.1 s. The MP4 time grows with every minute: 3.3 to 10.6 minutes for those videos.
- **Playback costs the same or less.** In the web player in Edge, playing used 11 to 27% of one CPU core against 20 to 30% for the same video as MP4, and seeking took 11 to 96 ms against 210 to 244 ms ([development record](DEVELOPMENT.md)).

### 8 threads against all 16

The same benchmarks were first run with STLR drawing on all 16 threads and x264 on its own default, which on this laptop is 24 threads (1.5 per thread of the processor). With 8 threads for both:

- **STLR files are identical.** The same bytes come out with any thread count.
- **MP4 sizes are the same within 0.5%,** except on a very short clip. The 12-second zoom demo went from 1,730 KB to 1,346 KB, 22% smaller, at the same quality (41.0 against 41.1 dB). x264 compresses less well the more threads it splits a short video over.
- **Quality is the same,** within 0.2 dB everywhere.
- **Export time is mixed.** The three 30-minute videos took 5 to 26% longer (the typical lecture MP4 308 s against 346 s). The shorter ones went both ways, from 55% faster (the podcast's tuned MP4, 103 s against 47 s) to 34% slower (the tutorial's tuned MP4, 25 s against 34 s). Times on one laptop also vary from run to run.
- **The other 8 threads stay free** for other work while a build or export runs.

## 8. Storing STLR instead of MP4

An MP4 made from an STLR file with `stlr to-mp4` has the same frames every time. A video library can therefore keep only the STLR files and export an MP4 when a platform needs an upload, then delete it.

| Video | Stored as STLR | Tuned MP4 | Typical MP4 | Time to export the tuned MP4 |
|---|---|---|---|---|
| Recorded lecture | 3.7 MB | 5.3 MB (31% less) | 8.2 MB (55% less) | 26 s |
| Software tutorial | 3.6 MB | 4.8 MB (25% less) | 8.7 MB (58% less) | 34 s |
| Explainer, zoom and pan | 2.5 MB | 20.0 MB (87% less) | 20.0 MB (87% less) | 85 s |
| Photo slideshow | 30.6 MB | 58.2 MB (47% less) | 58.2 MB (47% less) | 133 s |
| Video podcast | 7.0 MB | 7.5 MB (6% less) | 23.8 MB (70% less) | 47 s |
| **All five** | **47.4 MB** | 95.8 MB (50% less) | 118.8 MB (60% less) | |

The percentages say how much less space the STLR file needs than that MP4.

- **The saving follows the kind of video.** It is largest for zoom and pan (the explainer) and smallest for narrated stills, where the audio is most of the file.
- **The cost is time.** Each upload needs an export first: 26 seconds to just over 2 minutes for these videos on one laptop. Exporting grows with length, so a 60-minute zoom-heavy video takes tens of minutes. Keeping STLR pays off most for an archive where uploads are occasional.
- **Nothing is lost by converting later.** The MP4 is made from the same frames whenever it is exported. Only the MP4's own compression (H.264 at CRF 23 here) lowers its quality, as it would for any export.

## 9. Against HEVC and AV1

The MP4s above use H.264, the codec every device plays. Newer codecs compress much better. Each video was also encoded as HEVC (x265, CRF 28) and AV1 (libaom, CRF 30, `cpu-used` 6), the usual "good quality" settings for each, from a near-lossless export of the same frames with the variable frame rate of the tuned MP4. The audio is the same in every file.

Picture data and its quality against the original pictures:

| Video | STLR pictures | H.264, tuned | HEVC (x265) | AV1 (libaom) |
|---|---|---|---|---|
| Recorded lecture | **0.34 MB**, exact | 1.96 MB, 41.2 dB | 1.47 MB, 40.0 dB | 1.32 MB, 42.6 dB |
| Software tutorial | **0.27 MB**, exact | 1.44 MB, 43.8 dB | 0.71 MB, 38.6 dB | 0.30 MB, 43.8 dB |
| Explainer, zoom and pan | **0.58 MB**, exact | 17.93 MB, 41.4 dB | 4.91 MB, 40.8 dB | 3.70 MB, 42.0 dB |
| Photo slideshow | 28.93 MB, 42.0 dB | 56.35 MB, 37.1 dB | 16.60 MB, 35.7 dB | **10.71 MB**, 37.4 dB |
| Video podcast | 0.85 MB, 42.6 dB | 1.33 MB, 40.0 dB | 0.12 MB, 39.5 dB | **0.11 MB**, 39.8 dB |

Whole files:

| Video | STLR | H.264, tuned | HEVC | AV1 |
|---|---|---|---|---|
| Recorded lecture | **3.7 MB** | 5.3 MB | 4.8 MB | 4.7 MB |
| Software tutorial | **3.6 MB** | 4.8 MB | 4.1 MB | **3.6 MB** |
| Explainer, zoom and pan | **2.5 MB** | 20.0 MB | 7.0 MB | 5.7 MB |
| Photo slideshow | 30.6 MB | 58.2 MB | 18.4 MB | **12.5 MB** |
| Video podcast | 7.0 MB | 7.5 MB | **6.3 MB** | **6.3 MB** |

- **Zoom and pan keep a clear lead.** The explainer's pictures are 6 to 9 times smaller than in HEVC or AV1, because every moving frame still has to be encoded.
- **Slides keep a lead, and stay exact.** The lecture's pictures are about 4 times smaller than in AV1. For the tutorial AV1 comes close in size (0.30 MB against 0.27 MB), but its text is not exact.
- **Photos and long still cards favour the new codecs on size.** AV1 stores the slideshow in 10.7 MB against STLR's 28.9 MB, and the podcast's cards in 0.11 MB against 0.85 MB. STLR keeps more detail there (42.0 against 37.4 dB for the photos, 42.6 against 39.8 dB for the podcast), so this is not the same quality; storing the photos at tier 0 (12.0 MB, section 5) brings the slideshow close to AV1's size.
- **Reach.** H.264 plays everywhere; HEVC and AV1 do not play on every device, especially older ones.

## 10. Starting over a slow connection

The web player was timed in Edge on two throttled connections, opening each file over HTTP: until the first frame is on screen, and until the video plays with its sound. The MP4s are the tuned ones, played by Edge's own `<video>`. Each value is the median of 3 runs (`player/tests/first_frame.py`, 4 December 2026).

| Video | First frame, 4G | First frame, 3G | Plays, 4G | Plays, 3G |
|---|---|---|---|---|
| Recorded lecture | **0.27 s** / 0.43 s | **0.69 s** / 1.64 s | 3.5 s / **0.5 s** | 17.9 s / **1.7 s** |
| Explainer, zoom and pan | 0.57 s / 0.44 s | 1.60 s / 1.65 s | 2.6 s / **0.5 s** | 11.7 s / **1.7 s** |
| Photo slideshow | 1.73 s / **0.69 s** | 8.07 s / **3.15 s** | 4.7 s / **0.8 s** | 23.5 s / **3.2 s** |
| Video podcast | 0.61 s / 0.61 s | **1.84 s** / 2.65 s | 6.6 s / **0.7 s** | 34.3 s / **2.7 s** |

STLR first, MP4 second. 4G: 9 Mbit/s, 170 ms round trip. 3G: 1.6 Mbit/s, 300 ms.

- **The first frame comes as fast as the MP4's, or faster,** except for photos. The player fetches only the header, the index, the timeline and the first frame's pictures. A photo slideshow has to fetch a whole first photo (about 1.6 MB), where the MP4 starts with one smaller, rougher keyframe.
- **Playback with sound starts much later.** The audio track is stored as a whole file inside the STLR file, and the player downloads all of it before playing: 6.2 MB for the podcast, 34 seconds on 3G. An MP4 streams its audio. Streaming the stored audio (decoding it in parts as it arrives) is the fix; it is not done yet.

## 11. Real lectures

Three segments of MIT OpenCourseWare's *Introduction to Probability* (RES.6-012, John Tsitsiklis, licensed CC BY-NC-SA). Each is a slide screencast with the lecturer's voice and live handwriting on the slides, published as a 640×360 MP4.

The original slides and ink are not available, only MIT's MP4, so the STLR files were rebuilt from it (`experiments/bench_real.py`):

- The video was sampled every half second. Whenever the picture changed (a new slide, or new ink), the finished state became one picture. Handwriting therefore appears in steps of up to half a second, not stroke by stroke.
- The pictures come from the MP4's decoded frames, so they keep its compression. A file made from the original slides would be sharper.
- The audio is the MP4's own AAC stream and the subtitles are the course's `.srt` files, copied unchanged.

| Segment | Length | Pictures | MIT's MP4 | STLR | MP4 video | STLR pictures | STLR against the MP4's frames (all moments / lowest) |
|---|---|---|---|---|---|---|---|
| L01-02 | 5.6 min | 291 | 9.6 MB | **4.8 MB** (2.0×) | 6.4 MB | **1.9 MB** (3.4×) | 39.6 / 35.5 dB |
| L02-02 | 9.0 min | 498 | 10.9 MB | **6.8 MB** (1.6×) | 5.9 MB | **2.1 MB** (2.7×) | 43.6 / 36.9 dB |
| L03-02 | 8.0 min | 580 | 14.2 MB | **11.5 MB** (1.2×) | 9.8 MB | **7.4 MB** (1.3×) | 38.2 / 33.8 dB |

The quality column compares STLR frames with the MP4's frames at 40 moments. The lowest values fall mid-stroke, where the STLR frame is up to half a second behind the ink.

- **Even rebuilt from an already small MP4** (81 to 157 kbit/s of video), the STLR file is 1.2 to 2 times smaller. The segment with the most writing gains least.
- **Handwriting is the costly part.** Every half second of writing is a new picture. Grouping the ink until the writing pauses (3 seconds) cut the pictures to 16 to 34 and the files to 3.0 to 5.1 MB, but showed ink before it was written: down to 23 dB at the worst moment. A tool that records the ink as it is drawn could store it far more cheaply than whole pictures; STLR has no way to describe strokes today.

## 12. Other formats for timed pictures

Formats that also store pictures with timing, on the same five videos. Each was made at its usual "good quality" setting:

- **ZIP of the originals:** the original pictures, the project JSON and the tracks, zipped (deflate). This is STLR's idea with no format around it.
- **Animated WebP** (libwebp, quality 80) and **AVIF sequence** (libaom AV1, CRF 30): image formats with per-frame timing. Neither can hold audio.
- **VP9** (libvpx, CRF 33, variable frame rate): the open web video codec.

The three frame formats were made like section 9, from a near-lossless export of the STLR file, so a still scene is one long frame. Their totals add the same audio and caption bytes the STLR file holds. Quality is PSNR against the original pictures, as in section 2 (`experiments/bench_formats.py`).

Whole file and its quality:

| Video | STLR | ZIP of originals | Animated WebP | AVIF sequence | VP9 |
|---|---|---|---|---|---|
| Recorded lecture | **3.67 MB**, exact | 4.23 MB, exact | 12.28 MB, 41.8 dB | 4.66 MB, 42.6 dB | 8.77 MB, 42.4 dB |
| Software tutorial | **3.61 MB**, exact | 4.18 MB, exact | 5.12 MB, 42.6 dB | 3.64 MB, 43.8 dB | 6.09 MB, 43.3 dB |
| Explainer, zoom and pan | 2.51 MB, exact | **2.46 MB**, exact | 214.47 MB, 42.3 dB | 5.66 MB, 42.0 dB | 9.20 MB, 41.2 dB |
| Photo slideshow | 30.62 MB, 42.0 dB | 41.68 MB, exact | 891.42 MB, 36.1 dB | **12.42 MB**, 37.4 dB | 28.22 MB, 36.6 dB |
| Video podcast | 7.03 MB, 42.6 dB | 16.98 MB, exact | 7.64 MB, 39.9 dB | **6.30 MB**, 39.8 dB | 6.61 MB, 40.0 dB |

Time to make (seconds; for the frame formats, the encode alone, from the near-lossless export):

| Video | STLR (`stlr build`) | ZIP | Animated WebP | AVIF sequence | VP9 |
|---|---|---|---|---|---|
| Recorded lecture | 0.6 | 0.3 | 102 | 57 | 34 |
| Software tutorial | 0.4 | 0.4 | 19 | 27 | 23 |
| Explainer, zoom and pan | 0.1 | 0.2 | 1,320 | 354 | 135 |
| Photo slideshow | 1.2 | 7.1 | 1,617 | 368 | 176 |
| Video podcast | 0.5 | 2.0 | 32 | 20 | 9 |

- **A ZIP of the originals is exact but larger** where the originals are larger than the video needs: 2.5 MB photos for a 1080p slideshow, full-size PNG cards in the podcast. STLR stores each picture at the size its largest use needs. Where they are already that size (the explainer's four JPEGs), the two are the same size. A ZIP also needs its own player.
- **Animated WebP stores every frame as a whole picture.** That is fine for stills but explodes when something moves: 214 MB for the explainer and 891 MB for the photo pans.
- **AVIF and VP9 are smallest on the photos and the podcast, at lower quality:** AVIF 12.42 MB at 37.4 dB against STLR's 30.62 MB at 42.0 dB, and 39.8 against 42.6 dB on the podcast. They took 9 seconds to about 6 minutes to encode (AVIF on the photos the longest) where STLR took 0.1 to 1.2 seconds. AVIF plays natively on Android 12 and later only, and neither image format holds the audio.

## Where STLR helps little

- **Narrated still slides against a carefully tuned MP4.** The pictures shrink 5 to 6 times, but the voice is most of the file.
- **Photos shown once each.** The only saving is storing each photo at the size it is shown: about half in the 3-minute slideshow, a fifth in the short photo demo.
- **Camera footage or continuous animation.** That is not what the format is for; use a video codec.

## Limits of these numbers

- Sections 1 to 10 and 12 use generated pictures and narration (drawn by a script, spoken by text-to-speech), chosen to look like each kind of video. Section 11 uses three real lecture segments.
- Sections 1 to 8 compare with H.264 (x264, CRF 23). Section 9 adds HEVC and AV1, and section 12 other formats, at one setting each; other settings trade size against quality differently.
- Captions add a few KB to each file (WebVTT in STLR, a text track in the MP4) and do not change the comparison.
