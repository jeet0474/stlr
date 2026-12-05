# Use cases

STLR fits videos made of **still pictures that stay on screen for a while, come back, or move slowly**. The more a picture is reused or moved, the more space STLR saves. The figures below come from [Benchmarks](BENCHMARKS.md) and compare against the tuned MP4.

## Good fit

| Kind of video | Why it fits |
|---|---|
| Explainers that zoom and pan over diagrams | One picture serves many moving shots. The largest gain measured: 8 times smaller as a whole file. |
| Recorded lectures and narrated slides | Slides come back often, and small text stays exact. Pictures 5.8 times smaller. |
| Software tutorials | The same screens come back, and small interface text stays exact. Pictures 5.4 times smaller. |
| Storyboards, animatics, motion comics | Panels with slow camera moves. Pictures about 2 times smaller in the demo. |
| Video podcasts and audiograms | A few cards for a long time, so the pictures cost almost nothing next to the audio. |
| Product and social videos made from images | Fast cuts between a few product shots. Pictures 1.7 times smaller in the demo. |
| Videos made by software (templates, scripts, AI tools) | The tool already has the pictures and the timing, so it can write STLR directly instead of rendering every frame. |
| Slow or costly connections, offline learning | Smaller files: each picture is in the file once, however often it appears. |
| Storing a video library | Keep the STLR files and export an MP4 only when a platform needs one. The five benchmark videos take half the space of tuned MP4s. |

## Weak fit

| Kind of video | Why |
|---|---|
| Photo slideshows where each photo appears once | The only saving is storing each photo at the size it is shown: about 2 times on the pictures. |
| Mostly audio, compared with a well-tuned MP4 | The audio is most of the file and is the same in both; the whole file shrinks 1.1 to 1.4 times. |

## Not a fit

Camera footage, screen recordings with constant motion, games and live video. Every frame differs there, which is what video codecs are built for.

## Compared with MP4

The figures come from [Benchmarks](BENCHMARKS.md); points without a figure follow from how the format works.

**Where STLR is better**

- **Smaller files, less data.** Pictures take 1.6 to 31 times less space than in a tuned MP4, so a viewer downloads less. A picture shown many times is downloaded once: the web player keeps up to 64 MB of the pictures it has read.
- **Text stays sharp.** Slides, screenshots and diagrams come out pixel for pixel the same as the source, so small text reads well on a phone. The MP4s lose some detail instead (41 to 44 dB against the source).
- **Faster to make.** Building the file took about a second or less, against 26 seconds to over 2 minutes to export the MP4, because no frame is encoded.
- **Faster seeking.** Any moment can be drawn on its own, with no decoding from an earlier keyframe. In the web player, seeks took 11 to 96 ms against 210 to 244 ms for the MP4.
- **Less work while playing.** Between changes the player draws nothing new. The web player used 11 to 27% of one CPU core against 20 to 30% for the MP4. Battery use has not been measured.
- **Shows its first frame before it has all downloaded.** A player fetches only the parts it needs (sound still waits for the whole audio track, see below): opening a 118 MB file over HTTP read 8% of it.
- **Cheap changes.** Fixing a typo on one slide or moving a cut changes one picture or a few numbers. An MP4 has to be exported again.
- **Sharp zoom, several screen sizes.** Pictures can be stored larger than the screen, and one file can hold a 720p, 1080p or 4K class picture set.
- **The pictures stay usable.** Slides and photos can be taken out of the file at their stored quality, for notes, thumbnails or a PDF. Captions and chapters stay text, as in an MP4.

**Where MP4 is better**

- **It plays everywhere.** Phones, TVs, browsers and every video site play MP4. STLR needs the [web player](../player/README.md), the [VLC plugin](../integrations/vlc/README.md) (Windows so far), an [FFmpeg built with its demuxer](../integrations/ffmpeg/README.md) or the library. Course platforms and video sites take MP4 uploads, so for them use `stlr to-mp4`.
- **Hardware decoding.** Almost every device decodes H.264 in a dedicated chip. STLR is drawn in software, which is cheap for still pictures but not yet tested on weak devices.
- **Streaming and platforms.** There is no HLS or DASH packaging, adaptive bitrate or DRM for STLR.
- **Any content.** MP4 stores camera footage, screen recordings and animation. STLR stores still pictures, pans, zooms, fades and rectangles; anything else has to be drawn into a picture first.
- **Existing videos.** STLR is made from the original pictures, which an MP4 no longer has. A slide screencast can be rebuilt approximately from its video, but it keeps the MP4's quality loss ([benchmarks, section 11](BENCHMARKS.md#11-real-lectures)). Video editors cannot export STLR yet.
- **A settled standard.** The STLR format is still a draft (version 2), and files may need rebuilding before version 1.0.
- **Newer codecs on photos and long stills.** AV1 and HEVC store the photo slideshow and the podcast's still cards in less space than STLR, at lower quality ([benchmarks, section 9](BENCHMARKS.md#9-against-hevc-and-av1)). STLR keeps its lead for zoom and pan and for slides.
- **Starting playback on a slow connection.** The first frame shows as fast as an MP4's, but playback with sound waits until the whole audio track has arrived: 18 to 34 seconds on a 3G connection in the benchmarks, against under 3 seconds for MP4 ([benchmarks, section 10](BENCHMARKS.md#10-starting-over-a-slow-connection)).
- **Narration-heavy videos.** The audio is the same in both, so when a voice fills most of the file, a carefully tuned MP4 is only 1.1 to 1.4 times larger.

## Making and playing STLR today

- **Making files.** STLR files are made from the original pictures, by the tool that makes the video: through a [project JSON](PROJECT.md) and `stlr build`, or through the encoder in Rust, C or Python. An existing MP4 no longer holds the original pictures; at best a slide screencast can be rebuilt approximately from its frames.
- **Playing files.** The [web player](../player/README.md) plays them in a browser. VLC plays them with the [plugin](../integrations/vlc/README.md). FFmpeg reads them when built with the [STLR demuxer](../integrations/ffmpeg/README.md); players built on FFmpeg (mpv, Kodi and others) gain support only with such a build, or once the demuxer is part of FFmpeg itself.
- **Where STLR is not supported yet,** `stlr to-mp4` makes an MP4 with the same frames and audio.
