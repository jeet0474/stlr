# Use cases

STLR fits videos made of **still pictures that stay on screen for a while, come back, or move slowly**. The more a picture is reused or moved, the more space STLR saves. The figures below come from [Benchmarks](BENCHMARKS.md) and compare against the best-tuned MP4.

## Good fit

| Kind of video | Why it fits |
|---|---|
| Explainers that zoom and pan over diagrams | One picture serves many moving shots. The largest gain measured: 8 times smaller as a whole file. |
| Recorded lectures and narrated slides | Slides come back often, and small text stays exact. Pictures 5.8 times smaller. |
| Software tutorials | The same screens come back, and small interface text stays exact. Pictures 5.5 times smaller. |
| Storyboards, animatics, motion comics | Panels with slow camera moves. Pictures about 2 times smaller in the demo. |
| Video podcasts and audiograms | A few cards for a long time, so the pictures cost almost nothing next to the audio. |
| Product and social videos made from images | Fast cuts between a few product shots. Pictures 1.8 times smaller in the demo. |
| Videos made by software (templates, scripts, AI tools) | The tool already has the pictures and the timing, so it can write STLR directly instead of rendering every frame. |
| Slow or costly connections, offline learning | Smaller files: each picture is in the file once, however often it appears. |

## Weak fit

| Kind of video | Why |
|---|---|
| Photo slideshows where each photo appears once | The only saving is storing each photo at the size it is shown: about 2 times on the pictures. |
| Mostly audio, compared with a well-tuned MP4 | The audio is most of the file and is the same in both; the whole file shrinks 1.1 to 1.4 times. |

## Not a fit

Camera footage, screen recordings with constant motion, games and live video. Every frame differs there, which is what video codecs are built for.

## Making and playing STLR today

- **Making files.** STLR files are made from the original pictures, by the tool that makes the video: through a [project JSON](PROJECT.md) and `stlr build`, or through the encoder in Rust, C or Python. An existing MP4 cannot be converted to STLR, because it no longer holds the original pictures.
- **Playing files.** The [web player](../player/README.md) plays them in a browser. Other players need the decoder library; an ffmpeg integration, which many players are built on, is planned ([roadmap](ROADMAP.md)).
- **Where STLR is not supported yet,** `stlr to-mp4` makes an MP4 with the same frames and audio.
